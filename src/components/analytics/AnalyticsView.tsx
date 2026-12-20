import React, { useEffect, useState } from "react";
import {
  AlertTriangle,
  BarChart3,
  Check,
  Copy,
  Cpu,
  DollarSign,
  Download,
  FolderGit2,
  Layers,
  Zap,
} from "lucide-react";
import { api } from "../../lib/tauri";
import { fmtCost, fmtTokens, harnessMeta } from "../../lib/format";
import type { AnalyticsSummary } from "../../types/telemetry";

export const AnalyticsView: React.FC = () => {
  const [days, setDays] = useState<number>(30);
  const [data, setData] = useState<AnalyticsSummary | null>(null);
  const [loading, setLoading] = useState(false);
  const [exportedPath, setExportedPath] = useState<string | null>(null);
  const [copiedPath, setCopiedPath] = useState(false);

  useEffect(() => {
    let active = true;
    setLoading(true);
    api
      .getAnalyticsSummary(days)
      .then((res) => {
        if (active) setData(res);
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [days]);

  const handleExport = async (fmt: "csv" | "json") => {
    const p = await api.exportAnalyticsReport(days, fmt);
    setExportedPath(p);
    setCopiedPath(false);
  };

  const handleCopyPath = async () => {
    if (!exportedPath) return;
    await navigator.clipboard.writeText(exportedPath);
    setCopiedPath(true);
    setTimeout(() => setCopiedPath(false), 1500);
  };

  const ranges = [
    { label: "今日", days: 1 },
    { label: "7天", days: 7 },
    { label: "30天", days: 30 },
    { label: "全部", days: 0 },
  ];

  const maxDailyCost = Math.max(
    0.0001,
    ...(data?.daily.map((d) => d.total_cost_usd) ?? [0.0001]),
  );
  const maxModelTokens = Math.max(
    1,
    ...(data?.by_model.map(
      (m) => m.total_uncached_input + m.total_cached_input + m.total_output,
    ) ?? [1]),
  );

  const budgetRatio =
    data && data.daily_budget_usd > 0
      ? Math.min(100, (data.today_cost_usd / data.daily_budget_usd) * 100)
      : 0;
  const overBudget =
    data && data.daily_budget_usd > 0 && data.today_cost_usd >= data.daily_budget_usd;
  const warnBudget =
    data &&
    data.daily_budget_usd > 0 &&
    data.today_cost_usd >= data.daily_budget_usd * 0.8;

  return (
    <div className="h-full overflow-y-auto p-6 space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-lg font-semibold text-zinc-100">统计账单</h1>

        <div className="flex flex-wrap items-center gap-2">
          <button
            onClick={() => handleExport("csv")}
            title="导出 CSV 报表"
            className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-[#11131C] px-3 py-1.5 text-xs text-zinc-200 hover:bg-white/[0.06]"
          >
            <Download className="h-3.5 w-3.5 text-emerald-400" />
            CSV
          </button>
          <button
            onClick={() => handleExport("json")}
            title="导出 JSON 报表"
            className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-[#11131C] px-3 py-1.5 text-xs text-zinc-200 hover:bg-white/[0.06]"
          >
            <Download className="h-3.5 w-3.5 text-indigo-400" />
            JSON
          </button>

          <div className="flex items-center gap-1 rounded-lg border border-white/[0.08] bg-[#11131C] p-1">
            {ranges.map((r) => (
              <button
                key={r.days}
                onClick={() => setDays(r.days)}
                className={`rounded-md px-3 py-1 text-xs font-medium transition ${
                  days === r.days
                    ? "bg-indigo-500/20 text-indigo-200"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                {r.label}
              </button>
            ))}
          </div>
        </div>
      </div>

      {exportedPath && (
        <div className="flex items-center justify-between gap-2 rounded-xl border border-emerald-500/35 bg-emerald-500/10 px-4 py-2.5 text-xs text-emerald-200">
          <span className="truncate font-mono">已导出报表至: {exportedPath}</span>
          <button
            onClick={handleCopyPath}
            className="flex items-center gap-1 rounded border border-emerald-500/30 bg-emerald-500/20 px-2.5 py-1 text-[11px] shrink-0"
          >
            {copiedPath ? (
              <>
                <Check className="h-3 w-3" /> 已复制路径
              </>
            ) : (
              <>
                <Copy className="h-3 w-3" /> 复制路径
              </>
            )}
          </button>
        </div>
      )}

      {loading && !data ? (
        <div className="py-16 text-center text-xs text-zinc-500">加载统计中...</div>
      ) : data ? (
        <>
          {/* Daily Budget Bar */}
          <div
            className={`rounded-xl border p-4 space-y-2 ${
              overBudget
                ? "border-red-500/50 bg-red-500/[0.06]"
                : warnBudget
                  ? "border-amber-500/40 bg-amber-500/[0.05]"
                  : "border-white/[0.07] bg-[#11131C]"
            }`}
          >
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
              <span
                title="可在「配置」中调整每日预算"
                className="flex items-center gap-2 font-medium text-zinc-200"
              >
                {overBudget && <AlertTriangle className="h-4 w-4 text-red-400" />}
                今日预算
              </span>
              <span className="font-mono tabular-nums">
                <strong
                  className={
                    overBudget
                      ? "text-red-400"
                      : warnBudget
                        ? "text-amber-300"
                        : "text-emerald-400"
                  }
                >
                  {fmtCost(data.today_cost_usd)}
                </strong>{" "}
                <span className="text-zinc-500">
                  / {fmtCost(data.daily_budget_usd)} ({budgetRatio.toFixed(0)}%)
                </span>
              </span>
            </div>
            <div className="h-2 w-full overflow-hidden rounded-full bg-white/[0.07]">
              <div
                className={`h-full rounded-full transition-all ${
                  overBudget
                    ? "bg-red-500"
                    : warnBudget
                      ? "bg-amber-400"
                      : "bg-emerald-400"
                }`}
                style={{ width: `${budgetRatio}%` }}
              />
            </div>
          </div>

          {/* KPI Summary Row */}
          {(() => {
            const totalIn = data.total_uncached_input + data.total_cached_input;
            const cachedShare = totalIn > 0 ? (data.total_cached_input / totalIn) * 100 : 0;
            const totalAll = Math.max(1, totalIn + data.total_output);
            const outShare = (data.total_output / totalAll) * 100;
            return (
              <div className="grid grid-cols-2 lg:grid-cols-4 gap-3">
                <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4">
                  <div className="flex items-center gap-2 text-xs text-zinc-400">
                    <DollarSign className="h-4 w-4 text-sky-400" />
                    总花费
                  </div>
                  <div className="mt-2 font-mono text-2xl font-semibold text-zinc-100 tabular-nums">
                    {fmtCost(data.total_cost_usd)}
                  </div>
                  <div className="mt-2 flex items-center gap-2 font-mono text-[11px] text-zinc-400 tabular-nums">
                    <span className="rounded bg-white/[0.05] px-1.5 py-0.5">{data.total_sessions} 会话</span>
                    <span className="rounded bg-white/[0.05] px-1.5 py-0.5">{data.total_steps} 步</span>
                  </div>
                </div>

                <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4">
                  <div className="flex items-center gap-2 text-xs text-zinc-400">
                    <Layers className="h-4 w-4 text-indigo-400" />
                    总输入
                  </div>
                  <div className="mt-2 font-mono text-2xl font-semibold text-zinc-100 tabular-nums">
                    {fmtTokens(totalIn)}
                  </div>
                  <div
                    className="mt-2 flex h-1.5 w-full overflow-hidden rounded-full bg-white/[0.07]"
                    title={`缓存 ${fmtTokens(data.total_cached_input)} · 新写 ${fmtTokens(data.total_uncached_input)}`}
                  >
                    <div className="h-full bg-emerald-400" style={{ width: `${cachedShare}%` }} />
                    <div className="h-full bg-indigo-400/70" style={{ width: `${100 - cachedShare}%` }} />
                  </div>
                  <div className="mt-1.5 flex justify-between font-mono text-[10.5px] tabular-nums">
                    <span className="text-emerald-300">Hit {fmtTokens(data.total_cached_input)}</span>
                    <span className="text-zinc-400">New {fmtTokens(data.total_uncached_input)}</span>
                  </div>
                </div>

                <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4">
                  <div className="flex items-center gap-2 text-xs text-zinc-400">
                    <Zap className="h-4 w-4 text-emerald-400" />
                    缓存命中率
                  </div>
                  <div className="mt-2 font-mono text-2xl font-semibold text-emerald-400 tabular-nums">
                    {data.avg_cache_hit_pct.toFixed(1)}%
                  </div>
                  <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-white/[0.07]">
                    <div
                      className="h-full rounded-full bg-emerald-400"
                      style={{ width: `${Math.min(100, data.avg_cache_hit_pct)}%` }}
                    />
                  </div>
                </div>

                <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4">
                  <div className="flex items-center justify-between text-xs text-zinc-400">
                    <span className="flex items-center gap-2">
                      <Cpu className="h-4 w-4 text-purple-400" />
                      总输出
                    </span>
                    <span className="font-mono text-[11px] text-purple-300 tabular-nums">
                      {outShare.toFixed(1)}%
                    </span>
                  </div>
                  <div className="mt-2 font-mono text-2xl font-semibold text-zinc-100 tabular-nums">
                    {fmtTokens(data.total_output)}
                  </div>
                  <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-white/[0.07]">
                    <div
                      className="h-full rounded-full bg-purple-400"
                      style={{ width: `${Math.min(100, outShare)}%` }}
                    />
                  </div>
                </div>
              </div>
            );
          })()}

          {/* Daily Trend Bar Chart */}
          <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4 space-y-3">
            <div className="flex items-center justify-between">
              <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                <BarChart3 className="h-4 w-4 text-indigo-400" />
                每日趋势
              </h2>
              <span className="rounded bg-white/[0.05] px-2 py-0.5 font-mono text-[11px] tabular-nums text-zinc-400">
                {data.daily.length}d
              </span>
            </div>
            {data.daily.length === 0 ? (
              <div className="py-10 text-center text-xs text-zinc-500">暂无趋势数据</div>
            ) : (
              <div className="flex items-end gap-2 h-36 pt-4 overflow-x-auto">
                {data.daily.map((d) => {
                  const pct = Math.max(6, (d.total_cost_usd / maxDailyCost) * 100);
                  return (
                    <div
                      key={d.day}
                      className="flex flex-1 min-w-[36px] flex-col items-center gap-1.5 group"
                      title={`${d.day}\nCost: ${fmtCost(d.total_cost_usd)}\nInput: ${fmtTokens(d.total_uncached_input + d.total_cached_input)}\nOutput: ${fmtTokens(d.total_output)}`}
                    >
                      <span className="font-mono text-[10px] text-zinc-400 opacity-0 group-hover:opacity-100 transition">
                        {fmtCost(d.total_cost_usd)}
                      </span>
                      <div className="w-full max-w-[32px] flex-1 flex items-end">
                        <div
                          className="w-full rounded-t bg-gradient-to-t from-indigo-600/70 to-indigo-400/90 group-hover:from-indigo-500 group-hover:to-sky-400 transition-all"
                          style={{ height: `${pct}%` }}
                        />
                      </div>
                      <span className="font-mono text-[9.5px] text-zinc-500">
                        {d.day.slice(5)}
                      </span>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
            {/* By Harness */}
            <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4 space-y-3">
              <h2 className="text-sm font-semibold text-zinc-100">Harness 分布</h2>
              <div className="space-y-2.5">
                {(() => {
                  const maxHCost = Math.max(
                    0.0001,
                    ...data.by_harness.map((x) => x.total_cost_usd),
                  );
                  return data.by_harness.map((h) => {
                    const hm = harnessMeta(h.harness);
                    const totalTok =
                      h.total_uncached_input + h.total_cached_input + h.total_output;
                    const barPct = Math.max(3, (h.total_cost_usd / maxHCost) * 100);
                    return (
                      <div
                        key={h.harness}
                        className="rounded-lg border border-white/[0.05] bg-white/[0.02] px-3 py-2.5 space-y-1.5"
                      >
                        <div className="flex items-center justify-between">
                          <div className="flex items-center gap-2.5">
                            <span
                              className={`rounded px-2 py-0.5 text-[11px] font-semibold ${hm.badgeClass}`}
                            >
                              {hm.label}
                            </span>
                            <span className="font-mono text-xs text-zinc-400 tabular-nums">
                              {h.session_count}
                            </span>
                          </div>
                          <div className="flex items-center gap-4 font-mono text-xs tabular-nums">
                            <span className="text-zinc-400">{fmtTokens(totalTok)}</span>
                            <span className="font-semibold text-zinc-100">
                              {fmtCost(h.total_cost_usd)}
                            </span>
                          </div>
                        </div>
                        <div className="h-1 w-full overflow-hidden rounded-full bg-white/[0.05]">
                          <div
                            className={`h-full rounded-full ${hm.dotClass}`}
                            style={{ width: `${barPct}%` }}
                          />
                        </div>
                      </div>
                    );
                  });
                })()}
              </div>
            </div>

            {/* By Project */}
            <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4 space-y-3">
              <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                <FolderGit2 className="h-4 w-4 text-emerald-400" />
                工作区排行
              </h2>
              <div className="space-y-2 max-h-72 overflow-y-auto pr-1">
                {data.by_project.map((p) => (
                  <div
                    key={p.cwd}
                    className="flex items-center justify-between gap-2 rounded-lg border border-white/[0.05] bg-white/[0.02] px-3 py-2 text-xs"
                  >
                    <div className="min-w-0">
                      <div className="truncate font-mono text-zinc-200">{p.cwd}</div>
                      <div className="font-mono text-[10.5px] text-zinc-500">
                        {p.session_count} 会话
                      </div>
                    </div>
                    <div className="text-right font-mono tabular-nums shrink-0">
                      <div className="font-semibold text-zinc-100">
                        {fmtCost(p.total_cost_usd)}
                      </div>
                      <div className="text-[10.5px] text-zinc-400">
                        {fmtTokens(p.total_tokens)}
                      </div>
                    </div>
                  </div>
                ))}
              </div>
            </div>
          </div>

          {/* By Model Routing Distribution */}
          <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4 space-y-3">
            <h2 className="text-sm font-semibold text-zinc-100">模型路由分布</h2>
            <div className="space-y-2.5">
              {data.by_model.map((m) => {
                const tot =
                  m.total_uncached_input + m.total_cached_input + m.total_output;
                const widthPct = Math.max(2, (tot / maxModelTokens) * 100);
                return (
                  <div key={m.model} className="space-y-1">
                    <div className="flex items-center justify-between text-xs">
                      <div className="flex items-center gap-2">
                        <span className="font-mono text-indigo-300 font-medium">
                          {m.model}
                        </span>
                        <span className="text-[11px] text-zinc-500">
                          {m.step_count} steps
                        </span>
                      </div>
                      <div className="flex items-center gap-4 font-mono tabular-nums">
                        <span className="text-zinc-400">
                          In:{fmtTokens(m.total_uncached_input)} · Hit:
                          {fmtTokens(m.total_cached_input)} · Out:
                          {fmtTokens(m.total_output)}
                        </span>
                        <span className="font-semibold text-zinc-100">
                          {fmtCost(m.total_cost_usd)}
                        </span>
                      </div>
                    </div>
                    <div className="h-1.5 w-full rounded-full bg-white/[0.05] overflow-hidden">
                      <div
                        className="h-full rounded-full bg-indigo-500/80"
                        style={{ width: `${widthPct}%` }}
                      />
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </>
      ) : null}
    </div>
  );
};
