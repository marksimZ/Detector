use crate::adapters::client_meta::concise_short_title;
use crate::adapters::diagnostics::enrich_steps_and_summary;
use crate::adapters::token_est::{clean_title, estimate_tokens, make_preview};
use crate::adapters::TelemetryCoordinator;
use crate::db::Database;
use crate::models::{
    AnatomyPreview, AppSettings, BlockCategory, ContextAnatomy, ContextBlock, HarnessKind,
    ProxyCallRecord, ProxyStatus, RoutingAlert, SessionDetail, SessionSummary, TurnStep,
};
use crate::pricing::PricingResolver;
use axum::body::Body;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::Router;
use bytes::Bytes;
use futures_util::StreamExt;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::{mpsc, oneshot};

pub type ProxyUpdateCallback = Arc<dyn Fn(ProxyCallRecord, Option<RoutingAlert>) + Send + Sync>;

#[derive(Clone)]
pub struct ProxySharedState {
    pub client: reqwest::Client,
    pub db: Database,
    pub coordinator: Arc<Mutex<TelemetryCoordinator>>,
    pub pricing: Arc<Mutex<PricingResolver>>,
    pub settings: Arc<Mutex<AppSettings>>,
    pub total_requests: Arc<AtomicU64>,
    pub on_update: Option<ProxyUpdateCallback>,
}

pub struct ProxyController {
    shutdown_tx: Option<oneshot::Sender<()>>,
    pub running: Arc<AtomicBool>,
    pub port: u16,
    pub total_requests: Arc<AtomicU64>,
    pub last_error: Arc<Mutex<Option<String>>>,
}

impl ProxyController {
    pub fn new() -> Self {
        Self {
            shutdown_tx: None,
            running: Arc::new(AtomicBool::new(false)),
            port: 17890,
            total_requests: Arc::new(AtomicU64::new(0)),
            last_error: Arc::new(Mutex::new(None)),
        }
    }

    pub fn status(&self) -> ProxyStatus {
        ProxyStatus {
            running: self.running.load(Ordering::Relaxed),
            port: self.port,
            total_requests: self.total_requests.load(Ordering::Relaxed),
            last_error: self.last_error.lock().ok().and_then(|g| g.clone()),
        }
    }

    pub fn stop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        self.running.store(false, Ordering::Relaxed);
    }

    pub async fn start(
        &mut self,
        port: u16,
        state: ProxySharedState,
    ) -> Result<u16, String> {
        self.stop();
        self.port = port;
        *self.last_error.lock().unwrap() = None;

        let addr = format!("127.0.0.1:{port}");
        let listener = match tokio::net::TcpListener::bind(&addr).await {
            Ok(l) => l,
            Err(e) => {
                let msg = format!("Failed to bind {addr}: {e}");
                *self.last_error.lock().unwrap() = Some(msg.clone());
                return Err(msg);
            }
        };
        let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
        self.port = bound_port;

        let router = build_proxy_router(state);
        let (tx, rx) = oneshot::channel::<()>();
        self.shutdown_tx = Some(tx);
        self.running.store(true, Ordering::Relaxed);
        let running_flag = self.running.clone();
        let err_slot = self.last_error.clone();

        tokio::spawn(async move {
            let res = axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await;
            running_flag.store(false, Ordering::Relaxed);
            if let Err(e) = res {
                *err_slot.lock().unwrap() = Some(format!("Proxy server error: {e}"));
            }
        });

        Ok(bound_port)
    }
}

pub fn build_proxy_router(state: ProxySharedState) -> Router {
    Router::new()
        .route("/openai/*path", any(handle_openai))
        .route("/anthropic/*path", any(handle_anthropic))
        .route("/gemini/*path", any(handle_gemini))
        .route("/deepseek/*path", any(handle_deepseek))
        .route("/upstream/:origin/*path", any(handle_custom_upstream))
        .with_state(state)
}

async fn handle_openai(
    State(st): State<ProxySharedState>,
    AxumPath(path): AxumPath<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    forward_request(
        st,
        "openai",
        "https://api.openai.com",
        &path,
        method,
        uri,
        headers,
        body,
    )
    .await
}

