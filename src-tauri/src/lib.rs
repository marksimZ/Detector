pub mod adapters;
pub mod db;
pub mod focus;
pub mod instance;
pub mod models;
pub mod pricing;
pub mod proxy;

use crate::adapters::antigravity::lookup_agy_full_block;
use crate::adapters::client_meta::{candidate_codex_session_roots, codex_home_from_env};
use crate::adapters::TelemetryCoordinator;
use crate::db::Database;
use crate::focus::{classify_foreground_window, query_foreground_window, ForegroundClass, FocusTracker};
use crate::models::{
    AnalyticsSummary, AppSettings, BootstrapState, FocusUpdatePayload, HarnessKind,
    ModelCatalogEntry, ProxyCallRecord, ProxyStatus, SessionDetail, TelemetryUpdatePayload,
    WatchPathHealth,
};
use crate::pricing::PricingResolver;
use crate::proxy::{ProxyController, ProxySharedState};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WindowEvent};

pub struct AppState {
    pub db: Database,
    pub coordinator: Arc<Mutex<TelemetryCoordinator>>,
    pub pricing: Arc<Mutex<PricingResolver>>,
    pub settings: Arc<Mutex<AppSettings>>,
    pub proxy_ctrl: Arc<tokio::sync::Mutex<ProxyController>>,
    pub watch_health: Arc<Mutex<Vec<WatchPathHealth>>>,
    pub focus_tracker: Arc<Mutex<FocusTracker>>,
    pub home_dir: PathBuf,
}

fn codex_cache_path(home: &Path, settings: &AppSettings) -> Option<PathBuf> {
    [
        Path::new(&settings.codex_root)
            .parent()
            .map(Path::to_path_buf),
        codex_home_from_env(),
        Some(home.join(".codex")),
    ]
    .into_iter()
    .flatten()
    .map(|base| base.join("models_cache.json"))
    .find(|path| path.is_file())
}

fn rebuild_pricing(db: &Database, home: &Path, settings: &AppSettings) -> PricingResolver {
    let entries = db.get_model_catalog().unwrap_or_default();
    let cache_p = codex_cache_path(home, settings);
    PricingResolver::new(entries, cache_p.as_deref())
}

fn build_proxy_state(
    state: &AppState,
    app_handle: AppHandle,
    total_req: Arc<std::sync::atomic::AtomicU64>,
) -> ProxySharedState {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let db = state.db.clone();
    let coord = state.coordinator.clone();
    let settings = state.settings.clone();
    let focus_tracker = state.focus_tracker.clone();

    let cb: proxy::ProxyUpdateCallback = Arc::new(move |rec, alert| {
        let _ = app_handle.emit("proxy://call", &rec);
        let fg = query_foreground_window();
        let (sessions, active_session_id, active_harness) = coord
            .lock()
            .map(|coord| {
                let sessions = coord.list_summaries();
                let (active_session_id, active_harness) = focus_tracker
                    .lock()
                    .map(|mut ft| {
                        ft.preferred_cdx_thread_id = coord.codex_active_thread_id();
                        ft.resolve(fg.as_ref(), &sessions);
                        (ft.active_session_id.clone(), ft.last_active_harness)
                    })
                    .unwrap_or_default();
                (sessions, active_session_id, active_harness)
            })
            .unwrap_or_default();
        let new_alerts = alert.into_iter().collect::<Vec<_>>();
        let today_cost_usd = db.get_today_cost_usd();
        let payload = TelemetryUpdatePayload {
            sessions,
            new_alerts,
            proxy_status: ProxyStatus {
                running: true,
                port: settings.lock().map(|s| s.proxy_port).unwrap_or(17890),
                total_requests: total_req.load(std::sync::atomic::Ordering::Relaxed),
                last_error: None,
            },
            today_cost_usd,
            active_session_id,
            active_harness,
        };
        let _ = app_handle.emit("telemetry://updated", &payload);
    });

    ProxySharedState {
        client,
        db: state.db.clone(),
        coordinator: state.coordinator.clone(),
        pricing: state.pricing.clone(),
        settings: state.settings.clone(),
        total_requests: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        on_update: Some(cb),
    }
}

