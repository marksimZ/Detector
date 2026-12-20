import React from "react";
import {
  ArrowRight,
  ArrowUpLeft,
  Brain,
  Check,
  Cpu,
  Database,
  DollarSign,
  Flame,
  FolderGit2,
  Gauge,
  GitBranch,
  GitFork,
  Layers,
  Snowflake,
  TriangleAlert,
  Upload,
  Zap,
} from "lucide-react";
import {
  fmtCost,
  fmtCountdown,
  fmtTokens,
  fmtWindowLabel,
  harnessMeta,
} from "../../lib/format";
import type { SessionSummary } from "../../types/telemetry";

interface TopTelemetryBarProps {
  summary: SessionSummary;
  warnPct: number;
  critPct: number;
  onSelectSession: (id: string) => void;
  allSessions: SessionSummary[];
}

/** Compact icon + value chip; meaning lives in the icon and the hover tooltip. */
const Stat: React.FC<{
  icon: React.ReactNode;
  value: React.ReactNode;
  title: string;
  className?: string;
}> = ({ icon, value, title, className = "text-zinc-300" }) => (
  <span
    title={title}
    className={`inline-flex items-center gap-1 rounded-md bg-white/[0.04] px-1.5 py-0.5 font-mono text-[10.5px] tabular-nums ${className}`}
  >
    {icon}
    {value}
  </span>
);

const TileLabel: React.FC<{ icon: React.ReactNode; children: React.ReactNode }> = ({
  icon,
  children,
}) => (
  <span className="flex items-center gap-1.5 text-[10.5px] font-medium uppercase tracking-wider text-zinc-500">
    {icon}
    {children}
  </span>
);