async fn handle_anthropic(
    State(st): State<ProxySharedState>,
    AxumPath(path): AxumPath<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    forward_request(
        st,
        "anthropic",
        "https://api.anthropic.com",
        &path,
        method,
        uri,
        headers,
        body,
    )
    .await
}

async fn handle_gemini(
    State(st): State<ProxySharedState>,
    AxumPath(path): AxumPath<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    forward_request(
        st,
        "gemini",
        "https://generativelanguage.googleapis.com",
        &path,
        method,
        uri,
        headers,
        body,
    )
    .await
}

async fn handle_deepseek(
    State(st): State<ProxySharedState>,
    AxumPath(path): AxumPath<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    forward_request(
        st,
        "deepseek",
        "https://api.deepseek.com",
        &path,
        method,
        uri,
        headers,
        body,
    )
    .await
}

async fn handle_custom_upstream(
    State(st): State<ProxySharedState>,
    AxumPath((encoded_origin, path)): AxumPath<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let decoded = urlencoding::decode(&encoded_origin)
        .map(|c| c.into_owned())
        .unwrap_or(encoded_origin);
    let trimmed = decoded.trim_end_matches('/');
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return (
            StatusCode::BAD_REQUEST,
            "Invalid encoded upstream origin (must start with http:// or https://)",
        )
            .into_response();
    }
    forward_request(
        st,
        "upstream",
        trimmed,
        &path,
        method,
        uri,
        headers,
        body,
    )
    .await
}

#[derive(Default)]
struct ParsedReqMeta {
    requested_model: String,
    system_text: String,
    tools_text: String,
    messages_preview: String,
    session_hint: Option<String>,
    blocks: Vec<(BlockCategory, String, String)>,
}

fn parse_request_meta(protocol: &str, path: &str, headers: &HeaderMap, body: &[u8]) -> ParsedReqMeta {
    let mut meta = ParsedReqMeta::default();
    meta.session_hint = headers
        .get("x-session-id")
        .or_else(|| headers.get("x-detector-session"))
        .and_then(|v| v.to_str().ok())
        .map(String::from);

    let json: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(_) => return meta,
    };

    if let Some(m) = json.get("model").and_then(|v| v.as_str()) {
        meta.requested_model = m.to_string();
    } else if protocol == "gemini" || path.contains("generateContent") {
        // Extract from models/<model>:generateContent
        if let Some(pos) = path.find("models/") {
            let after = &path[pos + 7..];
            meta.requested_model = after.split(':').next().unwrap_or("").to_string();
        }
    }

    // System / Instructions
    if let Some(sys) = json.get("system").or_else(|| json.get("instructions")) {
        let s = if let Some(txt) = sys.as_str() {
            txt.to_string()
        } else {
            serde_json::to_string_pretty(sys).unwrap_or_default()
        };
        if !s.trim().is_empty() {
            meta.system_text = s.clone();
            meta.blocks
                .push((BlockCategory::SystemBase, "System Prompt".into(), s));
        }
    }
    if let Some(si) = json.get("systemInstruction") {
        let s = serde_json::to_string_pretty(si).unwrap_or_default();
        meta.system_text = s.clone();
        meta.blocks
            .push((BlockCategory::SystemBase, "System Instruction".into(), s));
    }

    // Tools
    if let Some(tools) = json.get("tools") {
        let s = serde_json::to_string_pretty(tools).unwrap_or_default();
        if !s.is_empty() && s != "[]" {
            meta.tools_text = s.clone();
            meta.blocks
                .push((BlockCategory::Tools, "Tool Definitions".into(), s));
        }
    }

    // Messages / Input / Contents
    if let Some(msgs) = json
        .get("messages")
        .or_else(|| json.get("input"))
        .or_else(|| json.get("contents"))
        .and_then(|v| v.as_array())
    {
        for (i, m) in msgs.iter().enumerate() {
            let role = m
                .get("role")
                .and_then(|v| v.as_str())
                .unwrap_or("item");
            let txt = serde_json::to_string_pretty(
                m.get("content")
                    .or_else(|| m.get("parts"))
                    .unwrap_or(m),
            )
            .unwrap_or_default();
            if role == "system" || role == "developer" {
                meta.system_text.push_str(&txt);
                meta.blocks
                    .push((BlockCategory::SystemBase, format!("Msg ({role})"), txt));
            } else {
                if i == msgs.len().saturating_sub(1) && meta.messages_preview.is_empty() {
                    meta.messages_preview = clean_title(&txt, 72);
                }
                meta.blocks
                    .push((BlockCategory::Messages, format!("Msg ({role})"), txt));
            }
        }
    }

    meta
}

