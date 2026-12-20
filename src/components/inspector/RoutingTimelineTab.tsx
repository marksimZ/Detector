import React from "react";
import { ArrowRight, Flame, GitBranch, Layers, Search, Snowflake, Sparkles, TriangleAlert, Zap } from "lucide-react";
import { fmtClock, fmtCost, fmtSignedTokens, fmtTokens } from "../../lib/format";
import type { TurnStep } from "../../types/telemetry";

interface RoutingTimelineTabProps {
  steps: TurnStep[];
  onInspectStepBlocks: (stepSeq: number) => void;
}

export const RoutingTimelineTab: React.FC<RoutingTimelineTabProps> = ({
  steps,
  onInspectStepBlocks,
}) => {
  return (
    <div className="rounded-xl border border-white/[0.07] bg-[#11131C] overflow-hidden">
      <div className="border-b border-white/[0.07] px-4 py-3 flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-3">
          <h2 className="text-sm font-semibold text-zinc-100">路由时间线</h2>
          <div className="flex items-center gap-2 text-[10.5px]">
            <span className="inline-flex items-center gap-1 rounded bg-amber-500/10 px-1.5 py-0.5 text-amber-300">
              <GitBranch className="h-2.5 w-2.5" /> 切模
            </span>
            <span className="inline-flex items-center gap-1 rounded bg-amber-500/10 px-1.5 py-0.5 text-amber-300">
              <Flame className="h-2.5 w-2.5" /> 暴涨
            </span>
            <span className="inline-flex items-center gap-1 rounded bg-cyan-500/10 px-1.5 py-0.5 text-cyan-300">
              <Snowflake className="h-2.5 w-2.5" /> 断崖
            </span>
            <span className="inline-flex items-center gap-1 rounded bg-purple-500/10 px-1.5 py-0.5 text-purple-300">
              <Layers className="h-2.5 w-2.5" /> 压缩
            </span>
            <span className="inline-flex items-center gap-1 rounded bg-cyan-500/10 px-1.5 py-0.5 text-cyan-300">
              <Zap className="h-2.5 w-2.5" /> 编排
            </span>
          </div>
        </div>
        <span className="rounded bg-white/[0.06] px-2 py-0.5 font-mono text-[11px] tabular-nums text-zinc-300">
          {steps.length} 步
        </span>
      </div>

      <div className="overflow-x-auto">
        <table className="w-full text-left text-xs">
          <thead className="border-b border-white/[0.07] bg-white/[0.02] text-[11px] text-zinc-400">
            <tr>
              <th className="px-4 py-2.5 font-medium">#</th>
              <th className="px-3 py-2.5 font-medium">时间</th>
              <th className="px-3 py-2.5 font-medium">阶段</th>
              <th className="px-3 py-2.5 font-medium">路由模型</th>
              <th className="px-3 py-2.5 font-medium text-right">水位</th>
              <th className="px-3 py-2.5 font-medium text-right">Δ</th>
              <th className="px-3 py-2.5 font-medium text-right">新写 / 命中</th>
              <th className="px-3 py-2.5 font-medium text-right">输出</th>
              <th className="px-3 py-2.5 font-medium text-right">费用</th>
              <th className="px-3 py-2.5 font-medium text-right">定位</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-white/[0.05]">
            {steps.map((st, idx) => {
              const cachePct = Math.round(st.cache_hit_pct);
              return (
                <React.Fragment key={`${st.step_seq}-${idx}`}>
                  {st.is_model_switch && st.prev_model && (
                    <tr className="bg-amber-500/[0.07]">
                      <td colSpan={10} className="px-4 py-1.5 text-[11px] text-amber-200">
                        <span className="inline-flex items-center gap-2 font-mono">
                          <GitBranch className="h-3.5 w-3.5 text-amber-400" />
                          <span className="text-zinc-300">{st.prev_model}</span>
                          <ArrowRight className="h-3 w-3 text-amber-400" />
                          <span className="font-semibold text-amber-300">{st.routed_model}</span>
                        </span>
                      </td>
                    </tr>
                  )}
                  {st.is_cache_cliff && (
                    <tr className="bg-cyan-500/[0.08]">
                      <td colSpan={10} className="px-4 py-1.5 text-[11px] text-cyan-200">
                        <span className="inline-flex items-center gap-2 font-mono">
                          <Snowflake className="h-3.5 w-3.5 text-cyan-400" />
                          缓存断崖 · {cachePct}% · +{fmtTokens(st.uncached_input)}
                        </span>
                      </td>
                    </tr>
                  )}
                  {st.is_compaction && (
                    <tr className="bg-purple-500/[0.08]">
                      <td colSpan={10} className="px-4 py-1.5 text-[11px] text-purple-200">
                        <span className="inline-flex items-center gap-2 font-medium">
                          <Layers className="h-3.5 w-3.5 text-purple-400" />
                          Compaction
                        </span>
                      </td>
                    </tr>
                  )}
                  <tr className="hover:bg-white/[0.02] transition">
                    <td className="px-4 py-2.5 font-mono text-zinc-400 tabular-nums">
                      #{st.step_seq}
                    </td>
                    <td className="px-3 py-2.5 font-mono text-[11px] text-zinc-500 tabular-nums">
                      {fmtClock(st.timestamp)}
                    </td>
                    <td className="px-3 py-2.5">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="rounded bg-white/[0.06] px-1.5 py-0.5 text-[10.5px] text-zinc-300">
                          {st.phase}
                        </span>
                        {st.subagent_launched && (
                          <span className="inline-flex items-center gap-1 rounded bg-purple-500/15 border border-purple-500/30 px-1.5 py-0.5 text-[10px] text-purple-200">
                            <Sparkles className="h-2.5 w-2.5" />
                            Subagent: {st.subagent_launched}
                          </span>
                        )}
                      </div>
                    </td>
                    <td className="px-3 py-2.5 font-mono text-[11.5px] text-indigo-300">
                      {st.requested_model &&
                      st.requested_model !== st.routed_model ? (
                        st.is_orchestrated_relay ? (
                          <span className="flex items-center gap-1.5">
                            <span className="text-zinc-500">
                              {st.requested_model}
                            </span>
                            <ArrowRight className="h-3 w-3 text-cyan-400" />
                            <span className="text-cyan-300 font-semibold">
                              {st.routed_model}
                            </span>
                            <span
                              title="编排模式自动调度轻量模型执行"
                              className="inline-flex items-center gap-0.5 rounded bg-cyan-500/15 px-1 py-0.5 text-[9.5px] text-cyan-200"
                            >
                              <Zap className="h-2.5 w-2.5" /> 编排轻量
                            </span>
                          </span>
                        ) : (
                          <span className="flex items-center gap-1.5">
                            <span className="text-zinc-500 line-through">
                              {st.requested_model}
                            </span>
                            <ArrowRight className="h-3 w-3 text-rose-400" />
                            <span className="text-rose-300 font-semibold">
                              {st.routed_model}
                            </span>
                            {st.is_route_mismatch && (
                              <span
                                title="实际路由与客户端所选模型不一致"
                                className="inline-flex items-center gap-0.5 rounded bg-rose-500/20 px-1 py-0.5 text-[9.5px] text-rose-200"
                              >
                                <TriangleAlert className="h-2.5 w-2.5" /> 偏离所选
                              </span>
                            )}
                          </span>
                        )
                      ) : (
                        st.routed_model
                      )}
                    </td>
                    <td className="px-3 py-2.5 text-right font-mono tabular-nums text-zinc-200">
                      {fmtTokens(st.surface_tokens)}
                    </td>
                    <td className="px-3 py-2.5 text-right font-mono tabular-nums">
                      <span
                        className={`inline-flex items-center gap-1 ${
                          st.is_context_spike
                            ? "text-amber-300 font-semibold"
                            : st.delta_surface_tokens < 0
                              ? "text-purple-300"
                              : "text-zinc-400"
                        }`}
                      >
                        {st.is_context_spike && <Flame className="h-3 w-3 text-amber-400" />}
                        {fmtSignedTokens(st.delta_surface_tokens)}
                      </span>
                    </td>
                    <td className="px-3 py-2.5 text-right font-mono tabular-nums">
                      <span className="text-zinc-300">
                        {fmtTokens(st.uncached_input)}
                      </span>
                      <span className="text-zinc-600"> / </span>
                      <span className="text-emerald-400">
                        {fmtTokens(st.cached_input)}
                      </span>
                      <span className="ml-1 text-[10px] text-zinc-500">
                        ({cachePct}%)
                      </span>
                    </td>
                    <td className="px-3 py-2.5 text-right font-mono tabular-nums text-sky-300">
                      {fmtTokens(st.output_tokens)}
                      {st.reasoning_tokens > 0 && (
                        <span className="ml-1 text-[10px] text-purple-300">
                          (R:{fmtTokens(st.reasoning_tokens)})
                        </span>
                      )}
                    </td>
                    <td className="px-3 py-2.5 text-right font-mono tabular-nums text-zinc-300">
                      {fmtCost(st.cost_usd)}
                    </td>
                    <td className="px-3 py-2.5 text-right">
                      <button
                        onClick={() => onInspectStepBlocks(st.step_seq)}
                        title="定位本步新增的上下文块"
                        className="inline-flex items-center gap-1 rounded border border-white/10 bg-white/[0.04] px-2 py-0.5 text-[10.5px] text-zinc-300 hover:bg-indigo-500/20 hover:border-indigo-500/40 hover:text-indigo-200"
                      >
                        <Search className="h-2.5 w-2.5" />
                        定位
                      </button>
                    </td>
                  </tr>
                </React.Fragment>
              );
            })}
            {steps.length === 0 && (
              <tr>
                <td colSpan={10} className="py-10 text-center text-zinc-500">
                  暂无 step 明细（例如纯缓存概要会话）
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
};