export const TopTelemetryBar: React.FC<TopTelemetryBarProps> = ({
  summary,
  warnPct,
  critPct,
  onSelectSession,
  allSessions,
}) => {
  const hm = harnessMeta(summary.harness);
  const remaining = Math.max(0, summary.context_window - summary.surface_tokens);
  const pct = Math.min(100, summary.fill_pct);
  const levelText =
    pct >= critPct ? "text-red-400" : pct >= warnPct ? "text-amber-300" : "text-emerald-400";
  const levelBg =
    pct >= critPct ? "bg-red-500" : pct >= warnPct ? "bg-amber-400" : "bg-emerald-400";

  const totalIn = summary.total_cached_input + summary.total_uncached_input;
  const cachedShare = totalIn > 0 ? (summary.total_cached_input / totalIn) * 100 : 0;

  const sessionMap = new Map(allSessions.map((s) => [s.session_id, s]));
  const existingChildren = summary.child_session_ids.filter((id) => sessionMap.has(id));
  const selected = summary.selected_model || summary.current_model;

  return (
    <div className="border-b border-white/[0.07] bg-[#0D0F16] px-6 py-4 space-y-3">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5 min-w-0">
          <span className={`rounded-md px-2 py-0.5 text-xs font-semibold ${hm.badgeClass}`}>
            {hm.label}
          </span>
          <h1 className="truncate text-base font-semibold text-zinc-100">{summary.title}</h1>
          {summary.is_subagent && (
            <span className="rounded bg-purple-500/15 border border-purple-500/30 px-1.5 py-0.5 text-[10.5px] text-purple-300">
              SUB
            </span>
          )}
          {summary.parent_session_id && sessionMap.has(summary.parent_session_id) && (
            <button
              onClick={() => onSelectSession(summary.parent_session_id!)}
              title="返回父会话"
              className="inline-flex items-center gap-1 rounded-md border border-purple-500/30 bg-purple-500/10 px-2 py-0.5 text-[11px] text-purple-200 hover:bg-purple-500/20"
            >
              <ArrowUpLeft className="h-3 w-3" /> 父会话
            </button>
          )}
        </div>
        <span
          title={summary.cwd}
          className="flex max-w-[45%] items-center gap-1.5 truncate rounded-md border border-white/[0.06] bg-white/[0.04] px-2.5 py-1 font-mono text-[11px] text-zinc-400"
        >
          <FolderGit2 className="h-3.5 w-3.5 shrink-0 text-zinc-500" />
          <span className="truncate">{summary.cwd}</span>
        </span>
      </div>

      {/* KPI tiles */}
      <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
        {/* Context */}
        <div className="rounded-xl border border-white/[0.07] bg-[#12141E] p-3">
          <div className="flex items-center justify-between mb-1.5">
            <TileLabel icon={<Database className="h-3.5 w-3.5 text-emerald-400" />}>
              上下文
            </TileLabel>
            <span className={`font-mono text-sm font-semibold tabular-nums ${levelText}`}>
              {summary.fill_pct.toFixed(1)}%
            </span>
          </div>
          <div className="font-mono text-xl font-semibold tabular-nums text-zinc-100">
            {fmtTokens(summary.surface_tokens)}
            <span className="ml-1 text-xs font-normal text-zinc-500">
              / {fmtTokens(summary.context_window)}
            </span>
          </div>
          <div className="relative mt-2 h-1.5 w-full overflow-hidden rounded-full bg-white/[0.07]">
            <div
              className={`h-full rounded-full transition-all ${levelBg}`}
              style={{ width: `${pct}%` }}
            />
            <div className="absolute inset-y-0 w-px bg-amber-300/60" style={{ left: `${warnPct}%` }} />
            <div className="absolute inset-y-0 w-px bg-red-400/70" style={{ left: `${critPct}%` }} />
          </div>
          <div className="mt-2 flex flex-wrap gap-1.5">
            <Stat
              title="剩余可用上下文"
              icon={<span className="text-zinc-500">⇣</span>}
              value={fmtTokens(remaining)}
            />
            {summary.compaction_count > 0 && (
              <Stat
                title="上下文压缩次数"
                icon={<Layers className="h-3 w-3 text-purple-400" />}
                value={summary.compaction_count}
                className="text-purple-300"
              />
            )}
          </div>
        </div>

        {/* Model routing */}
        <div
          className={`rounded-xl border p-3 ${
            summary.is_route_mismatch
              ? "border-rose-500/45 bg-rose-500/[0.06]"
              : "border-white/[0.07] bg-[#12141E]"
          }`}
        >
          <div className="flex items-center justify-between mb-1.5">
            <TileLabel icon={<Cpu className="h-3.5 w-3.5 text-indigo-400" />}>模型</TileLabel>
            <span className="rounded bg-white/[0.06] px-1.5 py-0.5 text-[10px] text-zinc-300">
              {summary.current_phase}
            </span>
          </div>
          <div
            className={`truncate font-mono text-sm font-semibold ${
              summary.is_route_mismatch
                ? "text-rose-300"
                : summary.is_orchestrated_relay
                  ? "text-cyan-300"
                  : "text-indigo-300"
            }`}
            title={`实际路由: ${summary.current_model}`}
          >
            {summary.current_model}
          </div>
          <div
            className="mt-1 flex items-center gap-1.5 font-mono text-[10.5px]"
            title={`客户端所选: ${selected}`}
          >
            {summary.is_route_mismatch ? (
              <>
                <TriangleAlert className="h-3 w-3 shrink-0 text-rose-400" />
                <span className="truncate text-zinc-500 line-through">{selected}</span>
              </>
            ) : summary.is_orchestrated_relay ? (
              <>
                <Zap className="h-3 w-3 shrink-0 text-cyan-400" />
                <span className="truncate text-zinc-400">{selected}</span>
                <ArrowRight className="h-3 w-3 shrink-0 text-cyan-500/70" />
                <span className="text-cyan-300">编排</span>
              </>
            ) : (
              <>
                <Check className="h-3 w-3 shrink-0 text-emerald-400" />
                <span className="truncate text-zinc-400">{selected}</span>
              </>
            )}
          </div>
          <div className="mt-2 flex flex-wrap gap-1.5">
            <Stat
              title="模型切换次数"
              icon={<GitBranch className="h-3 w-3 text-amber-400" />}
              value={summary.model_switch_count}
            />
            <Stat
              title={`使用过的模型: ${summary.distinct_models.join(", ")}`}
              icon={<Cpu className="h-3 w-3 text-indigo-400" />}
              value={summary.distinct_models.length}
            />
            {summary.orchestrated_step_count > 0 && (
              <Stat
                title="编排模式轻量执行步数"
                icon={<Zap className="h-3 w-3 text-cyan-400" />}
                value={summary.orchestrated_step_count}
                className="text-cyan-300"
              />
            )}
            {summary.max_spike_tokens > 0 && (
              <Stat
                title="最大单步上下文暴涨"
                icon={<Flame className="h-3 w-3 text-amber-400" />}
                value={`+${fmtTokens(summary.max_spike_tokens)}`}
                className="text-amber-300"
              />
            )}
          </div>
        </div>

        {/* Cache */}
        <div className="rounded-xl border border-white/[0.07] bg-[#12141E] p-3">
          <div className="flex items-center justify-between mb-1.5">
            <TileLabel icon={<Zap className="h-3.5 w-3.5 text-amber-400" />}>缓存命中</TileLabel>
            <span
              title="最近一轮命中率"
              className="font-mono text-[11px] tabular-nums text-emerald-400"
            >
              ↻ {summary.last_cache_hit_pct.toFixed(0)}%
            </span>
          </div>
          <div
            className="font-mono text-xl font-semibold tabular-nums text-zinc-100"
            title="会话累计平均命中率"
          >
            {summary.avg_cache_hit_pct.toFixed(1)}%
          </div>
          <div
            className="mt-2 flex h-1.5 w-full overflow-hidden rounded-full bg-white/[0.07]"
            title={`命中 ${fmtTokens(summary.total_cached_input)} · 未命中 ${fmtTokens(summary.total_uncached_input)}`}
          >
            <div className="h-full bg-emerald-400" style={{ width: `${cachedShare}%` }} />
            <div className="h-full bg-zinc-500/60" style={{ width: `${100 - cachedShare}%` }} />
          </div>
          <div className="mt-2 flex flex-wrap gap-1.5">
            <Stat
              title="缓存命中 tokens"
              icon={<span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />}
              value={fmtTokens(summary.total_cached_input)}
              className="text-emerald-300"
            />
            <Stat
              title="未命中 tokens"
              icon={<span className="h-1.5 w-1.5 rounded-full bg-zinc-500" />}
              value={fmtTokens(summary.total_uncached_input)}
            />
            {summary.cache_cliff_count > 0 && (
              <Stat
                title="缓存断崖失效次数"
                icon={<Snowflake className="h-3 w-3 text-cyan-400" />}
                value={summary.cache_cliff_count}
                className="text-cyan-300"
              />
            )}
          </div>
        </div>

        {/* Cost */}
        <div className="rounded-xl border border-white/[0.07] bg-[#12141E] p-3">
          <div className="flex items-center justify-between mb-1.5">
            <TileLabel icon={<DollarSign className="h-3.5 w-3.5 text-sky-400" />}>费用</TileLabel>
          </div>
          <div
            className="font-mono text-xl font-semibold tabular-nums text-zinc-100"
            title="按模型单价表折算"
          >
            {fmtCost(summary.estimated_cost_usd)}
          </div>
          <div className="mt-2 flex flex-wrap gap-1.5">
            <Stat
              title="输出 tokens"
              icon={<Upload className="h-3 w-3 text-sky-400" />}
              value={fmtTokens(summary.total_output)}
              className="text-sky-300"
            />
            {summary.total_reasoning > 0 && (
              <Stat
                title="推理 tokens"
                icon={<Brain className="h-3 w-3 text-purple-400" />}
                value={fmtTokens(summary.total_reasoning)}
                className="text-purple-300"
              />
            )}
            {existingChildren.length > 0 && (
              <Stat
                title="含子代理的任务树总费用"
                icon={<GitFork className="h-3 w-3 text-purple-400" />}
                value={fmtCost(summary.tree_total_cost_usd)}
                className="text-purple-300"
              />
            )}
          </div>
        </div>
      </div>

      {/* Route mismatch */}
      {(summary.is_route_mismatch || summary.mismatch_step_count > 0) && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-rose-500/45 bg-rose-500/10 px-3.5 py-2 text-xs text-rose-200">
          <div className="flex items-center gap-2 font-medium" title="实际路由模型与客户端所选不一致">
            <TriangleAlert className="h-4 w-4 text-rose-400 shrink-0" />
            <span className="font-mono text-zinc-300">{summary.selected_model}</span>
            <ArrowRight className="h-3.5 w-3.5 text-rose-400" />
            <span className="font-mono font-semibold text-rose-300">{summary.current_model}</span>
          </div>
          <span className="font-mono text-[11px] text-rose-300/90" title="偏离所选的步数">
            ×{summary.mismatch_step_count}
          </span>
        </div>
      )}

      {/* Codex quota */}
      {summary.rate_limit && (summary.rate_limit.primary || summary.rate_limit.secondary) && (
        <div className="flex flex-wrap items-center gap-4 rounded-lg border border-emerald-500/25 bg-emerald-500/[0.05] px-3.5 py-2 text-xs">
          <span className="flex items-center gap-2 font-medium text-emerald-200" title="Codex 原生配额">
            <Gauge className="h-4 w-4 text-emerald-400" />
            配额
            {summary.rate_limit.plan_type && (
              <span className="rounded bg-emerald-500/20 px-1.5 py-0.5 font-mono text-[10px] uppercase text-emerald-300">
                {summary.rate_limit.plan_type}
              </span>
            )}
          </span>
          {[summary.rate_limit.primary, summary.rate_limit.secondary]
            .filter(Boolean)
            .map((win, idx) => (
              <div
                key={idx}
                className="flex min-w-[180px] flex-1 items-center gap-2 font-mono text-[11px] tabular-nums"
                title={`已用 ${win!.used_pct.toFixed(0)}% · ${fmtCountdown(win!.resets_at_sec)} 后重置`}
              >
                <span className="shrink-0 text-zinc-400">{fmtWindowLabel(win!.window_minutes)}</span>
                <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-white/[0.07]">
                  <div
                    className={`h-full rounded-full ${
                      win!.used_pct >= 90
                        ? "bg-red-500"
                        : win!.used_pct >= 70
                          ? "bg-amber-400"
                          : "bg-emerald-400"
                    }`}
                    style={{ width: `${Math.min(100, win!.used_pct)}%` }}
                  />
                </div>
                <span className="text-emerald-300 font-semibold">{win!.used_pct.toFixed(0)}%</span>
                <span className="text-zinc-500">↻{fmtCountdown(win!.resets_at_sec)}</span>
              </div>
            ))}
        </div>
      )}

      {/* Sub-agent tree */}
      {existingChildren.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5">
          <span
            className="flex items-center gap-1 text-[11px] text-purple-300"
            title={`任务树合计 ${fmtCost(summary.tree_total_cost_usd)} · ${fmtTokens(summary.tree_total_tokens)} tok`}
          >
            <GitFork className="h-3.5 w-3.5 text-purple-400" />
            {existingChildren.length}
          </span>
          {existingChildren.slice(0, 6).map((cid) => {
            const child = sessionMap.get(cid);
            if (!child) return null;
            return (
              <button
                key={cid}
                onClick={() => onSelectSession(cid)}
                className="flex max-w-[200px] items-center gap-1.5 rounded border border-purple-500/30 bg-purple-500/10 px-2 py-0.5 text-[10.5px] text-purple-200 hover:bg-purple-500/20"
                title={child.title}
              >
                <span className="truncate">↳ {child.title}</span>
                <span className="font-mono text-purple-300/80">{fmtCost(child.estimated_cost_usd)}</span>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
};
