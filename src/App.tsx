import React, { useEffect, useMemo, useRef, useState } from "react";
import { GitBranch, Layers, LineChart } from "lucide-react";
import { api } from "./lib/tauri";
import { Sidebar, type NavTab } from "./components/layout/Sidebar";
import { TopTelemetryBar } from "./components/layout/TopTelemetryBar";
import { ContextAnatomyTab } from "./components/inspector/ContextAnatomyTab";
import { RoutingTimelineTab } from "./components/inspector/RoutingTimelineTab";
import { WaterlineChartTab } from "./components/inspector/WaterlineChartTab";
import { AnalyticsView } from "./components/analytics/AnalyticsView";
import { ProxySnifferView } from "./components/proxy/ProxySnifferView";
import { ModelCatalogView } from "./components/settings/ModelCatalogView";
import { HudWindow } from "./components/hud/HudWindow";
import type {
  AppSettings,
  HarnessKind,
  ProxyStatus,
  SessionDetail,
  SessionSummary,
  WatchPathHealth,
} from "./types/telemetry";

type InspectorSubTab = "anatomy" | "routing" | "waterline";

const DashboardApp: React.FC = () => {
  const [activeTab, setActiveTab] = useState<NavTab>("inspector");
  const [subTab, setSubTab] = useState<InspectorSubTab>("anatomy");
  const [focusedStepSeq, setFocusedStepSeq] = useState<number | null>(null);

  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [selectedSessionId, setSelectedSessionId] = useState<string | null>(null);
  const [sessionDetail, setSessionDetail] = useState<SessionDetail | null>(null);

  const [harnessFilter, setHarnessFilter] = useState<HarnessKind | "ALL">("ALL");
  const [searchQuery, setSearchQuery] = useState("");
  const [proxyStatus, setProxyStatus] = useState<ProxyStatus>({
    running: false,
    port: 17890,
    total_requests: 0,
    last_error: null,
  });
  const [settings, setSettings] = useState<AppSettings>({
    warn_threshold_pct: 75,
    critical_threshold_pct: 90,
    proxy_port: 17890,
    proxy_enabled: true,
    agy_root: "",
    codex_root: "",
    dsh_root: "",
    claude_root: "",
    gemini_root: "",
    hud_x: null,
    hud_y: null,
    hud_click_through: false,
    autostart_enabled: false,
    daily_budget_usd: 15,
  });
  const [watchHealth, setWatchHealth] = useState<WatchPathHealth[]>([]);
  const lastByHarnessRef = useRef<Record<string, string>>({});

  const filterSessions = (
    list: SessionSummary[],
    filter: HarnessKind | "ALL",
    query: string,
  ) => {
    const q = query.trim().toLowerCase();
    return list.filter((s) => {
      if (filter !== "ALL" && s.harness !== filter) return false;
      if (!q) return true;
      return (
        s.title.toLowerCase().includes(q) ||
        s.current_model.toLowerCase().includes(q) ||
        s.cwd.toLowerCase().includes(q)
      );
    });
  };

  const filteredSessions = useMemo(
    () => filterSessions(sessions, harnessFilter, searchQuery),
    [sessions, harnessFilter, searchQuery],
  );

  useEffect(() => {
    let mounted = true;
    api.getBootstrapState().then((bs) => {
      if (!mounted) return;
      setSessions(bs.sessions);
      setProxyStatus(bs.proxy_status);
      setSettings(bs.settings);
      setWatchHealth(bs.watch_health);
      if (bs.sessions.length > 0) {
        setSelectedSessionId(bs.sessions[0].session_id);
      }
    });

    const unlistenUpdate = api.onTelemetryUpdated((payload) => {
      setSessions(payload.sessions);
      setProxyStatus(payload.proxy_status);
      setSelectedSessionId((curr) =>
        curr || (payload.sessions[0]?.session_id ?? null),
      );
    });

    const unlistenSelect = api.onSelectSession((sid) => {
      setSelectedSessionId(sid);
      setActiveTab("inspector");
    });

    const unlistenGhost = api.onHudGhostChanged((enabled) => {
      setSettings((prev) => ({ ...prev, hud_click_through: enabled }));
    });

    return () => {
      mounted = false;
      unlistenUpdate.then((fn) => fn());
      unlistenSelect.then((fn) => fn());
      unlistenGhost.then((fn) => fn());
    };
  }, []);

  const selectedSummary = sessions.find((s) => s.session_id === selectedSessionId);
  const selectedUpdatedAt = selectedSummary?.updated_at_ms ?? 0;

  useEffect(() => {
    if (selectedSummary) {
      lastByHarnessRef.current[selectedSummary.harness] = selectedSummary.session_id;
      lastByHarnessRef.current["ALL"] = selectedSummary.session_id;
    }
  }, [selectedSummary]);

  useEffect(() => {
    if (filteredSessions.length === 0) {
      if (selectedSessionId !== null) {
        setSelectedSessionId(null);
      }
      setSessionDetail(null);
      return;
    }
    const stillVisible = filteredSessions.some(
      (s) => s.session_id === selectedSessionId,
    );
    if (!stillVisible) {
      const remembered = lastByHarnessRef.current[harnessFilter];
      const target =
        (remembered &&
          filteredSessions.find((s) => s.session_id === remembered)?.session_id) ||
        filteredSessions[0].session_id;
      setSelectedSessionId(target);
    }
  }, [filteredSessions, selectedSessionId, harnessFilter]);

  useEffect(() => {
    setFocusedStepSeq(null);
  }, [selectedSessionId]);

  useEffect(() => {
    if (!selectedSessionId) {
      setSessionDetail(null);
      return;
    }
    setSessionDetail((prev) =>
      prev && prev.summary.session_id === selectedSessionId ? prev : null,
    );
    let active = true;
    api
      .getSessionDetail(selectedSessionId)
      .then((d) => {
        if (active) setSessionDetail(d);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [selectedSessionId, selectedUpdatedAt]);

  const handleHarnessFilterChange = (nextFilter: HarnessKind | "ALL") => {
    setHarnessFilter(nextFilter);
    setActiveTab("inspector");
    const matching = filterSessions(sessions, nextFilter, searchQuery);
    if (matching.length === 0) {
      setSelectedSessionId(null);
      setSessionDetail(null);
      return;
    }
    const stillVisible = matching.some((s) => s.session_id === selectedSessionId);
    if (!stillVisible) {
      const remembered = lastByHarnessRef.current[nextFilter];
      const target =
        (remembered &&
          matching.find((s) => s.session_id === remembered)?.session_id) ||
        matching[0].session_id;
      setSelectedSessionId(target);
    }
  };

  const handleSelectSessionDirect = (id: string) => {
    const target = sessions.find((s) => s.session_id === id);
    if (
      target &&
      harnessFilter !== "ALL" &&
      target.harness !== harnessFilter
    ) {
      setHarnessFilter("ALL");
    }
    setSelectedSessionId(id);
    setActiveTab("inspector");
    api.notifyDashboardSessionSelected(id).catch(() => {});
  };

  const handleRescan = async () => {
    const res = await api.forceRescanNow();
    setSessions(res);
  };

  const handleToggleGhost = async () => {
    const next = !settings.hud_click_through;
    const applied = await api.setHudClickThrough(next);
    setSettings((prev) => ({ ...prev, hud_click_through: applied }));
  };

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[#090A0F] text-zinc-100">
      <Sidebar
        activeTab={activeTab}
        setActiveTab={setActiveTab}
        sessions={filteredSessions}
        selectedSessionId={selectedSessionId}
        onSelectSession={handleSelectSessionDirect}
        harnessFilter={harnessFilter}
        setHarnessFilter={handleHarnessFilterChange}
        searchQuery={searchQuery}
        setSearchQuery={setSearchQuery}
        proxyStatus={proxyStatus}
        onRescan={handleRescan}
        onToggleHud={() => api.toggleHudVisibility()}
        hudClickThrough={settings.hud_click_through}
        onToggleGhost={handleToggleGhost}
      />

      <main className="flex min-w-0 flex-1 flex-col overflow-hidden">
        {activeTab === "inspector" && (
          <>
            {sessionDetail ? (
              <>
                <TopTelemetryBar
                  summary={sessionDetail.summary}
                  warnPct={settings.warn_threshold_pct}
                  critPct={settings.critical_threshold_pct}
                  onSelectSession={handleSelectSessionDirect}
                  allSessions={sessions}
                />
                <div className="flex items-center gap-1 border-b border-white/[0.07] bg-[#0B0D14] px-6 py-2">
                  <button
                    onClick={() => setSubTab("anatomy")}
                    className={`flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                      subTab === "anatomy"
                        ? "bg-indigo-500/15 text-indigo-200 ring-1 ring-indigo-500/30"
                        : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
                    }`}
                  >
                    <Layers className="h-3.5 w-3.5" />
                    构成
                    <span className="rounded bg-white/[0.06] px-1.5 font-mono text-[10px] tabular-nums">
                      {sessionDetail.blocks.length}
                    </span>
                  </button>
                  <button
                    onClick={() => setSubTab("routing")}
                    className={`flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                      subTab === "routing"
                        ? "bg-indigo-500/15 text-indigo-200 ring-1 ring-indigo-500/30"
                        : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
                    }`}
                  >
                    <GitBranch className="h-3.5 w-3.5" />
                    路由
                    <span className="rounded bg-white/[0.06] px-1.5 font-mono text-[10px] tabular-nums">
                      {sessionDetail.steps.length}
                    </span>
                  </button>
                  <button
                    onClick={() => setSubTab("waterline")}
                    className={`flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                      subTab === "waterline"
                        ? "bg-indigo-500/15 text-indigo-200 ring-1 ring-indigo-500/30"
                        : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
                    }`}
                  >
                    <LineChart className="h-3.5 w-3.5" />
                    水位
                  </button>
                </div>

                <div className="flex-1 overflow-y-auto p-6">
                  {subTab === "anatomy" && (
                    <ContextAnatomyTab
                      key={sessionDetail.summary.session_id}
                      sessionId={sessionDetail.summary.session_id}
                      anatomy={sessionDetail.anatomy}
                      blocks={sessionDetail.blocks}
                      focusedStepSeq={focusedStepSeq}
                      onClearFocusedStep={() => setFocusedStepSeq(null)}
                    />
                  )}
                  {subTab === "routing" && (
                    <RoutingTimelineTab
                      key={sessionDetail.summary.session_id}
                      steps={sessionDetail.steps}
                      onInspectStepBlocks={(seq) => {
                        setFocusedStepSeq(seq);
                        setSubTab("anatomy");
                      }}
                    />
                  )}
                  {subTab === "waterline" && (
                    <WaterlineChartTab
                      key={sessionDetail.summary.session_id}
                      steps={sessionDetail.steps}
                      contextWindow={sessionDetail.summary.context_window}
                      warnPct={settings.warn_threshold_pct}
                      critPct={settings.critical_threshold_pct}
                    />
                  )}
                </div>
              </>
            ) : (
              <div className="flex flex-1 flex-col items-center justify-center gap-3 p-8 text-zinc-500">
                <Layers className="h-10 w-10 text-zinc-700" />
                <p className="text-sm">← 选择一个会话</p>
              </div>
            )}
          </>
        )}

        {activeTab === "analytics" && <AnalyticsView />}
        {activeTab === "proxy" && (
          <ProxySnifferView
            proxyStatus={proxyStatus}
            onStatusChange={setProxyStatus}
          />
        )}
        {activeTab === "settings" && (
          <ModelCatalogView
            settings={settings}
            onSettingsUpdated={setSettings}
            watchHealth={watchHealth}
          />
        )}
      </main>
    </div>
  );
};

export function App() {
  const isHud =
    typeof window !== "undefined" &&
    (window.location.hash.startsWith("#/hud") ||
      (window as unknown as { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } })
        .__TAURI_INTERNALS__?.metadata?.currentWindow?.label === "hud");

  return isHud ? <HudWindow /> : <DashboardApp />;
}

export default App;
