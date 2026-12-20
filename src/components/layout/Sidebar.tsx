import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  Activity,
  BarChart3,
  ChevronDown,
  ChevronRight,
  Cpu,
  Ghost,
  GitBranch,
  GitFork,
  Layers,
  Network,
  PictureInPicture2,
  RefreshCw,
  Search,
  Sliders,
} from "lucide-react";
import { fmtCost, fmtRelTime, fmtTokens, harnessMeta, shortCwd, shortModel } from "../../lib/format";
import type { HarnessKind, ProxyStatus, SessionSummary } from "../../types/telemetry";

export type NavTab = "inspector" | "analytics" | "proxy" | "settings";

interface SidebarProps {
  activeTab: NavTab;
  setActiveTab: (t: NavTab) => void;
  sessions: SessionSummary[];
  selectedSessionId: string | null;
  onSelectSession: (id: string) => void;
  harnessFilter: HarnessKind | "ALL";
  setHarnessFilter: (f: HarnessKind | "ALL") => void;
  searchQuery: string;
  setSearchQuery: (q: string) => void;
  proxyStatus: ProxyStatus;
  onRescan: () => void;
  onToggleHud: () => void;
  hudClickThrough: boolean;
  onToggleGhost: () => void;
}

export const Sidebar: React.FC<SidebarProps> = ({
  activeTab,
  setActiveTab,
  sessions,
  selectedSessionId,
  onSelectSession,
  harnessFilter,
  setHarnessFilter,
  searchQuery,
  setSearchQuery,
  proxyStatus,
  onRescan,
  onToggleHud,
  hudClickThrough,
  onToggleGhost,
}) => {
  const navItems: { id: NavTab; label: string; icon: React.ReactNode }[] = [
    { id: "inspector", label: "实时解剖", icon: <Layers className="h-4 w-4" /> },
    { id: "analytics", label: "统计账单", icon: <BarChart3 className="h-4 w-4" /> },
    { id: "proxy", label: "透传代理", icon: <Network className="h-4 w-4" /> },
    { id: "settings", label: "配置", icon: <Sliders className="h-4 w-4" /> },
  ];

  const filters: (HarnessKind | "ALL")[] = ["ALL", "AGY", "CDX", "DSH", "CLC", "GEM", "PRX"];
  const listRef = useRef<HTMLDivElement | null>(null);
  const [treeMode, setTreeMode] = useState(true);
  const [expandedParents, setExpandedParents] = useState<Record<string, boolean>>({});

  useEffect(() => {
    if (listRef.current) {
      listRef.current.scrollTop = 0;
    }
  }, [harnessFilter]);

  const { topLevel, childrenMap } = useMemo(() => {
    const visibleMap = new Map<string, SessionSummary>();
    for (const s of sessions) {
      visibleMap.set(s.session_id, s);
    }
    const cMap = new Map<string, SessionSummary[]>();
    const roots: SessionSummary[] = [];

    for (const s of sessions) {
      if (treeMode && s.parent_session_id && visibleMap.has(s.parent_session_id)) {
        const arr = cMap.get(s.parent_session_id) ?? [];
        arr.push(s);
        cMap.set(s.parent_session_id, arr);
      } else {
        roots.push(s);
      }
    }
    return { topLevel: roots, childrenMap: cMap };
  }, [sessions, treeMode]);

  const toggleExpand = (pid: string, e: React.MouseEvent) => {
    e.stopPropagation();
    setExpandedParents((prev) => ({ ...prev, [pid]: !prev[pid] }));
  };

  const renderSessionCard = (s: SessionSummary, isChild = false) => {
    const selected =
      selectedSessionId === s.session_id && activeTab === "inspector";
    const hm = harnessMeta(s.harness);
    const pct = Math.min(100, s.fill_pct);
    const kids = childrenMap.get(s.session_id) ?? [];
    const isExpanded = !!expandedParents[s.session_id];

    return (
      <div key={s.session_id} className={isChild ? "ml-3.5 pl-2 border-l border-white/10" : ""}>
        <button
          onClick={() => {
            onSelectSession(s.session_id);
            setActiveTab("inspector");
          }}
          className={`w-full rounded-lg border p-2.5 text-left transition ${
            selected
              ? "border-indigo-500/40 bg-indigo-500/10"
              : "border-transparent bg-white/[0.02] hover:border-white/[0.07] hover:bg-white/[0.04]"
          }`}
        >
          <div className="flex items-center justify-between gap-1.5 mb-1">
            <div className="flex items-center gap-1">
              <span
                className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-semibold ${hm.badgeClass}`}
              >
                {s.harness}
              </span>
              {s.is_subagent && (
                <span className="rounded bg-purple-500/15 px-1 py-0.5 text-[9.5px] text-purple-300">
                  SUB
                </span>
              )}
              {s.cache_cliff_count > 0 && (
                <span
                  title={`发生 ${s.cache_cliff_count} 次缓存断崖`}
                  className="rounded bg-cyan-500/15 px-1 py-0.5 text-[9.5px] text-cyan-300"
                >
                  ❄{s.cache_cliff_count}
                </span>
              )}
              {(s.is_route_mismatch || s.mismatch_step_count > 0) && (
                <span
                  title={`所选 ${s.selected_model}，实际路由到 ${s.current_model}`}
                  className="rounded bg-rose-500/15 border border-rose-500/30 px-1 py-0.5 text-[9.5px] text-rose-300"
                >
                  ⚠偏离
                </span>
              )}
              {!s.is_route_mismatch &&
                s.mismatch_step_count === 0 &&
                (s.is_orchestrated_relay || s.orchestrated_step_count > 0) && (
                  <span
                    title={`编排模式轻量调度：规划 ${s.selected_model} ⇢ 执行 ${s.current_model}`}
                    className="rounded bg-cyan-500/15 px-1 py-0.5 text-[9.5px] text-cyan-300"
                  >
                    ⚡编排
                  </span>
                )}
            </div>
            <span className="font-mono text-[10px] text-zinc-500">
              {fmtRelTime(s.updated_at_ms)}
            </span>
          </div>
          <div
            className="truncate text-xs font-medium text-zinc-200 mb-1"
            title={
              s.title_is_client_summary
                ? `${s.title} (客户端原生摘要标题)`
                : s.title
            }
          >
            {s.title}
          </div>
          <div className="flex items-center justify-between gap-1 text-[10.5px] text-zinc-400 mb-1.5">
            <span className="flex items-center gap-1 truncate font-mono text-indigo-300/90">
              <Cpu className="h-3 w-3 shrink-0 text-zinc-500" />
              {shortModel(s.current_model)}
            </span>
            <span className="font-mono tabular-nums shrink-0 text-zinc-400">
              {fmtCost(s.estimated_cost_usd)}
            </span>
          </div>
          <div className="flex items-center gap-2">
            <div className="h-1 flex-1 overflow-hidden rounded-full bg-white/[0.07]">
              <div
                className={`h-full rounded-full ${
                  pct >= 90
                    ? "bg-red-500"
                    : pct >= 75
                      ? "bg-amber-400"
                      : "bg-emerald-400"
                }`}
                style={{ width: `${pct}%` }}
              />
            </div>
            <span className="font-mono text-[10px] tabular-nums text-zinc-400">
              {fmtTokens(s.surface_tokens)}
            </span>
          </div>
          <div className="mt-1 flex items-center justify-between gap-1 text-[10px] text-zinc-500">
            <span className="flex items-center gap-1.5 truncate">
              <span className="truncate">{shortCwd(s.cwd)}</span>
              {s.model_switch_count > 0 && (
                <span
                  title="模型切换次数"
                  className="inline-flex shrink-0 items-center gap-0.5 font-mono text-amber-400/90"
                >
                  <GitBranch className="h-2.5 w-2.5" />
                  {s.model_switch_count}
                </span>
              )}
            </span>
            {kids.length > 0 && (
              <span
                onClick={(e) => toggleExpand(s.session_id, e)}
                className="inline-flex items-center gap-0.5 rounded bg-purple-500/15 px-1.5 py-0.5 text-[10px] text-purple-200 hover:bg-purple-500/25 shrink-0"
              >
                {isExpanded ? (
                  <ChevronDown className="h-2.5 w-2.5" />
                ) : (
                  <ChevronRight className="h-2.5 w-2.5" />
                )}
                {kids.length}子 · {fmtCost(s.tree_total_cost_usd)}
              </span>
            )}
          </div>
        </button>

        {kids.length > 0 && isExpanded && (
          <div className="mt-1 space-y-1">
            {kids.map((k) => renderSessionCard(k, true))}
          </div>
        )}
      </div>
    );
  };

  return (
    <aside className="flex h-full w-[296px] shrink-0 flex-col border-r border-white/[0.07] bg-[#0B0C12]">
      {/* Brand header */}
      <div className="flex items-center justify-between border-b border-white/[0.07] px-4 py-3">
        <div className="flex items-center gap-2.5">
          <div className="flex h-7 w-7 items-center justify-center rounded-lg bg-indigo-500/20 border border-indigo-500/40 text-indigo-300">
            <Activity className="h-4 w-4" />
          </div>
          <div className="flex items-center gap-2">
            <span className="text-sm font-semibold tracking-tight text-zinc-100">
              Detector
            </span>
            <span className="rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] text-zinc-400">
              v0.2
            </span>
          </div>
        </div>
        <div className="flex items-center gap-0.5">
          <button
            onClick={onToggleGhost}
            title={hudClickThrough ? "关闭 HUD 幽灵鼠标穿透" : "开启 HUD 幽灵鼠标穿透"}
            className={`rounded-md p-1.5 transition ${
              hudClickThrough
                ? "bg-indigo-500/25 text-indigo-300"
                : "text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100"
            }`}
          >
            <Ghost className="h-3.5 w-3.5" />
          </button>
          <button
            onClick={onToggleHud}
            title="显示/隐藏置顶迷你 HUD"
            className="rounded-md p-1.5 text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100 transition"
          >
            <PictureInPicture2 className="h-4 w-4" />
          </button>
          <button
            onClick={onRescan}
            title="立即刷新扫描所有 Harness 日志"
            className="rounded-md p-1.5 text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100 transition"
          >
            <RefreshCw className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* Primary Nav */}
      <nav className="space-y-0.5 border-b border-white/[0.07] p-2">
        {navItems.map((item) => {
          const active = activeTab === item.id;
          return (
            <button
              key={item.id}
              onClick={() => setActiveTab(item.id)}
              className={`flex w-full items-center justify-between rounded-lg px-3 py-2 text-xs font-medium transition ${
                active
                  ? "bg-indigo-500/15 text-indigo-200 ring-1 ring-indigo-500/30"
                  : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
              }`}
            >
              <span className="flex items-center gap-2.5">
                {item.icon}
                {item.label}
              </span>
              {item.id === "proxy" && (
                <span
                  className={`h-2 w-2 rounded-full ${
                    proxyStatus.running
                      ? "bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.7)]"
                      : "bg-zinc-600"
                  }`}
                />
              )}
            </button>
          );
        })}
      </nav>

      {/* Live Session Rail */}
      <div className="flex min-h-0 flex-1 flex-col">
        <div className="px-3 pt-3 pb-2 space-y-2">
          <div className="flex items-center justify-between text-[11px] font-medium text-zinc-400">
            <span className="flex items-center gap-1.5">
              <span>会话</span>
              <span className="rounded bg-white/[0.06] px-1.5 py-px font-mono text-[10px] tabular-nums text-zinc-300">
                {sessions.length}
              </span>
            </span>
            <div className="flex items-center gap-1.5">
              <button
                onClick={() => setTreeMode((v) => !v)}
                title="切换树状/平铺"
                className={`rounded p-1 transition ${
                  treeMode
                    ? "bg-purple-500/15 text-purple-300"
                    : "bg-white/[0.05] text-zinc-400 hover:text-zinc-200"
                }`}
              >
                <GitFork className="h-3 w-3" />
              </button>
              <span className="flex items-center gap-1 font-mono text-[10px] text-emerald-400">
                <span className="h-1.5 w-1.5 rounded-full bg-emerald-400 animate-pulse" />
                LIVE
              </span>
            </div>
          </div>
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-zinc-500" />
            <input
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="搜索..."
              className="w-full rounded-lg border border-white/[0.08] bg-white/[0.03] pl-8 pr-2.5 py-1.5 text-xs text-zinc-200 placeholder-zinc-500 focus:border-indigo-500/50 focus:outline-none"
            />
          </div>
          <div className="grid grid-cols-7 gap-0.5">
            {filters.map((f) => (
              <button
                key={f}
                onClick={() => setHarnessFilter(f)}
                className={`rounded-md py-1 text-[10px] font-medium transition ${
                  harnessFilter === f
                    ? "bg-white/12 text-zinc-100"
                    : "text-zinc-500 hover:bg-white/[0.04] hover:text-zinc-300"
                }`}
              >
                {f}
              </button>
            ))}
          </div>
        </div>

        <div ref={listRef} className="flex-1 overflow-y-auto px-2 pb-3 space-y-1">
          {topLevel.map((s) => renderSessionCard(s, false))}
          {topLevel.length === 0 && (
            <div className="py-8 text-center text-xs text-zinc-500">
              暂无匹配会话
            </div>
          )}
        </div>
      </div>
    </aside>
  );
};
