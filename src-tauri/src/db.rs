use crate::adapters::client_meta::codex_home_from_env;
use crate::models::{
    AnalyticsSummary, AppSettings, DailyRollup, HarnessKind, HarnessRollup, ModelCatalogEntry,
    ModelRollup, ProjectRollup, ProxyCallRecord, SessionSummary, TurnStep,
};
use crate::pricing::{default_catalog_entries, default_codex_6_entries};
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    pub db_path: PathBuf,
}

impl Database {
    pub fn open(db_path: PathBuf) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let conn = Connection::open(&db_path).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            CREATE TABLE IF NOT EXISTS model_catalog (
                model_pattern TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                provider TEXT NOT NULL,
                context_window INTEGER NOT NULL,
                input_price_per_m REAL NOT NULL,
                cache_read_price_per_m REAL NOT NULL,
                cache_write_price_per_m REAL NOT NULL,
                output_price_per_m REAL NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS sessions (
                session_id TEXT PRIMARY KEY,
                harness TEXT NOT NULL,
                title TEXT NOT NULL,
                cwd TEXT NOT NULL,
                current_model TEXT NOT NULL,
                model_switch_count INTEGER NOT NULL,
                compaction_count INTEGER NOT NULL,
                surface_tokens INTEGER NOT NULL,
                context_window INTEGER NOT NULL,
                total_uncached_input INTEGER NOT NULL,
                total_cached_input INTEGER NOT NULL,
                total_cache_write INTEGER NOT NULL,
                total_output INTEGER NOT NULL,
                total_reasoning INTEGER NOT NULL,
                estimated_cost_usd REAL NOT NULL,
                started_at TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS session_steps (
                session_id TEXT NOT NULL,
                step_seq INTEGER NOT NULL,
                timestamp TEXT NOT NULL,
                phase TEXT NOT NULL,
                requested_model TEXT NOT NULL,
                routed_model TEXT NOT NULL,
                surface_tokens INTEGER NOT NULL,
                uncached_input INTEGER NOT NULL,
                cached_input INTEGER NOT NULL,
                output_tokens INTEGER NOT NULL,
                reasoning_tokens INTEGER NOT NULL,
                cost_usd REAL NOT NULL,
                is_compaction INTEGER NOT NULL,
                is_model_switch INTEGER NOT NULL,
                latency_ms INTEGER NOT NULL,
                PRIMARY KEY (session_id, step_seq)
            );
            CREATE TABLE IF NOT EXISTS proxy_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp_ms INTEGER NOT NULL,
                protocol TEXT NOT NULL,
                upstream_url TEXT NOT NULL,
                path TEXT NOT NULL,
                status_code INTEGER NOT NULL,
                requested_model TEXT NOT NULL,
                routed_model TEXT NOT NULL,
                surface_tokens INTEGER NOT NULL,
                cached_tokens INTEGER NOT NULL,
                output_tokens INTEGER NOT NULL,
                ttft_ms INTEGER NOT NULL,
                duration_ms INTEGER NOT NULL,
                req_excerpt TEXT NOT NULL,
                resp_excerpt TEXT NOT NULL,
                req_full TEXT NOT NULL DEFAULT '',
                resp_full TEXT NOT NULL DEFAULT ''
            );
            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            ",
        )
        .map_err(|e| e.to_string())?;

