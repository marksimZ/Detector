use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HarnessKind {
    Agy,
    Cdx,
    Dsh,
    Clc,
    Gem,
    Prx,
}

impl HarnessKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            HarnessKind::Agy => "AGY",
            HarnessKind::Cdx => "CDX",
            HarnessKind::Dsh => "DSH",
            HarnessKind::Clc => "CLC",
            HarnessKind::Gem => "GEM",
            HarnessKind::Prx => "PRX",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.to_uppercase().as_str() {
            "CDX" | "CODEX" => HarnessKind::Cdx,
            "DSH" | "DEEPSEEK" => HarnessKind::Dsh,
            "CLC" | "CLAUDE" => HarnessKind::Clc,
            "GEM" | "GEMINI" => HarnessKind::Gem,
            "PRX" | "PROXY" => HarnessKind::Prx,
            _ => HarnessKind::Agy,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateLimitWindow {
    pub used_pct: f64,
    pub window_minutes: u64,
    pub resets_at_sec: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateLimitInfo {
    pub plan_type: Option<String>,
    pub primary: Option<RateLimitWindow>,
    pub secondary: Option<RateLimitWindow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSummary {
    pub session_id: String,
    pub harness: HarnessKind,
    pub title: String,
    pub cwd: String,
    pub current_model: String,
    pub current_phase: String,
    pub model_switch_count: u32,
    pub distinct_models: Vec<String>,
    pub compaction_count: u32,
    pub surface_tokens: u64,
    pub context_window: u64,
    pub fill_pct: f64,
    pub total_uncached_input: u64,
    pub total_cached_input: u64,
    pub total_cache_write: u64,
    pub total_output: u64,
    pub total_reasoning: u64,
    pub last_cache_hit_pct: f64,
    pub avg_cache_hit_pct: f64,
    pub estimated_cost_usd: f64,
    pub is_subagent: bool,
    pub subagent_count: u32,
    pub started_at: String,
    pub updated_at_ms: i64,
    pub last_activity_ms: i64,
    pub is_archived: bool,
    pub source_path: String,
    pub breakdown_preview: AnatomyPreview,
    pub rate_limit: Option<RateLimitInfo>,
    pub cache_cliff_count: u32,
    pub max_spike_tokens: u64,
    pub parent_session_id: Option<String>,
    pub child_session_ids: Vec<String>,
    pub tree_total_cost_usd: f64,
    pub tree_total_tokens: u64,
    pub selected_model: String,
    pub is_route_mismatch: bool,
    pub mismatch_step_count: u32,
    pub is_orchestrated: bool,
    pub is_orchestrated_relay: bool,
    pub orchestrated_step_count: u32,
    pub title_is_client_summary: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AnatomyPreview {
    pub system_base_tokens: u64,
    pub tools_tokens: u64,
    pub tool_results_tokens: u64,
    pub messages_tokens: u64,
    pub thinking_tokens: u64,
    pub is_inferred_base: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockCategory {
    SystemBase,
    Tools,
    ToolResults,
    Messages,
    Thinking,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextBlock {
    pub block_id: String,
    pub step_seq: i64,
    pub category: BlockCategory,
    pub role_label: String,
    pub title: String,
    pub model: Option<String>,
    pub timestamp: String,
    pub est_tokens: u64,
    pub is_inferred: bool,
    pub evicted: bool,
    pub is_truncated: bool,
    pub content_preview: String,
    pub full_content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnStep {
    pub step_seq: i64,
    pub timestamp: String,
    pub phase: String,
    pub requested_model: String,
    pub routed_model: String,
    pub surface_tokens: u64,
    pub uncached_input: u64,
    pub cached_input: u64,
    pub cache_write: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub cost_usd: f64,
    pub is_compaction: bool,
    pub is_model_switch: bool,
    pub prev_model: Option<String>,
    pub subagent_launched: Option<String>,
    pub latency_ms: u64,
    pub note: Option<String>,
    pub delta_surface_tokens: i64,
    pub cache_hit_pct: f64,
    pub is_cache_cliff: bool,
    pub is_context_spike: bool,
    pub is_route_mismatch: bool,
    pub is_orchestrated_relay: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextAnatomy {
    pub system_base_tokens: u64,
    pub tools_tokens: u64,
    pub tool_results_tokens: u64,
    pub messages_tokens: u64,
    pub thinking_tokens: u64,
    pub active_surface_tokens: u64,
    pub context_window: u64,
    pub is_inferred_base: bool,
    pub base_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionDetail {
    pub summary: SessionSummary,
    pub anatomy: ContextAnatomy,
    pub steps: Vec<TurnStep>,
    pub blocks: Vec<ContextBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutingAlert {
    pub id: String,
    pub session_id: String,
    pub harness: HarnessKind,
    pub kind: String, // "model_switch" | "compaction" | "threshold" | "cache_cliff"
    pub title: String,
    pub detail: String,
    pub severity: String, // "info" | "warn" | "critical"
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCatalogEntry {
    pub model_pattern: String,
    pub display_name: String,
    pub provider: String,
    pub context_window: u64,
    pub input_price_per_m: f64,
    pub cache_read_price_per_m: f64,
    pub cache_write_price_per_m: f64,
    pub output_price_per_m: f64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub warn_threshold_pct: f64,
    pub critical_threshold_pct: f64,
    pub proxy_port: u16,
    pub proxy_enabled: bool,
    pub agy_root: String,
    pub codex_root: String,
    pub dsh_root: String,
    pub claude_root: String,
    pub gemini_root: String,
    pub hud_x: Option<i32>,
    pub hud_y: Option<i32>,
    pub hud_click_through: bool,
    pub autostart_enabled: bool,
    pub daily_budget_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyCallRecord {
    pub id: i64,
    pub timestamp_ms: i64,
    pub protocol: String,
    pub upstream_url: String,
    pub path: String,
    pub status_code: u16,
    pub requested_model: String,
    pub routed_model: String,
    pub surface_tokens: u64,
    pub cached_tokens: u64,
    pub output_tokens: u64,
    pub ttft_ms: u64,
    pub duration_ms: u64,
    pub req_excerpt: String,
    pub resp_excerpt: String,
    pub req_full: String,
    pub resp_full: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyStatus {
    pub running: bool,
    pub port: u16,
    pub total_requests: u64,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchPathHealth {
    pub harness: HarnessKind,
    pub path: String,
    pub exists: bool,
    pub discovered_files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapState {
    pub sessions: Vec<SessionSummary>,
    pub recent_alerts: Vec<RoutingAlert>,
    pub proxy_status: ProxyStatus,
    pub settings: AppSettings,
    pub watch_health: Vec<WatchPathHealth>,
    pub today_cost_usd: f64,
    pub active_session_id: Option<String>,
    pub active_harness: Option<HarnessKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarnessRollup {
    pub harness: HarnessKind,
    pub session_count: u64,
    pub total_uncached_input: u64,
    pub total_cached_input: u64,
    pub total_output: u64,
    pub total_cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRollup {
    pub model: String,
    pub step_count: u64,
    pub total_uncached_input: u64,
    pub total_cached_input: u64,
    pub total_output: u64,
    pub total_cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectRollup {
    pub cwd: String,
    pub session_count: u64,
    pub total_tokens: u64,
    pub total_cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyRollup {
    pub day: String,
    pub total_uncached_input: u64,
    pub total_cached_input: u64,
    pub total_output: u64,
    pub total_cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsSummary {
    pub days: u32,
    pub total_sessions: u64,
    pub total_steps: u64,
    pub total_uncached_input: u64,
    pub total_cached_input: u64,
    pub total_output: u64,
    pub total_cost_usd: f64,
    pub today_cost_usd: f64,
    pub daily_budget_usd: f64,
    pub avg_cache_hit_pct: f64,
    pub by_harness: Vec<HarnessRollup>,
    pub by_model: Vec<ModelRollup>,
    pub by_project: Vec<ProjectRollup>,
    pub daily: Vec<DailyRollup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryUpdatePayload {
    pub sessions: Vec<SessionSummary>,
    pub new_alerts: Vec<RoutingAlert>,
    pub proxy_status: ProxyStatus,
    pub today_cost_usd: f64,
    pub active_session_id: Option<String>,
    pub active_harness: Option<HarnessKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FocusUpdatePayload {
    pub active_session_id: Option<String>,
    pub active_harness: Option<HarnessKind>,
    pub foreground_app: String,
}
