export type HarnessKind = "AGY" | "CDX" | "DSH" | "CLC" | "GEM" | "PRX";

export type BlockCategory =
  | "system_base"
  | "tools"
  | "tool_results"
  | "messages"
  | "thinking";

export interface AnatomyPreview {
  system_base_tokens: number;
  tools_tokens: number;
  tool_results_tokens: number;
  messages_tokens: number;
  thinking_tokens: number;
  is_inferred_base: boolean;
}

export interface RateLimitWindow {
  used_pct: number;
  window_minutes: number;
  resets_at_sec: number;
}

export interface RateLimitInfo {
  plan_type: string | null;
  primary: RateLimitWindow | null;
  secondary: RateLimitWindow | null;
}

export interface SessionSummary {
  session_id: string;
  harness: HarnessKind;
  title: string;
  cwd: string;
  current_model: string;
  current_phase: string;
  model_switch_count: number;
  distinct_models: string[];
  compaction_count: number;
  surface_tokens: number;
  context_window: number;
  fill_pct: number;
  total_uncached_input: number;
  total_cached_input: number;
  total_cache_write: number;
  total_output: number;
  total_reasoning: number;
  last_cache_hit_pct: number;
  avg_cache_hit_pct: number;
  estimated_cost_usd: number;
  is_subagent: boolean;
  subagent_count: number;
  started_at: string;
  updated_at_ms: number;
  last_activity_ms: number;
  is_archived: boolean;
  source_path: string;
  breakdown_preview: AnatomyPreview;
  rate_limit: RateLimitInfo | null;
  cache_cliff_count: number;
  max_spike_tokens: number;
  parent_session_id: string | null;
  child_session_ids: string[];
  tree_total_cost_usd: number;
  tree_total_tokens: number;
  selected_model: string;
  is_route_mismatch: boolean;
  mismatch_step_count: number;
  is_orchestrated: boolean;
  is_orchestrated_relay: boolean;
  orchestrated_step_count: number;
  title_is_client_summary: boolean;
}

export interface ContextBlock {
  block_id: string;
  step_seq: number;
  category: BlockCategory;
  role_label: string;
  title: string;
  model: string | null;
  timestamp: string;
  est_tokens: number;
  is_inferred: boolean;
  evicted: boolean;
  is_truncated: boolean;
  content_preview: string;
  full_content: string | null;
}

export interface TurnStep {
  step_seq: number;
  timestamp: string;
  phase: string;
  requested_model: string;
  routed_model: string;
  surface_tokens: number;
  uncached_input: number;
  cached_input: number;
  cache_write: number;
  output_tokens: number;
  reasoning_tokens: number;
  cost_usd: number;
  is_compaction: boolean;
  is_model_switch: boolean;
  prev_model: string | null;
  subagent_launched: string | null;
  latency_ms: number;
  note: string | null;
  delta_surface_tokens: number;
  cache_hit_pct: number;
  is_cache_cliff: boolean;
  is_context_spike: boolean;
  is_route_mismatch: boolean;
  is_orchestrated_relay: boolean;
}

export interface ContextAnatomy {
  system_base_tokens: number;
  tools_tokens: number;
  tool_results_tokens: number;
  messages_tokens: number;
  thinking_tokens: number;
  active_surface_tokens: number;
  context_window: number;
  is_inferred_base: boolean;
  base_note: string;
}

export interface SessionDetail {
  summary: SessionSummary;
  anatomy: ContextAnatomy;
  steps: TurnStep[];
  blocks: ContextBlock[];
}

export interface RoutingAlert {
  id: string;
  session_id: string;
  harness: HarnessKind;
  kind: "model_switch" | "compaction" | "threshold" | "cache_cliff" | string;
  title: string;
  detail: string;
  severity: "info" | "warn" | "critical" | string;
  timestamp_ms: number;
}

export interface ModelCatalogEntry {
  model_pattern: string;
  display_name: string;
  provider: string;
  context_window: number;
  input_price_per_m: number;
  cache_read_price_per_m: number;
  cache_write_price_per_m: number;
  output_price_per_m: number;
  updated_at: number;
}

export interface AppSettings {
  warn_threshold_pct: number;
  critical_threshold_pct: number;
  proxy_port: number;
  proxy_enabled: boolean;
  agy_root: string;
  codex_root: string;
  dsh_root: string;
  claude_root: string;
  gemini_root: string;
  hud_x: number | null;
  hud_y: number | null;
  hud_click_through: boolean;
  autostart_enabled: boolean;
  daily_budget_usd: number;
}

export interface ProxyCallRecord {
  id: number;
  timestamp_ms: number;
  protocol: string;
  upstream_url: string;
  path: string;
  status_code: number;
  requested_model: string;
  routed_model: string;
  surface_tokens: number;
  cached_tokens: number;
  output_tokens: number;
  ttft_ms: number;
  duration_ms: number;
  req_excerpt: string;
  resp_excerpt: string;
  req_full: string;
  resp_full: string;
}

export interface ProxyStatus {
  running: boolean;
  port: number;
  total_requests: number;
  last_error: string | null;
}

export interface WatchPathHealth {
  harness: HarnessKind;
  path: string;
  exists: boolean;
  discovered_files: number;
}

export interface BootstrapState {
  sessions: SessionSummary[];
  recent_alerts: RoutingAlert[];
  proxy_status: ProxyStatus;
  settings: AppSettings;
  watch_health: WatchPathHealth[];
  today_cost_usd: number;
  active_session_id: string | null;
  active_harness: HarnessKind | null;
}

export interface HarnessRollup {
  harness: HarnessKind;
  session_count: number;
  total_uncached_input: number;
  total_cached_input: number;
  total_output: number;
  total_cost_usd: number;
}

export interface ModelRollup {
  model: string;
  step_count: number;
  total_uncached_input: number;
  total_cached_input: number;
  total_output: number;
  total_cost_usd: number;
}

export interface ProjectRollup {
  cwd: string;
  session_count: number;
  total_tokens: number;
  total_cost_usd: number;
}

export interface DailyRollup {
  day: string;
  total_uncached_input: number;
  total_cached_input: number;
  total_output: number;
  total_cost_usd: number;
}

export interface AnalyticsSummary {
  days: number;
  total_sessions: number;
  total_steps: number;
  total_uncached_input: number;
  total_cached_input: number;
  total_output: number;
  total_cost_usd: number;
  today_cost_usd: number;
  daily_budget_usd: number;
  avg_cache_hit_pct: number;
  by_harness: HarnessRollup[];
  by_model: ModelRollup[];
  by_project: ProjectRollup[];
  daily: DailyRollup[];
}

export interface TelemetryUpdatePayload {
  sessions: SessionSummary[];
  new_alerts: RoutingAlert[];
  proxy_status: ProxyStatus;
  today_cost_usd: number;
  active_session_id: string | null;
  active_harness: HarnessKind | null;
}

export interface FocusUpdatePayload {
  active_session_id: string | null;
  active_harness: HarnessKind | null;
  foreground_app: string;
}