        // Non-destructive column migrations for existing DBs
        let _ = conn.execute(
            "ALTER TABLE proxy_logs ADD COLUMN req_full TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE proxy_logs ADD COLUMN resp_full TEXT NOT NULL DEFAULT ''",
            [],
        );

        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path,
        };
        db.seed_defaults()?;
        Ok(db)
    }

    fn seed_defaults(&self) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let count: i64 = tx
            .query_row("SELECT COUNT(*) FROM model_catalog", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let version: i64 = tx
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let entries = if count == 0 {
            default_catalog_entries()
        } else if version == 0 {
            default_codex_6_entries(chrono::Utc::now().timestamp()).to_vec()
        } else {
            Vec::new()
        };
        for entry in entries {
            tx.execute(
                "INSERT OR IGNORE INTO model_catalog
                (model_pattern, display_name, provider, context_window, input_price_per_m, cache_read_price_per_m, cache_write_price_per_m, output_price_per_m, updated_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    entry.model_pattern,
                    entry.display_name,
                    entry.provider,
                    entry.context_window as i64,
                    entry.input_price_per_m,
                    entry.cache_read_price_per_m,
                    entry.cache_write_price_per_m,
                    entry.output_price_per_m,
                    entry.updated_at,
                ],
            )
            .map_err(|e| e.to_string())?;
        }
        if version == 0 {
            tx.pragma_update(None, "user_version", 1)
                .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn load_settings(&self, default_home: &Path) -> Result<AppSettings, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT key, value FROM app_settings")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;

        let legacy_codex_root = default_home.join(".codex").join("sessions");
        let env_codex_root = codex_home_from_env()
            .map(|home| home.join("sessions"))
            .filter(|root| root.exists());
        let mut settings = AppSettings {
            warn_threshold_pct: 75.0,
            critical_threshold_pct: 90.0,
            proxy_port: 17890,
            proxy_enabled: true,
            agy_root: default_home
                .join(".gemini")
                .join("antigravity")
                .join("brain")
                .to_string_lossy()
                .to_string(),
            codex_root: env_codex_root
                .as_ref()
                .unwrap_or(&legacy_codex_root)
                .to_string_lossy()
                .to_string(),
            dsh_root: default_home.join(".dsh").to_string_lossy().to_string(),
            claude_root: default_home
                .join(".claude")
                .join("projects")
                .to_string_lossy()
                .to_string(),
            gemini_root: default_home
                .join(".gemini")
                .join("tmp")
                .to_string_lossy()
                .to_string(),
            hud_x: None,
            hud_y: None,
            hud_click_through: false,
            autostart_enabled: false,
            daily_budget_usd: 15.0,
        };

        for row in rows.flatten() {
            match row.0.as_str() {
                "warn_threshold_pct" => {
                    if let Ok(v) = row.1.parse() {
                        settings.warn_threshold_pct = v;
                    }
                }
                "critical_threshold_pct" => {
                    if let Ok(v) = row.1.parse() {
                        settings.critical_threshold_pct = v;
                    }
                }
                "proxy_port" => {
                    if let Ok(v) = row.1.parse() {
                        settings.proxy_port = v;
                    }
                }
                "proxy_enabled" => {
                    if let Ok(v) = row.1.parse() {
                        settings.proxy_enabled = v;
                    }
                }
                "agy_root" if !row.1.is_empty() => settings.agy_root = row.1,
                "codex_root" if !row.1.is_empty() => settings.codex_root = row.1,
                "dsh_root" if !row.1.is_empty() => settings.dsh_root = row.1,
                "claude_root" if !row.1.is_empty() => settings.claude_root = row.1,
                "gemini_root" if !row.1.is_empty() => settings.gemini_root = row.1,
                "hud_x" => {
                    settings.hud_x = row.1.parse().ok();
                }
                "hud_y" => {
                    settings.hud_y = row.1.parse().ok();
                }
                "hud_click_through" => {
                    if let Ok(v) = row.1.parse() {
                        settings.hud_click_through = v;
                    }
                }
                "autostart_enabled" => {
                    if let Ok(v) = row.1.parse() {
                        settings.autostart_enabled = v;
                    }
                }
                "daily_budget_usd" => {
                    if let Ok(v) = row.1.parse() {
                        settings.daily_budget_usd = v;
                    }
                }
                _ => {}
            }
        }
        if let Some(root) = env_codex_root {
            let loaded = settings.codex_root.replace('\\', "/");
            let legacy = legacy_codex_root.to_string_lossy().replace('\\', "/");
            if loaded.trim_end_matches('/').to_lowercase()
                == legacy.trim_end_matches('/').to_lowercase()
                || !Path::new(&settings.codex_root).exists()
            {
                settings.codex_root = root.to_string_lossy().into_owned();
                conn.execute(
                    "INSERT OR REPLACE INTO app_settings (key, value) VALUES ('codex_root', ?1)",
                    [&settings.codex_root],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(settings)
    }

    pub fn save_settings(&self, s: &AppSettings) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let pairs = [
            ("warn_threshold_pct", s.warn_threshold_pct.to_string()),
            (
                "critical_threshold_pct",
                s.critical_threshold_pct.to_string(),
            ),
            ("proxy_port", s.proxy_port.to_string()),
            ("proxy_enabled", s.proxy_enabled.to_string()),
            ("agy_root", s.agy_root.clone()),
            ("codex_root", s.codex_root.clone()),
            ("dsh_root", s.dsh_root.clone()),
            ("claude_root", s.claude_root.clone()),
            ("gemini_root", s.gemini_root.clone()),
            (
                "hud_x",
                s.hud_x.map(|v| v.to_string()).unwrap_or_default(),
            ),
            (
                "hud_y",
                s.hud_y.map(|v| v.to_string()).unwrap_or_default(),
            ),
            ("hud_click_through", s.hud_click_through.to_string()),
            ("autostart_enabled", s.autostart_enabled.to_string()),
            ("daily_budget_usd", s.daily_budget_usd.to_string()),
        ];
        for (k, v) in pairs {
            conn.execute(
                "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, v],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn get_model_catalog(&self) -> Result<Vec<ModelCatalogEntry>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT model_pattern, display_name, provider, context_window,
                 input_price_per_m, cache_read_price_per_m, cache_write_price_per_m,
                 output_price_per_m, updated_at
                 FROM model_catalog ORDER BY provider, model_pattern",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ModelCatalogEntry {
                    model_pattern: r.get(0)?,
                    display_name: r.get(1)?,
                    provider: r.get(2)?,
                    context_window: r.get::<_, i64>(3)? as u64,
                    input_price_per_m: r.get(4)?,
                    cache_read_price_per_m: r.get(5)?,
                    cache_write_price_per_m: r.get(6)?,
                    output_price_per_m: r.get(7)?,
                    updated_at: r.get(8)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows.flatten() {
            out.push(r);
        }
        Ok(out)
    }

    pub fn upsert_model_catalog_entry(&self, entry: &ModelCatalogEntry) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = chrono::Utc::now().timestamp();
        conn.execute(
            "INSERT INTO model_catalog
            (model_pattern, display_name, provider, context_window, input_price_per_m, cache_read_price_per_m, cache_write_price_per_m, output_price_per_m, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT(model_pattern) DO UPDATE SET
                display_name = excluded.display_name,
                provider = excluded.provider,
                context_window = excluded.context_window,
                input_price_per_m = excluded.input_price_per_m,
                cache_read_price_per_m = excluded.cache_read_price_per_m,
                cache_write_price_per_m = excluded.cache_write_price_per_m,
                output_price_per_m = excluded.output_price_per_m,
                updated_at = excluded.updated_at",
            params![
                entry.model_pattern,
                entry.display_name,
                entry.provider,
                entry.context_window as i64,
                entry.input_price_per_m,
                entry.cache_read_price_per_m,
                entry.cache_write_price_per_m,
                entry.output_price_per_m,
                now,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_model_catalog_entry(&self, pattern: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM model_catalog WHERE model_pattern = ?1",
            params![pattern],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn upsert_session_with_steps(
        &self,
        summary: &SessionSummary,
        steps: &[TurnStep],
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        tx.execute(
            "INSERT INTO sessions (
                session_id, harness, title, cwd, current_model, model_switch_count,
                compaction_count, surface_tokens, context_window, total_uncached_input,
                total_cached_input, total_cache_write, total_output, total_reasoning,
                estimated_cost_usd, started_at, updated_at_ms
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)
            ON CONFLICT(session_id) DO UPDATE SET
                harness = excluded.harness,
                title = excluded.title,
                cwd = excluded.cwd,
                current_model = excluded.current_model,
                model_switch_count = excluded.model_switch_count,
                compaction_count = excluded.compaction_count,
                surface_tokens = excluded.surface_tokens,
                context_window = excluded.context_window,
                total_uncached_input = excluded.total_uncached_input,
                total_cached_input = excluded.total_cached_input,
                total_cache_write = excluded.total_cache_write,
                total_output = excluded.total_output,
                total_reasoning = excluded.total_reasoning,
                estimated_cost_usd = excluded.estimated_cost_usd,
                started_at = excluded.started_at,
                updated_at_ms = excluded.updated_at_ms",
            params![
                summary.session_id,
                summary.harness.as_str(),
                summary.title,
                summary.cwd,
                summary.current_model,
                summary.model_switch_count as i64,
                summary.compaction_count as i64,
                summary.surface_tokens as i64,
                summary.context_window as i64,
                summary.total_uncached_input as i64,
                summary.total_cached_input as i64,
                summary.total_cache_write as i64,
                summary.total_output as i64,
                summary.total_reasoning as i64,
                summary.estimated_cost_usd,
                summary.started_at,
                summary.updated_at_ms,
            ],
        )
        .map_err(|e| e.to_string())?;

        if !steps.is_empty() {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO session_steps (
                        session_id, step_seq, timestamp, phase, requested_model, routed_model,
                        surface_tokens, uncached_input, cached_input, output_tokens, reasoning_tokens,
                        cost_usd, is_compaction, is_model_switch, latency_ms
                    ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
                    ON CONFLICT(session_id, step_seq) DO UPDATE SET
                        timestamp = excluded.timestamp,
                        phase = excluded.phase,
                        requested_model = excluded.requested_model,
                        routed_model = excluded.routed_model,
                        surface_tokens = excluded.surface_tokens,
                        uncached_input = excluded.uncached_input,
                        cached_input = excluded.cached_input,
                        output_tokens = excluded.output_tokens,
                        reasoning_tokens = excluded.reasoning_tokens,
                        cost_usd = excluded.cost_usd,
                        is_compaction = excluded.is_compaction,
                        is_model_switch = excluded.is_model_switch,
                        latency_ms = excluded.latency_ms",
                )
                .map_err(|e| e.to_string())?;
            for st in steps {
                stmt.execute(params![
                    summary.session_id,
                    st.step_seq,
                    st.timestamp,
                    st.phase,
                    st.requested_model,
                    st.routed_model,
                    st.surface_tokens as i64,
                    st.uncached_input as i64,
                    st.cached_input as i64,
                    st.output_tokens as i64,
                    st.reasoning_tokens as i64,
                    st.cost_usd,
                    if st.is_compaction { 1 } else { 0 },
                    if st.is_model_switch { 1 } else { 0 },
                    st.latency_ms as i64,
                ])
                .map_err(|e| e.to_string())?;
            }
        }

        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn insert_proxy_log(&self, rec: &ProxyCallRecord) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO proxy_logs (
                timestamp_ms, protocol, upstream_url, path, status_code,
                requested_model, routed_model, surface_tokens, cached_tokens, output_tokens,
                ttft_ms, duration_ms, req_excerpt, resp_excerpt, req_full, resp_full
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
            params![
                rec.timestamp_ms,
                rec.protocol,
                rec.upstream_url,
                rec.path,
                rec.status_code as i64,
                rec.requested_model,
                rec.routed_model,
                rec.surface_tokens as i64,
                rec.cached_tokens as i64,
                rec.output_tokens as i64,
                rec.ttft_ms as i64,
                rec.duration_ms as i64,
                rec.req_excerpt,
                rec.resp_excerpt,
                rec.req_full,
                rec.resp_full,
            ],
        )
        .map_err(|e| e.to_string())?;
        let id = conn.last_insert_rowid();
        // Keep only the latest 60 full request/response payloads to cap SQLite size
        let _ = conn.execute(
            "UPDATE proxy_logs SET req_full = '', resp_full = ''
             WHERE (req_full != '' OR resp_full != '')
               AND id NOT IN (SELECT id FROM proxy_logs ORDER BY id DESC LIMIT 60)",
            [],
        );
        Ok(id)
    }

    pub fn get_recent_proxy_logs(&self, limit: usize) -> Result<Vec<ProxyCallRecord>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, timestamp_ms, protocol, upstream_url, path, status_code,
                 requested_model, routed_model, surface_tokens, cached_tokens, output_tokens,
                 ttft_ms, duration_ms, req_excerpt, resp_excerpt, req_full, resp_full
                 FROM proxy_logs ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok(ProxyCallRecord {
                    id: r.get(0)?,
                    timestamp_ms: r.get(1)?,
                    protocol: r.get(2)?,
                    upstream_url: r.get(3)?,
                    path: r.get(4)?,
                    status_code: r.get::<_, i64>(5)? as u16,
                    requested_model: r.get(6)?,
                    routed_model: r.get(7)?,
                    surface_tokens: r.get::<_, i64>(8)? as u64,
                    cached_tokens: r.get::<_, i64>(9)? as u64,
                    output_tokens: r.get::<_, i64>(10)? as u64,
                    ttft_ms: r.get::<_, i64>(11)? as u64,
                    duration_ms: r.get::<_, i64>(12)? as u64,
                    req_excerpt: r.get(13)?,
                    resp_excerpt: r.get(14)?,
                    req_full: r.get(15)?,
                    resp_full: r.get(16)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows.flatten() {
            out.push(r);
        }
        Ok(out)
    }

    pub fn get_today_cost_usd(&self) -> f64 {
        let Ok(conn) = self.conn.lock() else {
            return 0.0;
        };
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        conn.query_row(
            "SELECT COALESCE(SUM(estimated_cost_usd), 0.0)
             FROM sessions
             WHERE strftime('%Y-%m-%d', updated_at_ms / 1000, 'unixepoch', 'localtime') = ?1",
            params![today],
            |r| r.get::<_, f64>(0),
        )
        .unwrap_or(0.0)
    }

    pub fn get_sessions_for_export(&self, days: u32) -> Result<Vec<(String, String, String, String, String, u64, u64, u64, u64, f64, i64)>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let cutoff_ms: i64 = if days == 0 {
            0
        } else {
            chrono::Utc::now().timestamp_millis() - (days as i64) * 86_400_000
        };
        let mut stmt = conn
            .prepare(
                "SELECT session_id, harness, title, cwd, current_model,
                 surface_tokens, total_uncached_input, total_cached_input, total_output,
                 estimated_cost_usd, updated_at_ms
                 FROM sessions WHERE updated_at_ms >= ?1 ORDER BY updated_at_ms DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![cutoff_ms], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get::<_, i64>(5)? as u64,
                    r.get::<_, i64>(6)? as u64,
                    r.get::<_, i64>(7)? as u64,
                    r.get::<_, i64>(8)? as u64,
                    r.get(9)?,
                    r.get(10)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows.flatten() {
            out.push(r);
        }
        Ok(out)
    }

    pub fn get_analytics_summary(
        &self,
        days: u32,
        daily_budget_usd: f64,
    ) -> Result<AnalyticsSummary, String> {
        let today_cost_usd = self.get_today_cost_usd();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let cutoff_ms: i64 = if days == 0 {
            0
        } else {
            chrono::Utc::now().timestamp_millis() - (days as i64) * 86_400_000
        };

        let (total_sessions, total_uncached, total_cached, total_output, total_cost): (
            i64,
            i64,
            i64,
            i64,
            f64,
        ) = conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(total_uncached_input),0),
                 COALESCE(SUM(total_cached_input),0), COALESCE(SUM(total_output),0),
                 COALESCE(SUM(estimated_cost_usd),0.0)
                 FROM sessions WHERE updated_at_ms >= ?1",
                params![cutoff_ms],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .map_err(|e| e.to_string())?;

        let total_steps: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM session_steps st
                 INNER JOIN sessions s ON s.session_id = st.session_id
                 WHERE s.updated_at_ms >= ?1",
                params![cutoff_ms],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let total_in = (total_uncached + total_cached).max(1) as f64;
        let avg_cache_hit_pct = (total_cached as f64 / total_in) * 100.0;

        let mut by_harness = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT harness, COUNT(*), COALESCE(SUM(total_uncached_input),0),
                     COALESCE(SUM(total_cached_input),0), COALESCE(SUM(total_output),0),
                     COALESCE(SUM(estimated_cost_usd),0.0)
                     FROM sessions WHERE updated_at_ms >= ?1
                     GROUP BY harness ORDER BY SUM(estimated_cost_usd) DESC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![cutoff_ms], |r| {
                    Ok(HarnessRollup {
                        harness: HarnessKind::from_str(&r.get::<_, String>(0)?),
                        session_count: r.get::<_, i64>(1)? as u64,
                        total_uncached_input: r.get::<_, i64>(2)? as u64,
                        total_cached_input: r.get::<_, i64>(3)? as u64,
                        total_output: r.get::<_, i64>(4)? as u64,
                        total_cost_usd: r.get(5)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows.flatten() {
                by_harness.push(r);
            }
        }

        let mut by_model = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT st.routed_model, COUNT(*), COALESCE(SUM(st.uncached_input),0),
                     COALESCE(SUM(st.cached_input),0), COALESCE(SUM(st.output_tokens),0),
                     COALESCE(SUM(st.cost_usd),0.0)
                     FROM session_steps st
                     INNER JOIN sessions s ON s.session_id = st.session_id
                     WHERE s.updated_at_ms >= ?1 AND st.routed_model != ''
                     GROUP BY st.routed_model
                     ORDER BY SUM(st.uncached_input + st.cached_input + st.output_tokens) DESC
                     LIMIT 24",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![cutoff_ms], |r| {
                    Ok(ModelRollup {
                        model: r.get(0)?,
                        step_count: r.get::<_, i64>(1)? as u64,
                        total_uncached_input: r.get::<_, i64>(2)? as u64,
                        total_cached_input: r.get::<_, i64>(3)? as u64,
                        total_output: r.get::<_, i64>(4)? as u64,
                        total_cost_usd: r.get(5)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows.flatten() {
                by_model.push(r);
            }
        }

        let mut by_project = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT cwd, COUNT(*),
                     COALESCE(SUM(total_uncached_input + total_cached_input + total_output),0),
                     COALESCE(SUM(estimated_cost_usd),0.0)
                     FROM sessions WHERE updated_at_ms >= ?1
                     GROUP BY cwd ORDER BY SUM(estimated_cost_usd) DESC LIMIT 15",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![cutoff_ms], |r| {
                    Ok(ProjectRollup {
                        cwd: r.get(0)?,
                        session_count: r.get::<_, i64>(1)? as u64,
                        total_tokens: r.get::<_, i64>(2)? as u64,
                        total_cost_usd: r.get(3)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows.flatten() {
                by_project.push(r);
            }
        }

        let mut daily = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT strftime('%Y-%m-%d', updated_at_ms / 1000, 'unixepoch', 'localtime') as day,
                     COALESCE(SUM(total_uncached_input),0),
                     COALESCE(SUM(total_cached_input),0),
                     COALESCE(SUM(total_output),0),
                     COALESCE(SUM(estimated_cost_usd),0.0)
                     FROM sessions WHERE updated_at_ms >= ?1
                     GROUP BY day ORDER BY day DESC LIMIT 30",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![cutoff_ms], |r| {
                    Ok(DailyRollup {
                        day: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        total_uncached_input: r.get::<_, i64>(1)? as u64,
                        total_cached_input: r.get::<_, i64>(2)? as u64,
                        total_output: r.get::<_, i64>(3)? as u64,
                        total_cost_usd: r.get(4)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows.flatten() {
                if !r.day.is_empty() {
                    daily.push(r);
                }
            }
            daily.reverse();
        }

        Ok(AnalyticsSummary {
            days,
            total_sessions: total_sessions as u64,
            total_steps: total_steps as u64,
            total_uncached_input: total_uncached as u64,
            total_cached_input: total_cached as u64,
            total_output: total_output as u64,
            total_cost_usd: total_cost,
            today_cost_usd,
            daily_budget_usd,
            avg_cache_hit_pct,
            by_harness,
            by_model,
            by_project,
            daily,
        })
    }
}