#[tauri::command]
async fn get_bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapState, String> {
    let settings = state.settings.lock().map_err(|e| e.to_string())?.clone();
    let proxy_status = state.proxy_ctrl.lock().await.status();
    let watch_health = state.watch_health.lock().map_err(|e| e.to_string())?.clone();
    let today_cost_usd = state.db.get_today_cost_usd();
    let (sessions, active_session_id, active_harness) = {
        let coord = state.coordinator.lock().map_err(|e| e.to_string())?;
        let sessions = coord.list_summaries();
        let mut ft = state.focus_tracker.lock().map_err(|e| e.to_string())?;
        ft.preferred_cdx_thread_id = coord.codex_active_thread_id();
        if ft.active_session_id.is_none() && !sessions.is_empty() {
            let fg = query_foreground_window();
            ft.resolve(fg.as_ref(), &sessions);
        }
        (sessions, ft.active_session_id.clone(), ft.last_active_harness)
    };
    Ok(BootstrapState {
        sessions,
        recent_alerts: state
            .coordinator
            .lock()
            .map_err(|e| e.to_string())?
            .recent_alerts
            .clone(),
        proxy_status,
        settings,
        watch_health,
        today_cost_usd,
        active_session_id,
        active_harness,
    })
}

#[tauri::command]
fn get_session_detail(state: State<'_, AppState>, session_id: String) -> Result<SessionDetail, String> {
    let settings = state.settings.lock().map_err(|e| e.to_string())?.clone();
    let pricing = state.pricing.lock().map_err(|e| e.to_string())?.clone();
    let coord = state.coordinator.lock().map_err(|e| e.to_string())?;
    coord
        .get_detail(&session_id, &settings, &pricing)
        .ok_or_else(|| format!("Session not found: {session_id}"))
}

#[tauri::command]
fn get_context_block_content(
    state: State<'_, AppState>,
    session_id: String,
    block_id: String,
) -> Result<String, String> {
    let settings = state.settings.lock().map_err(|e| e.to_string())?.clone();
    let pricing = state.pricing.lock().map_err(|e| e.to_string())?.clone();
    let coord = state.coordinator.lock().map_err(|e| e.to_string())?;
    let detail = coord
        .get_detail(&session_id, &settings, &pricing)
        .ok_or_else(|| "Session not found".to_string())?;
    if let Some(b) = detail.blocks.iter().find(|b| b.block_id == block_id) {
        if let Some(full) = &b.full_content {
            return Ok(full.clone());
        }
        if detail.summary.harness == crate::models::HarnessKind::Agy {
            if let Ok(full) = lookup_agy_full_block(Path::new(&detail.summary.source_path), &block_id) {
                return Ok(full);
            }
        }
        return Ok(b.content_preview.clone());
    }
    Err("Block not found".into())
}

#[tauri::command]
fn get_analytics_summary(state: State<'_, AppState>, days: u32) -> Result<AnalyticsSummary, String> {
    let budget = state
        .settings
        .lock()
        .map(|s| s.daily_budget_usd)
        .unwrap_or(15.0);
    state.db.get_analytics_summary(days, budget)
}

