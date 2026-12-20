import React, { useMemo, useState } from "react";
import {
  ArrowDownUp,
  Archive,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  Filter,
  Search,
} from "lucide-react";
import { api } from "../../lib/tauri";
import { categoryMeta, fmtClock, fmtTokens } from "../../lib/format";
import type { BlockCategory, ContextAnatomy, ContextBlock } from "../../types/telemetry";

interface ContextAnatomyTabProps {
  sessionId: string;
  anatomy: ContextAnatomy;
  blocks: ContextBlock[];
  focusedStepSeq: number | null;
  onClearFocusedStep: () => void;
}

export const ContextAnatomyTab: React.FC<ContextAnatomyTabProps> = ({
  sessionId,
  anatomy,
  blocks,
  focusedStepSeq,
  onClearFocusedStep,
}) => {
  const [sortBySize, setSortBySize] = useState(true);
  const [showEvicted, setShowEvicted] = useState(false);
  const [catFilter, setCatFilter] = useState<BlockCategory | "ALL">("ALL");
  const [query, setQuery] = useState("");
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [loadedFull, setLoadedFull] = useState<Record<string, string>>({});
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const categories: { key: BlockCategory; tokens: number }[] = [
    { key: "system_base", tokens: anatomy.system_base_tokens },
    { key: "tools", tokens: anatomy.tools_tokens },
    { key: "tool_results", tokens: anatomy.tool_results_tokens },
    { key: "messages", tokens: anatomy.messages_tokens },
    { key: "thinking", tokens: anatomy.thinking_tokens },
  ];

  const totalBreakdown = Math.max(
    1,
    categories.reduce((acc, c) => acc + c.tokens, 0),
  );

  const visibleBlocks = useMemo(() => {
    let list = blocks.filter((b) => {
      if (focusedStepSeq !== null) {
        const matchStep =
          b.step_seq === focusedStepSeq || b.step_seq === focusedStepSeq - 1;
        if (!matchStep) return false;
      } else if (!showEvicted && b.evicted) {
        return false;
      }
      if (catFilter !== "ALL" && b.category !== catFilter) return false;
      if (query.trim()) {
        const q = query.toLowerCase();
        return (
          b.title.toLowerCase().includes(q) ||
          b.content_preview.toLowerCase().includes(q) ||
          b.role_label.toLowerCase().includes(q)
        );
      }
      return true;
    });
    if (sortBySize) {
      list = [...list].sort((a, b) => b.est_tokens - a.est_tokens);
    }
    return list;
  }, [blocks, showEvicted, catFilter, query, sortBySize, focusedStepSeq]);

  const handleToggleExpand = async (b: ContextBlock) => {
    if (expandedId === b.block_id) {
      setExpandedId(null);
      return;
    }
    setExpandedId(b.block_id);
    if (!b.full_content && !loadedFull[b.block_id]) {
      try {
        const txt = await api.getContextBlockContent(sessionId, b.block_id);
        setLoadedFull((prev) => ({ ...prev, [b.block_id]: txt }));
      } catch {
        // fallback to preview
      }
    }
  };

  const handleCopy = async (id: string, text: string) => {
    await navigator.clipboard.writeText(text);
    setCopiedId(id);
    setTimeout(() => setCopiedId(null), 1500);
  };

  return (
    <div className="space-y-4">
      {focusedStepSeq !== null && (
        <div className="flex items-center justify-between rounded-xl border border-amber-500/40 bg-amber-500/10 px-4 py-2 text-xs text-amber-200">
          <span className="flex items-center gap-2 font-mono font-medium">
            <Filter className="h-3.5 w-3.5 text-amber-400" />
            Step #{focusedStepSeq}
          </span>
          <button
            onClick={onClearFocusedStep}
            className="rounded border border-amber-500/40 bg-amber-500/20 px-2.5 py-0.5 text-[11px] hover:bg-amber-500/30"
          >
            全部
          </button>
        </div>
      )}

      {/* Stacked Context Anatomy Card */}
      <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <h2 className="text-sm font-semibold text-zinc-100">上下文构成</h2>
            {anatomy.is_inferred_base && (
              <span
                title={anatomy.base_note}
                className="rounded bg-indigo-500/15 border border-indigo-500/30 px-1.5 py-0.5 text-[10px] font-medium text-indigo-300"
              >
                推算底座
              </span>
            )}
          </div>
          <div className="font-mono text-xs text-zinc-400 tabular-nums">
            <strong className="text-zinc-100">
              {fmtTokens(anatomy.active_surface_tokens)}
            </strong>{" "}
            / {fmtTokens(anatomy.context_window)}
          </div>
        </div>

        {/* Stacked proportional bar */}
        <div className="flex h-3.5 w-full overflow-hidden rounded-lg bg-white/[0.05] p-0.5 gap-0.5">
          {categories.map((c) => {
            const pct = (c.tokens / totalBreakdown) * 100;
            if (pct <= 0.3) return null;
            const meta = categoryMeta(c.key);
            return (
              <div
                key={c.key}
                title={`${meta.label}: ${fmtTokens(c.tokens)} (${pct.toFixed(1)}%)`}
                className={`h-full rounded-sm ${meta.bgClass} transition-all`}
                style={{ width: `${pct}%` }}
              />
            );
          })}
        </div>

        {/* 5 Category Legend Cards */}
        <div className="grid grid-cols-2 sm:grid-cols-5 gap-2">
          {categories.map((c) => {
            const meta = categoryMeta(c.key);
            const pct = (c.tokens / totalBreakdown) * 100;
            const active = catFilter === c.key;
            return (
              <button
                key={c.key}
                onClick={() =>
                  setCatFilter((prev) => (prev === c.key ? "ALL" : c.key))
                }
                className={`rounded-lg border p-2.5 text-left transition ${
                  active
                    ? "border-indigo-500/50 bg-indigo-500/10"
                    : "border-white/[0.06] bg-white/[0.02] hover:bg-white/[0.04]"
                }`}
              >
                <div className="flex items-center gap-1.5 text-[11px] text-zinc-400">
                  <span className={`h-2 w-2 rounded-full ${meta.bgClass}`} />
                  <span className="truncate">{meta.label}</span>
                </div>
                <div className="mt-1 flex items-baseline justify-between font-mono tabular-nums">
                  <span className="text-sm font-semibold text-zinc-100">
                    {fmtTokens(c.tokens)}
                  </span>
                  <span className="text-[10.5px] text-zinc-500">
                    {pct.toFixed(1)}%
                  </span>
                </div>
              </button>
            );
          })}
        </div>
      </div>

      {/* Block Controls */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 flex-1 min-w-[240px]">
          <div className="relative flex-1 max-w-sm">
            <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-zinc-500" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="搜索块..."
              className="w-full rounded-lg border border-white/[0.08] bg-[#11131C] pl-8 pr-3 py-1.5 text-xs text-zinc-200 placeholder-zinc-500 focus:border-indigo-500/50 focus:outline-none"
            />
          </div>
          {catFilter !== "ALL" && (
            <button
              onClick={() => setCatFilter("ALL")}
              className="rounded-lg border border-indigo-500/30 bg-indigo-500/15 px-2.5 py-1.5 text-[11px] text-indigo-200"
            >
              全部
            </button>
          )}
        </div>

        <div className="flex items-center gap-2">
          <button
            onClick={() => setShowEvicted((v) => !v)}
            title="显示或隐藏已压缩归档的上下文块"
            className={`flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs transition ${
              showEvicted
                ? "border-amber-500/40 bg-amber-500/15 text-amber-200"
                : "border-white/[0.08] bg-[#11131C] text-zinc-400 hover:text-zinc-200"
            }`}
          >
            <Archive className="h-3.5 w-3.5" />
            归档块
          </button>
          <button
            onClick={() => setSortBySize((v) => !v)}
            title="切换按大小或按时间排序"
            className={`flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs transition ${
              sortBySize
                ? "border-indigo-500/40 bg-indigo-500/15 text-indigo-200"
                : "border-white/[0.08] bg-[#11131C] text-zinc-400 hover:text-zinc-200"
            }`}
          >
            <ArrowDownUp className="h-3.5 w-3.5" />
            {sortBySize ? "按大小" : "按时间"}
          </button>
        </div>
      </div>

      {/* Blocks List */}
      <div className="space-y-1.5">
        {visibleBlocks.map((b) => {
          const meta = categoryMeta(b.category);
          const isOpen = expandedId === b.block_id;
          const rawText =
            loadedFull[b.block_id] ?? b.full_content ?? b.content_preview;
          return (
            <div
              key={b.block_id}
              className={`rounded-lg border transition ${
                b.evicted
                  ? "border-white/[0.04] bg-[#0D0F16]/60 opacity-60"
                  : "border-white/[0.07] bg-[#11131C]"
              }`}
            >
              <button
                onClick={() => handleToggleExpand(b)}
                className="flex w-full items-center justify-between gap-3 px-3.5 py-2.5 text-left hover:bg-white/[0.02]"
              >
                <div className="flex items-center gap-2.5 min-w-0">
                  {isOpen ? (
                    <ChevronDown className="h-3.5 w-3.5 text-zinc-500 shrink-0" />
                  ) : (
                    <ChevronRight className="h-3.5 w-3.5 text-zinc-500 shrink-0" />
                  )}
                  <span className={`h-2 w-2 rounded-full shrink-0 ${meta.bgClass}`} />
                  <span className="rounded bg-white/[0.06] px-1.5 py-0.5 text-[10px] font-medium text-zinc-300 shrink-0">
                    {b.role_label}
                  </span>
                  <span className="truncate text-xs font-medium text-zinc-200">
                    {b.title}
                  </span>
                  {b.is_inferred && (
                    <span className="rounded bg-indigo-500/20 px-1.5 py-0.5 text-[10px] text-indigo-300 shrink-0">
                      推算底座
                    </span>
                  )}
                  {b.evicted && (
                    <span className="rounded bg-zinc-700/60 px-1.5 py-0.5 text-[10px] text-zinc-400 shrink-0">
                      已压缩归档
                    </span>
                  )}
                </div>
                <div className="flex items-center gap-3 font-mono text-xs tabular-nums shrink-0">
                  {b.timestamp && (
                    <span className="text-[10.5px] text-zinc-500">
                      {fmtClock(b.timestamp)}
                    </span>
                  )}
                  <span className={`font-semibold ${meta.textClass}`}>
                    {fmtTokens(b.est_tokens)} tok
                  </span>
                </div>
              </button>

              {isOpen && (
                <div className="border-t border-white/[0.06] bg-[#0A0B10] px-4 py-3">
                  <div className="flex items-center justify-between mb-2">
                    <span className="text-[11px] text-zinc-500">
                      Step #{b.step_seq}
                      {b.model ? ` · ${b.model}` : ""}
                      {b.is_truncated && !loadedFull[b.block_id]
                        ? " · 正在加载完整内容..."
                        : ""}
                    </span>
                    <button
                      onClick={() => handleCopy(b.block_id, rawText)}
                      className="flex items-center gap-1 rounded border border-white/10 bg-white/[0.04] px-2 py-1 text-[11px] text-zinc-300 hover:bg-white/[0.08]"
                    >
                      {copiedId === b.block_id ? (
                        <>
                          <Check className="h-3 w-3 text-emerald-400" />
                          已复制
                        </>
                      ) : (
                        <>
                          <Copy className="h-3 w-3" />
                          复制原文
                        </>
                      )}
                    </button>
                  </div>
                  <pre className="max-h-96 overflow-auto whitespace-pre-wrap break-words rounded-lg border border-white/[0.05] bg-[#07080C] p-3 font-mono text-[11.5px] leading-relaxed text-zinc-300">
                    {rawText}
                  </pre>
                </div>
              )}
            </div>
          );
        })}
        {visibleBlocks.length === 0 && (
          <div className="rounded-xl border border-white/[0.06] bg-[#11131C] py-12 text-center text-xs text-zinc-500">
            当前筛选条件下无上下文块
          </div>
        )}
      </div>
    </div>
  );
};
