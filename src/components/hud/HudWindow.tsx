import React, { useEffect, useMemo, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ArrowUpRight, Ghost, TriangleAlert, X, Zap } from "lucide-react";
import { api } from "../../lib/tauri";
import { fmtCost, fmtTokens, harnessMeta, shortModel } from "../../lib/format";
import type {
  AppSettings,
  HarnessKind,
  RoutingAlert,
  SessionSummary,
} from "../../types/telemetry";

export const HudWindow: React.FC = () => {
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [activeSessionId, setActiveSessionId] = useState<string | null>(null);
  const [activeHarness, setActiveHarness] = useState<HarnessKind | null>(null);
  const [activeToast, setActiveToast] = useState<RoutingAlert | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [todayCost, setTodayCost] = useState<number>(0);
  const [ghostMode, setGhostMode] = useState<boolean>(false);

  useEffect(() => {
    let mounted = true;
    api.getBootstrapState().then((bs) => {
      if (!mounted) return;
      setSessions(bs.sessions);
      setActiveSessionId(bs.active_session_id);
      setActiveHarness(bs.active_harness);
      setSettings(bs.settings);
      setTodayCost(bs.today_cost_usd);
      setGhostMode(bs.settings.hud_click_through);
    });

    const unlistenTelemetry = api.onTelemetryUpdated((payload) => {
      setSessions(payload.sessions);
      setTodayCost(payload.today_cost_usd);
      if (payload.active_session_id !== undefined) {
        setActiveSessionId(payload.active_session_id);
      }
      if (payload.active_harness !== undefined) {
        setActiveHarness(payload.active_harness);
      }
      if (payload.new_alerts.length > 0) {
        const important = payload.new_alerts.find(
          (a) => a.severity === "warn" || a.severity === "critical",
        );
        if (important) {
          setActiveToast(important);
        }
      }
    });

    const unlistenFocus = api.onFocusChanged((payload) => {
      setActiveSessionId(payload.active_session_id);
      setActiveHarness(payload.active_harness);
    });

    const unlistenGhost = api.onHudGhostChanged((enabled) => {
      setGhostMode(enabled);
    });

    return () => {
      mounted = false;
      unlistenTelemetry.then((fn) => fn());
      unlistenFocus.then((fn) => fn());
      unlistenGhost.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    if (!activeToast) return;
    const timer = setTimeout(() => setActiveToast(null), 5000);
    return () => clearTimeout(timer);
  }, [activeToast]);

  const focused = useMemo(() => {
    if (activeSessionId) {
      const exact = sessions.find((s) => s.session_id === activeSessionId);
      if (exact) return exact;
    }
    if (activeHarness) {
      const byHarness = sessions.find(
        (s) => s.harness === activeHarness && !s.is_subagent && !s.is_archived,
      );
      if (byHarness) return byHarness;
    }
    return (
      sessions.find((s) => !s.is_subagent && !s.is_archived) ??
      sessions[0] ??
      null
    );
  }, [sessions, activeSessionId, activeHarness]);

  const visibleToast = useMemo(() => {
    if (!activeToast || !focused) return null;
    return activeToast.session_id === focused.session_id ? activeToast : null;
  }, [activeToast, focused]);

  const warnPct = settings?.warn_threshold_pct ?? 75;
  const critPct = settings?.critical_threshold_pct ?? 90;
  const budgetUsd = settings?.daily_budget_usd ?? 15;
  const budgetHot = budgetUsd > 0 && todayCost >= budgetUsd * 0.8;

  const alertBorderClass = useMemo(() => {
    if (!focused) return "border-white/10";
    if (focused.fill_pct >= critPct)
      return "border-red-500/70 hud-critical-breathe";
    if (focused.fill_pct >= warnPct) return "border-amber-500/60 hud-warn-pulse";
    if (focused.is_route_mismatch) return "border-rose-500/60";
    return "border-white/10";
  }, [focused, warnPct, critPct]);

  const barColors = useMemo(() => {
    if (!focused || focused.context_window <= 0) {
      return { base: 0, tools: 0, rest: 0 };
    }
    const cw = focused.context_window;
    const bp = focused.breakdown_preview;
    const totalPct = Math.min(100, (focused.surface_tokens / cw) * 100);
    const basePct = Math.min(totalPct, (bp.system_base_tokens / cw) * 100);
    const toolsPct = Math.min(
      Math.max(0, totalPct - basePct),
      (bp.tools_tokens / cw) * 100,
    );
    const restPct = Math.max(0, totalPct - basePct - toolsPct);
    return { base: basePct, tools: toolsPct, rest: restPct };
  }, [focused]);

  const handleCloseHud = async () => {
    try {
      await getCurrentWindow().hide();
    } catch {
      await api.toggleHudVisibility(false);
    }
  };

  const hm = focused ? harnessMeta(focused.harness) : null;

  return (
    <div
      className={`h-screen w-screen select-none p-1 bg-transparent transition-opacity ${
        ghostMode ? "opacity-65" : "opacity-100"
      }`}
    >
      <div
        className={`flex h-full w-full flex-col justify-between rounded-xl border bg-[#0B0D14]/95 px-2.5 py-1.5 backdrop-blur-md transition-all ${alertBorderClass}`}
      >
        {focused && hm ? (
          <>
            {/* Row 1: Harness pill + Active Conversation Short Title + Controls */}
            <div className="flex items-center justify-between gap-1.5">
              <div
                data-tauri-drag-region
                title={`${focused.harness} · ${focused.title}${focused.cwd ? ` (${focused.cwd})` : ""}`}
                className="flex min-w-0 flex-1 items-center gap-1.5 cursor-grab active:cursor-grabbing"
              >
                <span
                  data-tauri-drag-region
                  className={`inline-flex shrink-0 items-center gap-1 rounded px-1.5 py-px text-[9.5px] font-semibold tracking-wide ${hm.badgeClass}`}
                >
                  <span className={`h-1.5 w-1.5 rounded-full ${hm.dotClass}`} />
                  {focused.harness}
                </span>
                <span
                  data-tauri-drag-region
                  className="truncate text-[11.5px] font-medium text-zinc-100 leading-tight"
                >
                  {focused.title}
                </span>
              </div>

              <div className="flex shrink-0 items-center gap-0.5">
                {ghostMode && (
                  <span
                    title="幽灵穿透模式开启中"
                    className="inline-flex items-center gap-0.5 rounded bg-indigo-500/20 px-1 py-px text-[9px] font-semibold text-indigo-200"
                  >
                    <Ghost className="h-2.5 w-2.5" />
                  </span>
                )}
                <button
                  onClick={() => api.focusSessionInDashboard(focused.session_id)}
                  title="在主面板中查看详细上下文解剖"
                  className="rounded p-0.5 text-zinc-400 hover:bg-white/10 hover:text-zinc-100 transition"
                >
                  <ArrowUpRight className="h-3 w-3" />
                </button>
                <button
                  onClick={handleCloseHud}
                  title="隐藏悬浮条 (可在托盘重新打开)"
                  className="rounded p-0.5 text-zinc-500 hover:bg-red-500/20 hover:text-red-300 transition"
                >
                  <X className="h-3 w-3" />
                </button>
              </div>
            </div>

            {/* Row 2: Model / Mismatch Badge + Context Waterline + Cache Hit + Cost */}
            <div
              data-tauri-drag-region
              className="flex items-center justify-between gap-1.5 text-xs cursor-grab active:cursor-grabbing"
            >
              <div
                data-tauri-drag-region
                className="flex min-w-0 items-center gap-1"
              >
                {focused.is_route_mismatch ? (
                  <span
                    data-tauri-drag-region
                    title={`所选 ${focused.selected_model}，实际路由到 ${focused.current_model}`}
                    className="inline-flex items-center gap-1 rounded bg-rose-500/20 px-1.5 py-px font-mono text-[10px] font-medium text-rose-200 border border-rose-500/40 truncate"
                  >
                    <TriangleAlert className="h-2.5 w-2.5 text-rose-400 shrink-0" />
                    {shortModel(focused.selected_model)}→
                    {shortModel(focused.current_model)}
                  </span>
                ) : focused.is_orchestrated_relay ? (
                  <span
                    data-tauri-drag-region
                    title={`编排模式轻量执行：规划 ${focused.selected_model} ⇢ 执行 ${focused.current_model}`}
                    className="inline-flex items-center gap-1 rounded bg-cyan-500/15 px-1.5 py-px font-mono text-[10px] font-medium text-cyan-200 border border-cyan-500/30 truncate"
                  >
                    <Zap className="h-2.5 w-2.5 text-cyan-400 shrink-0" />
                    编排·{shortModel(focused.current_model)}
                  </span>
                ) : (
                  <span
                    data-tauri-drag-region
                    className="inline-flex items-center rounded bg-indigo-500/15 px-1.5 py-px font-mono text-[10px] font-medium text-indigo-300 border border-indigo-500/25 truncate"
                  >
                    {shortModel(focused.current_model)}
                  </span>
                )}
              </div>

              <div
                data-tauri-drag-region
                className="flex shrink-0 items-center gap-1.5 font-mono text-[10.5px] tabular-nums leading-tight"
              >
                <span
                  className={
                    focused.fill_pct >= critPct
                      ? "text-red-400 font-semibold"
                      : focused.fill_pct >= warnPct
                        ? "text-amber-300 font-semibold"
                        : "text-zinc-200"
                  }
                >
                  {fmtTokens(focused.surface_tokens)}/
                  {fmtTokens(focused.context_window)}
                </span>
                <span className="text-zinc-400">
                  ({focused.fill_pct.toFixed(0)}%)
                </span>
                <span className="text-emerald-400" title="本轮缓存命中率">
                  {Math.round(focused.last_cache_hit_pct)}%⚡
                </span>
                <span
                  className={
                    budgetHot ? "text-amber-300 font-semibold" : "text-zinc-300"
                  }
                  title={`本会话 ${fmtCost(focused.estimated_cost_usd)} · 今日总计 ${fmtCost(todayCost)} / 预算 ${fmtCost(budgetUsd)}`}
                >
                  {fmtCost(focused.estimated_cost_usd)}
                </span>
              </div>
            </div>

            {/* Bottom: Thin Segmented Waterline Bar or Current-Session Alert Strip */}
            {visibleToast ? (
              <div
                onClick={() => setActiveToast(null)}
                className={`flex items-center gap-1 rounded px-1.5 py-px text-[9.5px] leading-none cursor-pointer ${
                  visibleToast.severity === "critical"
                    ? "bg-red-500/20 text-red-200"
                    : visibleToast.severity === "warn"
                      ? "bg-amber-500/20 text-amber-200"
                      : "bg-indigo-500/20 text-indigo-200"
                }`}
              >
                <Zap className="h-2.5 w-2.5 shrink-0" />
                <span className="truncate font-medium">{visibleToast.title}</span>
              </div>
            ) : (
              <div className="relative h-1.5 w-full overflow-hidden rounded-full bg-white/[0.07]">
                <div className="flex h-full w-full">
                  <div
                    className="h-full bg-indigo-500 transition-all duration-300"
                    style={{ width: `${barColors.base}%` }}
                  />
                  <div
                    className="h-full bg-cyan-400 transition-all duration-300"
                    style={{ width: `${barColors.tools}%` }}
                  />
                  <div
                    className={`h-full transition-all duration-300 ${
                      focused.fill_pct >= critPct
                        ? "bg-red-500"
                        : focused.fill_pct >= warnPct
                          ? "bg-amber-400"
                          : "bg-emerald-400"
                    }`}
                    style={{ width: `${barColors.rest}%` }}
                  />
                </div>
                <div
                  className="absolute top-0 bottom-0 w-px bg-amber-300/60"
                  style={{ left: `${warnPct}%` }}
                />
                <div
                  className="absolute top-0 bottom-0 w-px bg-red-400/70"
                  style={{ left: `${critPct}%` }}
                />
              </div>
            )}
          </>
        ) : (
          <div className="flex h-full items-center justify-between gap-2">
            <span
              data-tauri-drag-region
              className="flex-1 truncate text-[11px] text-zinc-500 cursor-grab active:cursor-grabbing"
            >
              等待当前 Harness 对话…
            </span>
            <button
              onClick={handleCloseHud}
              title="隐藏悬浮条"
              className="rounded p-0.5 text-zinc-500 hover:bg-red-500/20 hover:text-red-300 transition"
            >
              <X className="h-3 w-3" />
            </button>
          </div>
        )}
      </div>
    </div>
  );
};