#[tauri::command]
fn export_analytics_report(
    state: State<'_, AppState>,
    days: u32,
    format: String,
) -> Result<String, String> {
    let rows = state.db.get_sessions_for_export(days)?;
    let budget = state
        .settings
        .lock()
        .map(|s| s.daily_budget_usd)
        .unwrap_or(15.0);
    let summary = state.db.get_analytics_summary(days, budget)?;

    let out_dir = dirs::download_dir()
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("exports"));
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;

    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let is_json = format.eq_ignore_ascii_case("json");
    let ext = if is_json { "json" } else { "csv" };
    let out_path = out_dir.join(format!("detector-report-{stamp}.{ext}"));

    if is_json {
        let export_rows: Vec<serde_json::Value> = rows
            .into_iter()
            .map(
                |(sid, harness, title, cwd, model, surf, uncached, cached, out_t, cost, upd)| {
                    serde_json::json!({
                        "session_id": sid,
                        "harness": harness,
                        "title": title,
                        "cwd": cwd,
                        "current_model": model,
                        "surface_tokens": surf,
                        "uncached_input": uncached,
                        "cached_input": cached,
                        "output_tokens": out_t,
                        "estimated_cost_usd": cost,
                        "updated_at_ms": upd,
                    })
                },
            )
            .collect();
        let doc = serde_json::json!({
            "exported_at": chrono::Utc::now().to_rfc3339(),
            "summary": summary,
            "sessions": export_rows,
        });
        std::fs::write(&out_path, serde_json::to_string_pretty(&doc).unwrap_or_default())
            .map_err(|e| e.to_string())?;
    } else {
        let mut csv = String::from(
            "\u{FEFF}session_id,harness,title,cwd,current_model,surface_tokens,uncached_input,cached_input,output_tokens,estimated_cost_usd,updated_at_ms\n",
        );
        let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        for (sid, harness, title, cwd, model, surf, uncached, cached, out_t, cost, upd) in rows {
            csv.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{:.6},{}\n",
                esc(&sid),
                esc(&harness),
                esc(&title),
                esc(&cwd),
                esc(&model),
                surf,
                uncached,
                cached,
                out_t,
                cost,
                upd
            ));
        }
        std::fs::write(&out_path, csv).map_err(|e| e.to_string())?;
    }

    Ok(out_path.to_string_lossy().to_string())
}

#[tauri::command]
async fn get_proxy_status_and_logs(
    state: State<'_, AppState>,
) -> Result<(ProxyStatus, Vec<ProxyCallRecord>), String> {
    let status = state.proxy_ctrl.lock().await.status();
    let logs = state.db.get_recent_proxy_logs(100)?;
    Ok((status, logs))
}

#[tauri::command]
async fn toggle_proxy(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
    port: u16,
) -> Result<ProxyStatus, String> {
    {
        let mut s = state.settings.lock().map_err(|e| e.to_string())?;
        s.proxy_enabled = enabled;
        s.proxy_port = port;
        state.db.save_settings(&s)?;
    }

    let mut ctrl = state.proxy_ctrl.lock().await;
    if enabled {
        let mut pstate = build_proxy_state(&state, app, ctrl.total_requests.clone());
        pstate.total_requests = ctrl.total_requests.clone();
        let _ = ctrl.start(port, pstate).await?;
    } else {
        ctrl.stop();
    }
    Ok(ctrl.status())
}

#[tauri::command]
fn get_model_catalog(state: State<'_, AppState>) -> Result<Vec<ModelCatalogEntry>, String> {
    state.db.get_model_catalog()
}

#[tauri::command]
fn upsert_model_catalog_entry(
    state: State<'_, AppState>,
    entry: ModelCatalogEntry,
) -> Result<Vec<ModelCatalogEntry>, String> {
    state.db.upsert_model_catalog_entry(&entry)?;
    let settings = state.settings.lock().map_err(|e| e.to_string())?.clone();
    let new_pricing = rebuild_pricing(&state.db, &state.home_dir, &settings);
    *state.pricing.lock().map_err(|e| e.to_string())? = new_pricing;
    if let Ok(mut coord) = state.coordinator.lock() {
        coord.cache.clear();
    }
    state.db.get_model_catalog()
}

#[tauri::command]
fn delete_model_catalog_entry(
    state: State<'_, AppState>,
    pattern: String,
) -> Result<Vec<ModelCatalogEntry>, String> {
    state.db.delete_model_catalog_entry(&pattern)?;
    let settings = state.settings.lock().map_err(|e| e.to_string())?.clone();
    let new_pricing = rebuild_pricing(&state.db, &state.home_dir, &settings);
    *state.pricing.lock().map_err(|e| e.to_string())? = new_pricing;
    state.db.get_model_catalog()
}

