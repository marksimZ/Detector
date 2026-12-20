import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import type {
  AnalyticsSummary,
  AppSettings,
  BootstrapState,
  FocusUpdatePayload,
  ModelCatalogEntry,
  ProxyCallRecord,
  ProxyStatus,
  SessionDetail,
  SessionSummary,
  TelemetryUpdatePayload,
} from "../types/telemetry";

export const api = {
  getBootstrapState: () => invoke<BootstrapState>("get_bootstrap_state"),
  getSessionDetail: (sessionId: string) =>
    invoke<SessionDetail>("get_session_detail", { sessionId }),
  getContextBlockContent: (sessionId: string, blockId: string) =>
    invoke<string>("get_context_block_content", { sessionId, blockId }),
  getAnalyticsSummary: (days: number) =>
    invoke<AnalyticsSummary>("get_analytics_summary", { days }),
  exportAnalyticsReport: (days: number, format: "csv" | "json") =>
    invoke<string>("export_analytics_report", { days, format }),
  getProxyStatusAndLogs: () =>
    invoke<[ProxyStatus, ProxyCallRecord[]]>("get_proxy_status_and_logs"),
  toggleProxy: (enabled: boolean, port: number) =>
    invoke<ProxyStatus>("toggle_proxy", { enabled, port }),
  getModelCatalog: () => invoke<ModelCatalogEntry[]>("get_model_catalog"),
  upsertModelCatalogEntry: (entry: ModelCatalogEntry) =>
    invoke<ModelCatalogEntry[]>("upsert_model_catalog_entry", { entry }),
  deleteModelCatalogEntry: (pattern: string) =>
    invoke<ModelCatalogEntry[]>("delete_model_catalog_entry", { pattern }),
  updateAppSettings: (settings: AppSettings) =>
    invoke<AppSettings>("update_app_settings", { settings }),
  setHudClickThrough: (enabled: boolean) =>
    invoke<boolean>("set_hud_click_through", { enabled }),
  setAutostart: (enabled: boolean) =>
    invoke<boolean>("set_autostart", { enabled }),
  focusSessionInDashboard: (sessionId: string) =>
    invoke<void>("focus_session_in_dashboard", { sessionId }),
  toggleHudVisibility: (show?: boolean) =>
    invoke<boolean>("toggle_hud_visibility", { show: show ?? null }),
  forceRescanNow: () => invoke<SessionSummary[]>("force_rescan_now"),
  notifyDashboardSessionSelected: (sessionId: string) =>
    invoke<void>("notify_dashboard_session_selected", { sessionId }),

  onTelemetryUpdated: (
    cb: (payload: TelemetryUpdatePayload) => void,
  ): Promise<UnlistenFn> =>
    listen<TelemetryUpdatePayload>("telemetry://updated", (e) => cb(e.payload)),

  onProxyCall: (cb: (rec: ProxyCallRecord) => void): Promise<UnlistenFn> =>
    listen<ProxyCallRecord>("proxy://call", (e) => cb(e.payload)),

  onSelectSession: (cb: (sessionId: string) => void): Promise<UnlistenFn> =>
    listen<string>("dashboard://select-session", (e) => cb(e.payload)),

  onHudGhostChanged: (cb: (enabled: boolean) => void): Promise<UnlistenFn> =>
    listen<boolean>("hud://ghost-changed", (e) => cb(e.payload)),

  onFocusChanged: (
    cb: (payload: FocusUpdatePayload) => void,
  ): Promise<UnlistenFn> =>
    listen<FocusUpdatePayload>("telemetry://focus-changed", (e) => cb(e.payload)),
};