#[derive(Default)]
pub struct ParsedRespUsage {
    routed_model: String,
    surface_tokens: u64,
    cached_tokens: u64,
    cache_write_tokens: u64,
    output_tokens: u64,
    reasoning_tokens: u64,
    excerpt: String,
}

fn extract_usage_from_value(v: &Value, out: &mut ParsedRespUsage) {
    // Model field across OpenAI / Anthropic / Gemini
    if let Some(m) = v
        .get("model")
        .or_else(|| v.get("modelVersion"))
        .or_else(|| v.get("message").and_then(|msg| msg.get("model")))
        .or_else(|| v.get("response").and_then(|r| r.get("model")))
        .and_then(|x| x.as_str())
    {
        if !m.is_empty() {
            out.routed_model = m.to_string();
        }
    }

    // OpenAI Chat Completions / Responses API
    if let Some(u) = v
        .get("usage")
        .or_else(|| v.get("response").and_then(|r| r.get("usage")))
        .or_else(|| v.get("message").and_then(|m| m.get("usage")))
    {
        // Responses API
        if let Some(inp) = u.get("input_tokens").and_then(|x| x.as_u64()) {
            let cache_read = u
                .get("cache_read_input_tokens")
                .or_else(|| {
                    u.get("input_tokens_details")
                        .and_then(|d| d.get("cached_tokens"))
                })
                .and_then(|x| x.as_u64())
                .unwrap_or(0);
            let cache_write = u
                .get("cache_creation_input_tokens")
                .and_then(|x| x.as_u64())
                .unwrap_or(0);
            // Anthropic: input_tokens is uncached; OpenAI Responses: input_tokens includes cached
            let is_anthropic = u.get("cache_read_input_tokens").is_some()
                || u.get("cache_creation_input_tokens").is_some();
            out.surface_tokens = if is_anthropic {
                inp + cache_read + cache_write
            } else {
                inp
            };
            out.cached_tokens = cache_read;
            out.cache_write_tokens = cache_write;
        } else if let Some(pt) = u.get("prompt_tokens").and_then(|x| x.as_u64()) {
            out.surface_tokens = pt;
            let cached = u
                .get("prompt_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
                .or_else(|| u.get("prompt_cache_hit_tokens"))
                .and_then(|x| x.as_u64())
                .unwrap_or(0);
            out.cached_tokens = cached;
        }

        if let Some(ot) = u
            .get("output_tokens")
            .or_else(|| u.get("completion_tokens"))
            .and_then(|x| x.as_u64())
        {
            out.output_tokens = ot;
        }
        if let Some(rt) = u
            .get("output_tokens_details")
            .or_else(|| u.get("completion_tokens_details"))
            .and_then(|d| d.get("reasoning_tokens"))
            .and_then(|x| x.as_u64())
        {
            out.reasoning_tokens = rt;
        }
    }

    // Gemini usageMetadata
    if let Some(um) = v.get("usageMetadata") {
        let pt = um
            .get("promptTokenCount")
            .and_then(|x| x.as_u64())
            .unwrap_or(0);
        let ct = um
            .get("cachedContentTokenCount")
            .and_then(|x| x.as_u64())
            .unwrap_or(0);
        let ot = um
            .get("candidatesTokenCount")
            .and_then(|x| x.as_u64())
            .unwrap_or(0);
        let tt = um
            .get("thoughtsTokenCount")
            .and_then(|x| x.as_u64())
            .unwrap_or(0);
        if pt > 0 {
            out.surface_tokens = pt;
        }
        if ct > 0 {
            out.cached_tokens = ct;
        }
        if ot > 0 {
            out.output_tokens = ot + tt;
        }
        out.reasoning_tokens = tt;
    }
}

pub fn parse_response_payload(raw: &[u8]) -> ParsedRespUsage {
    let mut out = ParsedRespUsage::default();
    let text = String::from_utf8_lossy(raw);
    out.excerpt = make_preview(&text, 600);

    // Try plain JSON first
    if let Ok(v) = serde_json::from_str::<Value>(&text) {
        extract_usage_from_value(&v, &mut out);
        return out;
    }

    // Parse SSE lines ("data: {...}")
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(data) = trimmed.strip_prefix("data:") {
            let payload = data.trim();
            if payload == "[DONE]" || payload.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(payload) {
                extract_usage_from_value(&v, &mut out);
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
async fn forward_request(
    st: ProxySharedState,
    protocol: &str,
    upstream_base: &str,
    subpath: &str,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let started = Instant::now();
    let now_ms = chrono::Utc::now().timestamp_millis();
    st.total_requests.fetch_add(1, Ordering::Relaxed);

    let clean_subpath = subpath.trim_start_matches('/');
    let mut target_url = format!("{upstream_base}/{clean_subpath}");
    if let Some(q) = uri.query() {
        target_url.push('?');
        target_url.push_str(q);
    }

    let req_meta = parse_request_meta(protocol, clean_subpath, &headers, &body);
    let req_str = String::from_utf8_lossy(&body);
    let req_excerpt = make_preview(&req_str, 600);
    let req_full: String = req_str.chars().take(262_144).collect();

    let mut req_builder = st.client.request(
        reqwest::Method::from_bytes(method.as_str().as_bytes()).unwrap_or(reqwest::Method::POST),
        &target_url,
    );

    for (k, v) in &headers {
        let name_lower = k.as_str().to_ascii_lowercase();
        if name_lower == "host"
            || name_lower == "content-length"
            || name_lower == "accept-encoding"
        {
            continue;
        }
        if let Ok(rname) = reqwest::header::HeaderName::from_bytes(k.as_str().as_bytes()) {
            if let Ok(rval) = reqwest::header::HeaderValue::from_bytes(v.as_bytes()) {
                req_builder = req_builder.header(rname, rval);
            }
        }
    }

    let upstream_resp = match req_builder.body(body.clone()).send().await {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                format!("Detector proxy upstream error ({target_url}): {e}"),
            )
                .into_response();
        }
    };

    let status_code = upstream_resp.status().as_u16();
    let mut resp_builder = Response::builder().status(status_code);
    for (k, v) in upstream_resp.headers() {
        let name_lower = k.as_str().to_ascii_lowercase();
        if name_lower == "transfer-encoding" || name_lower == "content-length" {
            continue;
        }
        resp_builder = resp_builder.header(k.as_str(), v.as_bytes());
    }

    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(32);
    let mut stream = upstream_resp.bytes_stream();

    let st_bg = st.clone();
    let proto_str = protocol.to_string();
    let upstream_str = upstream_base.to_string();
    let path_str = clean_subpath.to_string();

    tokio::spawn(async move {
        let mut captured = Vec::<u8>::new();
        let mut ttft_ms: Option<u64> = None;
        while let Some(chunk_res) = stream.next().await {
            match chunk_res {
                Ok(chunk) => {
                    if ttft_ms.is_none() {
                        ttft_ms = Some(started.elapsed().as_millis() as u64);
                    }
                    if captured.len() < 2 * 1024 * 1024 {
                        captured.extend_from_slice(&chunk);
                    }
                    if tx.send(Ok(chunk)).await.is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx
                        .send(Err(std::io::Error::new(std::io::ErrorKind::Other, e)))
                        .await;
                    break;
                }
            }
        }

        let duration_ms = started.elapsed().as_millis() as u64;
        let resp_meta = parse_response_payload(&captured);
        let resp_full: String = String::from_utf8_lossy(&captured).chars().take(262_144).collect();
        let routed_model = if resp_meta.routed_model.is_empty() {
            req_meta.requested_model.clone()
        } else {
            resp_meta.routed_model.clone()
        };

        let rec = ProxyCallRecord {
            id: 0,
            timestamp_ms: now_ms,
            protocol: proto_str.clone(),
            upstream_url: upstream_str.clone(),
            path: path_str.clone(),
            status_code,
            requested_model: req_meta.requested_model.clone(),
            routed_model: routed_model.clone(),
            surface_tokens: resp_meta.surface_tokens,
            cached_tokens: resp_meta.cached_tokens,
            output_tokens: resp_meta.output_tokens,
            ttft_ms: ttft_ms.unwrap_or(duration_ms),
            duration_ms,
            req_excerpt,
            resp_excerpt: resp_meta.excerpt.clone(),
            req_full,
            resp_full,
        };
        let _ = st_bg.db.insert_proxy_log(&rec);

        // Update virtual proxy session so Proxy calls appear in HUD & Inspector
        let alert = record_proxy_session(
            &st_bg,
            &proto_str,
            &upstream_str,
            &req_meta,
            &rec,
            &resp_meta,
        );

        if let Some(cb) = &st_bg.on_update {
            cb(rec, alert);
        }
    });

    let body_stream = tokio_stream::wrappers::ReceiverStream::new(rx);
    resp_builder
        .body(Body::from_stream(body_stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn record_proxy_session(
    st: &ProxySharedState,
    protocol: &str,
    upstream: &str,
    req_meta: &ParsedReqMeta,
    rec: &ProxyCallRecord,
    resp_meta: &ParsedRespUsage,
) -> Option<RoutingAlert> {
    let session_key = if let Some(hint) = &req_meta.session_hint {
        format!("prx:{hint}")
    } else {
        let mut hasher = Sha256::new();
        hasher.update(protocol.as_bytes());
        hasher.update(upstream.as_bytes());
        hasher.update(req_meta.system_text.as_bytes());
        let digest = format!("{:x}", hasher.finalize());
        format!("prx:{protocol}-{}", &digest[..10])
    };

    let pricing = st.pricing.lock().ok()?;
    let settings = st.settings.lock().ok()?.clone();
    let mut coord = st.coordinator.lock().ok()?;

    let uncached = rec.surface_tokens.saturating_sub(rec.cached_tokens);
    let cost = pricing.compute_cost_usd(
        &rec.routed_model,
        uncached,
        rec.cached_tokens,
        resp_meta.cache_write_tokens,
        rec.output_tokens,
    );
    let ctx_win = pricing.resolve_context_window(&rec.routed_model, None);
    let fill_pct = if ctx_win > 0 {
        (rec.surface_tokens as f64 / ctx_win as f64) * 100.0
    } else {
        0.0
    };
    let last_cache_hit_pct = if rec.surface_tokens > 0 {
        (rec.cached_tokens as f64 / rec.surface_tokens as f64) * 100.0
    } else {
        0.0
    };

    let mut sys_base = 0u64;
    let mut tools_t = 0u64;
    let mut msgs_t = 0u64;
    let mut new_blocks = Vec::new();
    for (idx, (cat, role, content)) in req_meta.blocks.iter().enumerate() {
        let est = estimate_tokens(content);
        match cat {
            BlockCategory::SystemBase => sys_base += est,
            BlockCategory::Tools => tools_t += est,
            _ => msgs_t += est,
        }
        new_blocks.push(ContextBlock {
            block_id: format!("prx-{}-{idx}", rec.timestamp_ms),
            step_seq: 1,
            category: *cat,
            role_label: role.clone(),
            title: clean_title(content, 56),
            model: Some(rec.routed_model.clone()),
            timestamp: chrono::DateTime::from_timestamp_millis(rec.timestamp_ms)
                .map(|d| d.to_rfc3339())
                .unwrap_or_default(),
            est_tokens: est,
            is_inferred: false,
            evicted: false,
            is_truncated: false,
            content_preview: make_preview(content, 220),
            full_content: Some(content.clone()),
        });
    }

    let silent_remap = !req_meta.requested_model.is_empty()
        && !rec.routed_model.is_empty()
        && req_meta.requested_model != rec.routed_model;

    let mut emitted_alert: Option<RoutingAlert> = None;

    let entry = coord
        .proxy_sessions
        .entry(session_key.clone())
        .or_insert_with(|| {
            let title = if !req_meta.messages_preview.is_empty() {
                concise_short_title(&req_meta.messages_preview, 22)
            } else {
                format!("Proxy {protocol} ({})", rec.routed_model)
            };
            SessionDetail {
                summary: SessionSummary {
                    session_id: session_key.clone(),
                    harness: HarnessKind::Prx,
                    title,
                    cwd: upstream.to_string(),
                    current_model: rec.routed_model.clone(),
                    current_phase: "Proxy Stream".to_string(),
                    model_switch_count: 0,
                    distinct_models: vec![rec.routed_model.clone()],
                    compaction_count: 0,
                    surface_tokens: rec.surface_tokens,
                    context_window: ctx_win,
                    fill_pct,
                    total_uncached_input: 0,
                    total_cached_input: 0,
                    total_cache_write: 0,
                    total_output: 0,
                    total_reasoning: 0,
                    last_cache_hit_pct,
                    avg_cache_hit_pct: last_cache_hit_pct,
                    estimated_cost_usd: 0.0,
                    is_subagent: false,
                    subagent_count: 0,
                    started_at: chrono::DateTime::from_timestamp_millis(rec.timestamp_ms)
                        .map(|d| d.to_rfc3339())
                        .unwrap_or_default(),
                    updated_at_ms: rec.timestamp_ms,
                    last_activity_ms: rec.timestamp_ms,
                    is_archived: false,
                    source_path: format!("http://127.0.0.1/{protocol}"),
                    breakdown_preview: AnatomyPreview::default(),
                    rate_limit: None,
                    cache_cliff_count: 0,
                    max_spike_tokens: 0,
                    parent_session_id: None,
                    child_session_ids: Vec::new(),
                    tree_total_cost_usd: 0.0,
                    tree_total_tokens: 0,
                    selected_model: req_meta.requested_model.clone(),
                    is_route_mismatch: false,
                    mismatch_step_count: 0,
                    is_orchestrated: false,
                    is_orchestrated_relay: false,
                    orchestrated_step_count: 0,
                    title_is_client_summary: false,
                },
                anatomy: ContextAnatomy {
                    system_base_tokens: sys_base,
                    tools_tokens: tools_t,
                    tool_results_tokens: 0,
                    messages_tokens: msgs_t,
                    thinking_tokens: 0,
                    active_surface_tokens: rec.surface_tokens,
                    context_window: ctx_win,
                    is_inferred_base: false,
                    base_note: "精确采集自本地透传代理 HTTP/SSE 原始请求体".to_string(),
                },
                steps: Vec::new(),
                blocks: Vec::new(),
            }
        });

    let prev_summary = entry.summary.clone();
    let prev_model = entry.summary.current_model.clone();
    let is_switch = !prev_model.is_empty() && prev_model != rec.routed_model;
    if is_switch {
        entry.summary.model_switch_count += 1;
    }
    let seen: HashSet<String> = entry.summary.distinct_models.iter().cloned().collect();
    if !rec.routed_model.is_empty() && !seen.contains(&rec.routed_model) {
        entry.summary.distinct_models.push(rec.routed_model.clone());
    }

    let step_seq = (entry.steps.len() as i64) + 1;
    entry.steps.push(TurnStep {
        step_seq,
        timestamp: chrono::DateTime::from_timestamp_millis(rec.timestamp_ms)
            .map(|d| d.to_rfc3339())
            .unwrap_or_default(),
        phase: if silent_remap {
            "Upstream Remapped".to_string()
        } else {
            format!("Proxy ({protocol})")
        },
        requested_model: req_meta.requested_model.clone(),
        routed_model: rec.routed_model.clone(),
        surface_tokens: rec.surface_tokens,
        uncached_input: uncached,
        cached_input: rec.cached_tokens,
        cache_write: resp_meta.cache_write_tokens,
        output_tokens: rec.output_tokens,
        reasoning_tokens: resp_meta.reasoning_tokens,
        cost_usd: cost,
        is_compaction: false,
        is_model_switch: is_switch || silent_remap,
        prev_model: if is_switch {
            Some(prev_model)
        } else if silent_remap {
            Some(req_meta.requested_model.clone())
        } else {
            None
        },
        subagent_launched: None,
        latency_ms: rec.duration_ms,
        note: Some(format!("TTFT {}ms · HTTP {}", rec.ttft_ms, rec.status_code)),
        delta_surface_tokens: 0,
        cache_hit_pct: 0.0,
        is_cache_cliff: false,
        is_context_spike: false,
        is_route_mismatch: false,
        is_orchestrated_relay: false,
    });

    if !req_meta.requested_model.is_empty() {
        entry.summary.selected_model = req_meta.requested_model.clone();
    }
    entry.summary.current_model = rec.routed_model.clone();
    entry.summary.surface_tokens = rec.surface_tokens;
    entry.summary.context_window = ctx_win;
    entry.summary.fill_pct = fill_pct;
    entry.summary.total_uncached_input += uncached;
    entry.summary.total_cached_input += rec.cached_tokens;
    entry.summary.total_cache_write += resp_meta.cache_write_tokens;
    entry.summary.total_output += rec.output_tokens;
    entry.summary.total_reasoning += resp_meta.reasoning_tokens;
    entry.summary.last_cache_hit_pct = last_cache_hit_pct;
    let tot_in =
        (entry.summary.total_uncached_input + entry.summary.total_cached_input).max(1) as f64;
    entry.summary.avg_cache_hit_pct =
        (entry.summary.total_cached_input as f64 / tot_in) * 100.0;
    entry.summary.estimated_cost_usd += cost;
    entry.summary.tree_total_cost_usd = entry.summary.estimated_cost_usd;
    entry.summary.tree_total_tokens =
        entry.summary.total_uncached_input + entry.summary.total_cached_input + entry.summary.total_output;
    entry.summary.updated_at_ms = rec.timestamp_ms;
    entry.summary.breakdown_preview = AnatomyPreview {
        system_base_tokens: sys_base,
        tools_tokens: tools_t,
        tool_results_tokens: 0,
        messages_tokens: msgs_t,
        thinking_tokens: 0,
        is_inferred_base: false,
    };

    entry.anatomy.system_base_tokens = sys_base;
    entry.anatomy.tools_tokens = tools_t;
    entry.anatomy.messages_tokens = msgs_t;
    entry.anatomy.active_surface_tokens = rec.surface_tokens;
    entry.anatomy.context_window = ctx_win;
    if !new_blocks.is_empty() {
        entry.blocks = new_blocks;
    }

    enrich_steps_and_summary(&mut entry.steps, &mut entry.summary);

    let _ = st.db.upsert_session_with_steps(&entry.summary, &entry.steps);

    let mut alerts = Vec::new();
    if silent_remap {
        alerts.push(RoutingAlert {
            id: uuid::Uuid::new_v4().to_string(),
            session_id: entry.summary.session_id.clone(),
            harness: HarnessKind::Prx,
            kind: "model_switch".into(),
            title: format!("Remapped: {} → {}", req_meta.requested_model, rec.routed_model),
            detail: format!("Upstream {upstream} silently routed model"),
            severity: "warn".into(),
            timestamp_ms: rec.timestamp_ms,
        });
    } else {
        TelemetryCoordinator::detect_alerts(&prev_summary, &entry.summary, &settings, &mut alerts);
    }

    if let Some(first) = alerts.into_iter().next() {
        coord.recent_alerts.insert(0, first.clone());
        coord.recent_alerts.truncate(30);
        emitted_alert = Some(first);
    }

    emitted_alert
}