#[tauri::command]
fn update_app_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    state.db.save_settings(&settings)?;
    let codex_root_changed = {
        let mut current = state.settings.lock().map_err(|e| e.to_string())?;
        let changed = current.codex_root != settings.codex_root;
        *current = settings.clone();
        changed
    };
    if codex_root_changed {
        let new_pricing = rebuild_pricing(&state.db, &state.home_dir, &settings);
        *state.pricing.lock().map_err(|e| e.to_string())? = new_pricing;
    }
    if let Some(hud) = app.get_webview_window("hud") {
        let _ = hud.set_ignore_cursor_events(settings.hud_click_through);
    }
    let _ = app.emit("hud://ghost-changed", settings.hud_click_through);
    if let Ok(mut coord) = state.coordinator.lock() {
        coord.cache.clear();
    }
    Ok(settings)
}

#[tauri::command]
fn set_hud_click_through(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<bool, String> {
    if let Some(hud) = app.get_webview_window("hud") {
        hud.set_ignore_cursor_events(enabled)
            .map_err(|e| e.to_string())?;
    }
    {
        let mut s = state.settings.lock().map_err(|e| e.to_string())?;
        s.hud_click_through = enabled;
        state.db.save_settings(&s)?;
    }
    let _ = app.emit("hud://ghost-changed", enabled);
    Ok(enabled)
}

#[tauri::command]
fn set_autostart(state: State<'_, AppState>, enabled: bool) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::*;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
            .map_err(|e| e.to_string())?;
        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\" --minimized", exe.to_string_lossy());
            key.set_value("Detector", &cmd).map_err(|e| e.to_string())?;
        } else {
            let _ = key.delete_value("Detector");
        }
    }
    let mut s = state.settings.lock().map_err(|e| e.to_string())?;
    s.autostart_enabled = enabled;
    state.db.save_settings(&s)?;
    Ok(enabled)
}

#[tauri::command]
fn focus_session_in_dashboard(app: AppHandle, session_id: String) -> Result<(), String> {
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.show();
        let _ = main_win.unminimize();
        let _ = main_win.set_focus();
    }
    let _ = app.emit("dashboard://select-session", session_id);
    Ok(())
}

#[tauri::command]
fn toggle_hud_visibility(app: AppHandle, show: Option<bool>) -> Result<bool, String> {
    if let Some(hud) = app.get_webview_window("hud") {
        let visible = hud.is_visible().unwrap_or(false);
        let target = show.unwrap_or(!visible);
        if target {
            let _ = hud.show();
        } else {
            let _ = hud.hide();
        }
        return Ok(target);
    }
    Ok(false)
}

#[tauri::command]
fn notify_dashboard_session_selected(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> Result<(), String> {
    let fg = query_foreground_window();
    let allow = match fg.as_ref().map(classify_foreground_window) {
        None | Some(ForegroundClass::SelfDetector) => true,
        _ => false,
    };
    if !allow {
        return Ok(());
    }
    let sessions = state
        .coordinator
        .lock()
        .map_err(|e| e.to_string())?
        .list_summaries();
    let (active_session_id, active_harness, foreground_app) = {
        let mut ft = state.focus_tracker.lock().map_err(|e| e.to_string())?;
        ft.dashboard_selected_id = Some(session_id);
        ft.resolve(fg.as_ref(), &sessions);
        (
            ft.active_session_id.clone(),
            ft.last_active_harness,
            ft.foreground_app.clone(),
        )
    };
    let _ = app.emit(
        "telemetry://focus-changed",
        &FocusUpdatePayload {
            active_session_id,
            active_harness,
            foreground_app,
        },
    );
    Ok(())
}

#[tauri::command]
fn force_rescan_now(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<models::SessionSummary>, String> {
    let settings = state.settings.lock().map_err(|e| e.to_string())?.clone();
    let pricing = state.pricing.lock().map_err(|e| e.to_string())?.clone();
    let fg = query_foreground_window();
    let (sessions, new_alerts, health, active_session_id, active_harness) = {
        let mut coord = state.coordinator.lock().map_err(|e| e.to_string())?;
        let (sessions, new_alerts, health) = coord.scan_once(&settings, &state.db, &pricing);
        let mut ft = state.focus_tracker.lock().map_err(|e| e.to_string())?;
        ft.preferred_cdx_thread_id = coord.codex_active_thread_id();
        ft.resolve(fg.as_ref(), &sessions);
        (
            sessions,
            new_alerts,
            health,
            ft.active_session_id.clone(),
            ft.last_active_harness,
        )
    };
    *state.watch_health.lock().map_err(|e| e.to_string())? = health;
    let today_cost_usd = state.db.get_today_cost_usd();
    let proxy_status = ProxyStatus {
        running: settings.proxy_enabled,
        port: settings.proxy_port,
        total_requests: 0,
        last_error: None,
    };
    let _ = app.emit(
        "telemetry://updated",
        &TelemetryUpdatePayload {
            sessions: sessions.clone(),
            new_alerts,
            proxy_status,
            today_cost_usd,
            active_session_id,
            active_harness,
        },
    );
    Ok(sessions)
}

pub fn run() {
    let home_dir = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let data_dir = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Detector");

    // Single-instance check: wake existing running window and exit cleanly if already alive
    let lock_path = data_dir.join("instance.lock");
    if instance::try_wake_existing_instance(&lock_path) {
        std::process::exit(0);
    }
    let wake_listener = instance::bind_instance_listener(&lock_path);
    let start_minimized = std::env::args().any(|a| a == "--minimized");

    let db_path = data_dir.join("detector.sqlite");
    let db = Database::open(db_path).expect("Failed to open Detector SQLite database");

    let settings = db
        .load_settings(&home_dir)
        .expect("Failed to load app settings");
    let pricing = rebuild_pricing(&db, &home_dir, &settings);

    let coordinator = Arc::new(Mutex::new(TelemetryCoordinator::new()));
    let pricing_arc = Arc::new(Mutex::new(pricing));
    let settings_arc = Arc::new(Mutex::new(settings.clone()));
    let watch_health = Arc::new(Mutex::new(Vec::new()));
    let proxy_ctrl = Arc::new(tokio::sync::Mutex::new(ProxyController::new()));
    let focus_tracker = Arc::new(Mutex::new(FocusTracker::default()));

    {
        let p = pricing_arc.lock().unwrap().clone();
        let mut coord = coordinator.lock().unwrap();
        let (initial_sessions, _, health) = coord.scan_once(&settings, &db, &p);
        *watch_health.lock().unwrap() = health;
        let fg = query_foreground_window();
        if let Ok(mut ft) = focus_tracker.lock() {
            ft.preferred_cdx_thread_id = coord.codex_active_thread_id();
            ft.resolve(fg.as_ref(), &initial_sessions);
        }
    }

    let app_state = AppState {
        db: db.clone(),
        coordinator: coordinator.clone(),
        pricing: pricing_arc.clone(),
        settings: settings_arc.clone(),
        proxy_ctrl: proxy_ctrl.clone(),
        watch_health: watch_health.clone(),
        focus_tracker: focus_tracker.clone(),
        home_dir,
    };

    tauri::Builder::default()
        .manage(app_state)
        .setup(move |app| {
            // Apply --minimized flag if launched at Windows login
            if start_minimized {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }

            // Restore HUD size, position & click-through state
            if let Some(hud) = app.get_webview_window("hud") {
                let _ = hud.set_size(tauri::Size::Logical(tauri::LogicalSize::new(360.0, 68.0)));
                if let (Some(x), Some(y)) = (settings.hud_x, settings.hud_y) {
                    if (-200..=8000).contains(&x) && (-100..=5000).contains(&y) {
                        let _ = hud.set_position(PhysicalPosition::new(x, y));
                    }
                }
                if settings.hud_click_through {
                    let _ = hud.set_ignore_cursor_events(true);
                }
            }

            // Spawn single-instance wake listener thread
            if let Some(listener) = wake_listener {
                let wake_app = app.handle().clone();
                std::thread::spawn(move || {
                    for stream in listener.incoming().flatten() {
                        let mut s = stream;
                        let mut buf = [0u8; 32];
                        if let Ok(n) = s.read(&mut buf) {
                            if std::str::from_utf8(&buf[..n]).unwrap_or("").contains("WAKE") {
                                if let Some(w) = wake_app.get_webview_window("main") {
                                    let _ = w.show();
                                    let _ = w.unminimize();
                                    let _ = w.set_focus();
                                }
                                if let Some(h) = wake_app.get_webview_window("hud") {
                                    let _ = h.show();
                                }
                                let _ = s.write_all(b"OK\n");
                            }
                        }
                    }
                });
            }

            // Tray icon & menu
            let show_dash = MenuItem::with_id(app, "show_main", "Show Dashboard", true, None::<&str>)?;
            let toggle_hud = MenuItem::with_id(app, "toggle_hud", "Toggle Floating HUD", true, None::<&str>)?;
            let toggle_ghost = MenuItem::with_id(
                app,
                "toggle_ghost",
                "Toggle HUD Click-Through (幽灵穿透)",
                true,
                None::<&str>,
            )?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit Detector", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_dash, &toggle_hud, &toggle_ghost, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Detector — Harness Telemetry & Proxy Monitor")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show_main" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                    "toggle_hud" => {
                        if let Some(h) = app.get_webview_window("hud") {
                            if h.is_visible().unwrap_or(false) {
                                let _ = h.hide();
                            } else {
                                let _ = h.show();
                            }
                        }
                    }
                    "toggle_ghost" => {
                        let st = app.state::<AppState>();
                        let next = {
                            let mut s = st.settings.lock().unwrap();
                            s.hud_click_through = !s.hud_click_through;
                            let _ = st.db.save_settings(&s);
                            s.hud_click_through
                        };
                        if let Some(h) = app.get_webview_window("hud") {
                            let _ = h.set_ignore_cursor_events(next);
                        }
                        let _ = app.emit("hud://ghost-changed", next);
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _tray = tray_builder.build(app)?;

            // Start proxy & background watcher + poller
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let st = handle.state::<AppState>();
                let init_settings = st.settings.lock().unwrap().clone();
                if init_settings.proxy_enabled {
                    let mut ctrl = st.proxy_ctrl.lock().await;
                    let mut pstate =
                        build_proxy_state(&st, handle.clone(), ctrl.total_requests.clone());
                    pstate.total_requests = ctrl.total_requests.clone();
                    let _ = ctrl.start(init_settings.proxy_port, pstate).await;
                }

                let (fs_tx, mut fs_rx) = tokio::sync::mpsc::channel::<()>(16);
                let _watcher = {
                    let tx = fs_tx.clone();
                    let mut w: Option<RecommendedWatcher> = notify::recommended_watcher(move |_res| {
                        let _ = tx.try_send(());
                    })
                    .ok();
                    if let Some(ref mut watcher) = w {
                        for p in [
                            &init_settings.agy_root,
                            &init_settings.dsh_root,
                            &init_settings.claude_root,
                            &init_settings.gemini_root,
                        ] {
                            let path = Path::new(p);
                            if path.exists() {
                                let _ = watcher.watch(path, RecursiveMode::Recursive);
                            }
                        }
                        for root in candidate_codex_session_roots(&init_settings) {
                            if root.exists() {
                                let _ = watcher.watch(&root, RecursiveMode::Recursive);
                            }
                        }
                    }
                    w
                };

                loop {
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                        _ = fs_rx.recv() => {
                            tokio::time::sleep(Duration::from_millis(180)).await;
                            while fs_rx.try_recv().is_ok() {}
                        }
                    }

                    let st = handle.state::<AppState>();
                    let proxy_status = st.proxy_ctrl.lock().await.status();
                    let settings = st.settings.lock().unwrap().clone();
                    let pricing = st.pricing.lock().unwrap().clone();
                    let fg = query_foreground_window();
                    let (sessions, new_alerts, health, active_session_id, active_harness) = {
                        let mut coord = st.coordinator.lock().unwrap();
                        let (sessions, new_alerts, health) =
                            coord.scan_once(&settings, &st.db, &pricing);
                        let mut ft = st.focus_tracker.lock().unwrap();
                        ft.preferred_cdx_thread_id = coord.codex_active_thread_id();
                        ft.resolve(fg.as_ref(), &sessions);
                        (
                            sessions,
                            new_alerts,
                            health,
                            ft.active_session_id.clone(),
                            ft.last_active_harness,
                        )
                    };
                    *st.watch_health.lock().unwrap() = health;
                    let today_cost_usd = st.db.get_today_cost_usd();
                    let _ = handle.emit(
                        "telemetry://updated",
                        &TelemetryUpdatePayload {
                            sessions,
                            new_alerts,
                            proxy_status,
                            today_cost_usd,
                            active_session_id,
                            active_harness,
                        },
                    );
                }
            });

            // Fast 350ms foreground window & intra-harness tab-switch focus tracker
            let focus_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_millis(350));
                let mut tick_count: u64 = 0;
                loop {
                    ticker.tick().await;
                    tick_count = tick_count.wrapping_add(1);

                    let st = focus_handle.state::<AppState>();
                    let fg = query_foreground_window();
                    let fg_class = fg.as_ref().map(classify_foreground_window);
                    let sticky = st
                        .focus_tracker
                        .lock()
                        .ok()
                        .and_then(|ft| ft.last_active_harness);
                    let refresh_agy = fg_class == Some(ForegroundClass::Harness(HarnessKind::Agy))
                        || sticky == Some(HarnessKind::Agy);
                    let refresh_codex = fg_class == Some(ForegroundClass::Harness(HarnessKind::Cdx))
                        || sticky == Some(HarnessKind::Cdx);
                    let settings = if tick_count % 2 == 0 && (refresh_agy || refresh_codex) {
                        st.settings.lock().ok().map(|s| s.clone())
                    } else {
                        None
                    };

                    let (
                        sessions,
                        refreshed,
                        changed,
                        active_session_id,
                        active_harness,
                        foreground_app,
                    ) = {
                        let mut coord = st.coordinator.lock().unwrap();
                        let mut refreshed = false;
                        if let Some(settings) = &settings {
                            if refresh_agy && !settings.agy_root.is_empty() {
                                refreshed |=
                                    coord.refresh_agy_view_times(Path::new(&settings.agy_root));
                            }
                            if refresh_codex {
                                refreshed |= coord.refresh_codex_view_times(settings);
                            }
                        }
                        let sessions = coord.list_summaries();
                        let mut ft = st.focus_tracker.lock().unwrap();
                        ft.preferred_cdx_thread_id = coord.codex_active_thread_id();
                        let changed = ft.resolve(fg.as_ref(), &sessions);
                        (
                            sessions,
                            refreshed,
                            changed,
                            ft.active_session_id.clone(),
                            ft.last_active_harness,
                            ft.foreground_app.clone(),
                        )
                    };

                    if refreshed {
                        let proxy_status = st.proxy_ctrl.lock().await.status();
                        let today_cost_usd = st.db.get_today_cost_usd();
                        let _ = focus_handle.emit(
                            "telemetry://updated",
                            &TelemetryUpdatePayload {
                                sessions,
                                new_alerts: Vec::new(),
                                proxy_status,
                                today_cost_usd,
                                active_session_id: active_session_id.clone(),
                                active_harness,
                            },
                        );
                    }

                    if changed || refreshed {
                        let _ = focus_handle.emit(
                            "telemetry://focus-changed",
                            &FocusUpdatePayload {
                                active_session_id,
                                active_harness,
                                foreground_app,
                            },
                        );
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            } else if window.label() == "hud" {
                if let WindowEvent::Moved(pos) = event {
                    if (-200..=8000).contains(&pos.x) && (-100..=5000).contains(&pos.y) {
                        let st = window.state::<AppState>();
                        let lock_res = st.settings.lock();
                        if let Ok(mut s) = lock_res {
                            if s.hud_x != Some(pos.x) || s.hud_y != Some(pos.y) {
                                s.hud_x = Some(pos.x);
                                s.hud_y = Some(pos.y);
                                let _ = st.db.save_settings(&s);
                            }
                        }
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            get_session_detail,
            get_context_block_content,
            get_analytics_summary,
            export_analytics_report,
            get_proxy_status_and_logs,
            toggle_proxy,
            get_model_catalog,
            upsert_model_catalog_entry,
            delete_model_catalog_entry,
            update_app_settings,
            set_hud_click_through,
            set_autostart,
            focus_session_in_dashboard,
            toggle_hud_visibility,
            notify_dashboard_session_selected,
            force_rescan_now,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Detector tauri application");
}
