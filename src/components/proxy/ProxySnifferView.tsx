import React, { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  ArrowRight,
  Check,
  Copy,
  FileDiff,
  Link2,
  Play,
  RefreshCw,
  ShieldCheck,
  Square,
} from "lucide-react";
import { api } from "../../lib/tauri";
import { fmtClock, fmtTokens } from "../../lib/format";
import type { ProxyCallRecord, ProxyStatus } from "../../types/telemetry";

interface ProxySnifferViewProps {
  proxyStatus: ProxyStatus;
  onStatusChange: (s: ProxyStatus) => void;
}

interface ParsedBodyStruct {
  system: string;
  tools: string[];
  messages: { role: string; text: string }[];
}

function parseBodyStruct(raw: string): ParsedBodyStruct | null {
  if (!raw.trim()) return null;
  try {
    const obj = JSON.parse(raw);
    const sysRaw = obj.system ?? obj.instructions ?? obj.systemInstruction ?? "";
    const system =
      typeof sysRaw === "string"
        ? sysRaw
        : sysRaw
          ? JSON.stringify(sysRaw, null, 2)
          : "";
    const toolsArr = Array.isArray(obj.tools) ? obj.tools : [];
    const tools = toolsArr.map(
      (t: Record<string, unknown>) =>
        (t.name as string) ||
        ((t.function as Record<string, unknown> | undefined)?.name as string) ||
        "tool",
    );
    const msgsArr = obj.messages ?? obj.input ?? obj.contents ?? [];
    const messages = Array.isArray(msgsArr)
      ? msgsArr.map((m: Record<string, unknown>) => ({
          role: String(m.role ?? "item"),
          text:
            typeof m.content === "string"
              ? m.content
              : JSON.stringify(m.content ?? m.parts ?? m, null, 2),
        }))
      : [];
    return { system, tools, messages };
  } catch {
    return null;
  }
}

export const ProxySnifferView: React.FC<ProxySnifferViewProps> = ({
  proxyStatus,
  onStatusChange,
}) => {
  const [portInput, setPortInput] = useState(String(proxyStatus.port || 17890));
  const [logs, setLogs] = useState<ProxyCallRecord[]>([]);
  const [selectedCall, setSelectedCall] = useState<ProxyCallRecord | null>(null);
  const [inspectorTab, setInspectorTab] = useState<"structured" | "diff" | "raw">(
    "structured",
  );
  const [customUpstream, setCustomUpstream] = useState("http://127.0.0.1:8080");
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const refreshLogs = async () => {
    const [st, list] = await api.getProxyStatusAndLogs();
    onStatusChange(st);
    setLogs(list);
  };

  useEffect(() => {
    refreshLogs();
    const unlistenProm = api.onProxyCall((rec) => {
      setLogs((prev) => [rec, ...prev].slice(0, 100));
    });
    return () => {
      unlistenProm.then((fn) => fn());
    };
  }, []);

  const handleToggle = async () => {
    setBusy(true);
    try {
      const p = Number(portInput) || 17890;
      const st = await api.toggleProxy(!proxyStatus.running, p);
      onStatusChange(st);
    } finally {
      setBusy(false);
    }
  };

  const handleCopy = async (key: string, text: string) => {
    await navigator.clipboard.writeText(text);
    setCopiedKey(key);
    setTimeout(() => setCopiedKey(null), 1500);
  };

  const selectedStruct = useMemo(
    () => (selectedCall ? parseBodyStruct(selectedCall.req_full || selectedCall.req_excerpt) : null),
    [selectedCall],
  );

  const prevSameCall = useMemo(() => {
    if (!selectedCall) return null;
    const idx = logs.findIndex(
      (x) => x.id === selectedCall.id && x.timestamp_ms === selectedCall.timestamp_ms,
    );
    if (idx < 0) return null;
    return (
      logs
        .slice(idx + 1)
        .find(
          (x) =>
            x.protocol === selectedCall.protocol &&
            x.upstream_url === selectedCall.upstream_url &&
            (x.req_full || x.req_excerpt),
        ) ?? null
    );
  }, [selectedCall, logs]);

  const prevStruct = useMemo(
    () => (prevSameCall ? parseBodyStruct(prevSameCall.req_full || prevSameCall.req_excerpt) : null),
    [prevSameCall],
  );

  const port = proxyStatus.port || Number(portInput) || 17890;
  const encodedUpstream = encodeURIComponent(customUpstream.trim().replace(/\/+$/, ""));
  const chainedEndpoint = `http://127.0.0.1:${port}/upstream/${encodedUpstream}/v1`;

  const snippets = [
    {
      key: "openai",
      title: "OpenAI / Codex",
      code: `$env:OPENAI_BASE_URL="http://127.0.0.1:${port}/openai/v1"`,
    },
    {
      key: "codex-toml",
      title: "Codex config.toml",
      code: `base_url = "http://127.0.0.1:${port}/openai/v1"`,
    },
    {
      key: "anthropic",
      title: "Claude / Anthropic",
      code: `$env:ANTHROPIC_BASE_URL="http://127.0.0.1:${port}/anthropic"`,
    },
    {
      key: "deepseek",
      title: "DeepSeek",
      code: `$env:DEEPSEEK_BASE_URL="http://127.0.0.1:${port}/deepseek"`,
    },
  ];

  return (
    <div className="h-full overflow-y-auto p-6 space-y-5">
      {/* Header & Server Controls */}
      <div className="flex flex-wrap items-center justify-between gap-4 rounded-xl border border-white/[0.07] bg-[#11131C] p-4">
        <div className="space-y-1">
          <div className="flex flex-wrap items-center gap-2.5">
            <h1 className="text-base font-semibold text-zinc-100">透传代理</h1>
            <span
              className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] font-medium ${
                proxyStatus.running
                  ? "bg-emerald-500/15 text-emerald-300 border border-emerald-500/30"
                  : "bg-zinc-700/40 text-zinc-400 border border-white/10"
              }`}
            >
              <span
                className={`h-1.5 w-1.5 rounded-full ${
                  proxyStatus.running ? "bg-emerald-400 animate-pulse" : "bg-zinc-500"
                }`}
              />
              {proxyStatus.running ? `127.0.0.1:${port}` : "已停止"}
            </span>
            <span
              title="安全模式：不改写任何宿主配置文件，原封不动透传请求与 SSE 流，支持结构化报文与相邻请求 Prompt Diff"
              className="inline-flex items-center gap-1 rounded bg-emerald-500/10 border border-emerald-500/25 px-2 py-0.5 text-[10.5px] font-medium text-emerald-300"
            >
              <ShieldCheck className="h-3 w-3" /> 只读透传
            </span>
          </div>
          {proxyStatus.last_error && (
            <p className="text-xs text-red-400">{proxyStatus.last_error}</p>
          )}
        </div>

        <div className="flex items-center gap-2">
          <label className="text-xs text-zinc-400">端口</label>
          <input
            value={portInput}
            onChange={(e) => setPortInput(e.target.value)}
            disabled={proxyStatus.running}
            className="w-24 rounded-lg border border-white/10 bg-[#0B0C12] px-2.5 py-1.5 font-mono text-xs text-zinc-200 disabled:opacity-50"
          />
          <button
            onClick={handleToggle}
            disabled={busy}
            className={`flex items-center gap-1.5 rounded-lg px-3.5 py-1.5 text-xs font-medium transition ${
              proxyStatus.running
                ? "bg-red-500/15 text-red-300 border border-red-500/30 hover:bg-red-500/25"
                : "bg-indigo-500 text-white hover:bg-indigo-400"
            }`}
          >
            {proxyStatus.running ? (
              <>
                <Square className="h-3.5 w-3.5" /> 停止代理
              </>
            ) : (
              <>
                <Play className="h-3.5 w-3.5" /> 启动代理
              </>
            )}
          </button>
          <button
            onClick={refreshLogs}
            className="rounded-lg border border-white/10 bg-white/[0.04] p-2 text-zinc-400 hover:text-zinc-100"
            title="刷新抓包日志"
          >
            <RefreshCw className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* Quick Copy Snippets & Chained Upstream Generator */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-3">
        {snippets.map((s) => (
          <div
            key={s.key}
            className="rounded-xl border border-white/[0.07] bg-[#11131C] p-3.5 space-y-2"
          >
            <div className="flex items-center justify-between text-xs text-zinc-300 font-medium">
              <span>{s.title}</span>
              <button
                onClick={() => handleCopy(s.key, s.code)}
                className="flex items-center gap-1 rounded border border-white/10 bg-white/[0.04] px-2 py-0.5 text-[11px] text-zinc-300 hover:bg-white/[0.08]"
              >
                {copiedKey === s.key ? (
                  <>
                    <Check className="h-3 w-3 text-emerald-400" /> 已复制
                  </>
                ) : (
                  <>
                    <Copy className="h-3 w-3" /> 复制
                  </>
                )}
              </button>
            </div>
            <pre className="overflow-x-auto rounded-lg bg-[#08090E] px-3 py-2 font-mono text-[11.5px] text-indigo-300">
              {s.code}
            </pre>
          </div>
        ))}
      </div>

      {/* Chained Relay Generator */}
      <div className="rounded-xl border border-indigo-500/25 bg-indigo-500/[0.04] p-4 space-y-2.5">
        <div className="flex items-center gap-2 text-xs font-semibold text-indigo-200">
          <Link2 className="h-4 w-4 text-indigo-400" />
          串联上游
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <input
            value={customUpstream}
            onChange={(e) => setCustomUpstream(e.target.value)}
            placeholder="http://127.0.0.1:8080"
            className="flex-1 min-w-[260px] rounded-lg border border-white/10 bg-[#0B0C12] px-3 py-1.5 font-mono text-xs text-zinc-200"
          />
          <button
            onClick={() => handleCopy("chained", chainedEndpoint)}
            className="flex items-center gap-1.5 rounded-lg bg-indigo-500/20 border border-indigo-500/40 px-3 py-1.5 text-xs text-indigo-200 hover:bg-indigo-500/30"
          >
            {copiedKey === "chained" ? (
              <>
                <Check className="h-3.5 w-3.5 text-emerald-400" /> 已复制
              </>
            ) : (
              <>
                <Copy className="h-3.5 w-3.5" /> 复制 URL
              </>
            )}
          </button>
        </div>
        <div className="font-mono text-[11px] text-indigo-300/90 break-all">
          {chainedEndpoint}
        </div>
      </div>

      {/* Live Intercepted Calls Table */}
      <div className="rounded-xl border border-white/[0.07] bg-[#11131C] overflow-hidden">
        <div className="border-b border-white/[0.07] px-4 py-3 flex items-center justify-between">
          <div className="flex items-center gap-2">
            <h2 className="text-sm font-semibold text-zinc-100">请求流</h2>
            <span className="rounded bg-white/[0.06] px-2 py-0.5 font-mono text-[11px] tabular-nums text-zinc-300">
              {logs.length}
            </span>
          </div>
        </div>
        <div className="overflow-x-auto">
          <table className="w-full text-left text-xs">
            <thead className="border-b border-white/[0.07] bg-white/[0.02] text-[11px] text-zinc-400">
              <tr>
                <th className="px-4 py-2">时间</th>
                <th className="px-3 py-2">协议</th>
                <th className="px-3 py-2">状态</th>
                <th className="px-3 py-2">请求模型 → 实际响应模型</th>
                <th className="px-3 py-2 text-right">输入 (缓存)</th>
                <th className="px-3 py-2 text-right">输出</th>
                <th className="px-4 py-2 text-right">TTFT / 总耗时</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-white/[0.05]">
              {logs.map((r) => {
                const remapped =
                  r.requested_model &&
                  r.routed_model &&
                  r.requested_model !== r.routed_model;
                const active =
                  selectedCall?.id === r.id &&
                  selectedCall?.timestamp_ms === r.timestamp_ms;
                return (
                  <tr
                    key={`${r.id}-${r.timestamp_ms}`}
                    onClick={() => setSelectedCall(r)}
                    className={`cursor-pointer transition ${
                      active ? "bg-indigo-500/15" : "hover:bg-white/[0.03]"
                    }`}
                  >
                    <td className="px-4 py-2 font-mono text-[11px] text-zinc-500">
                      {fmtClock(r.timestamp_ms)}
                    </td>
                    <td className="px-3 py-2 uppercase font-mono text-[11px] text-amber-300">
                      {r.protocol}
                    </td>
                    <td className="px-3 py-2 font-mono">
                      <span
                        className={
                          r.status_code >= 400 ? "text-red-400" : "text-emerald-400"
                        }
                      >
                        {r.status_code}
                      </span>
                    </td>
                    <td className="px-3 py-2 font-mono text-[11.5px]">
                      {remapped ? (
                        <span className="inline-flex items-center gap-1 text-amber-300">
                          <span className="text-zinc-400">{r.requested_model}</span>
                          <ArrowRight className="h-3 w-3" />
                          <span className="font-semibold">{r.routed_model}</span>
                        </span>
                      ) : (
                        <span className="text-indigo-300">
                          {r.routed_model || r.requested_model || r.path}
                        </span>
                      )}
                    </td>
                    <td className="px-3 py-2 text-right font-mono tabular-nums text-zinc-300">
                      {fmtTokens(r.surface_tokens)}{" "}
                      <span className="text-emerald-400">
                        ({fmtTokens(r.cached_tokens)})
                      </span>
                    </td>
                    <td className="px-3 py-2 text-right font-mono tabular-nums text-sky-300">
                      {fmtTokens(r.output_tokens)}
                    </td>
                    <td className="px-4 py-2 text-right font-mono tabular-nums text-zinc-400">
                      {r.ttft_ms}ms / {r.duration_ms}ms
                    </td>
                  </tr>
                );
              })}
              {logs.length === 0 && (
                <tr>
                  <td colSpan={7} className="py-10 text-center text-zinc-500">
                    等待代理请求...
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>

      {/* Full Structured Payload & Prompt Diff Inspector */}
      {selectedCall && (
        <div className="rounded-xl border border-white/10 bg-[#0D0F16] p-4 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <span className="text-xs font-semibold text-zinc-200">
                报文检视器 · {selectedCall.upstream_url}/{selectedCall.path}
              </span>
              <div className="flex items-center gap-1 rounded-lg border border-white/10 bg-[#090A0F] p-0.5">
                {(
                  [
                    { id: "structured", label: "结构化上下文" },
                    { id: "diff", label: "相邻请求 Diff" },
                    { id: "raw", label: "完整 Raw 报文" },
                  ] as const
                ).map((t) => (
                  <button
                    key={t.id}
                    onClick={() => setInspectorTab(t.id)}
                    className={`rounded px-2.5 py-1 text-[11px] font-medium transition ${
                      inspectorTab === t.id
                        ? "bg-indigo-500/20 text-indigo-200"
                        : "text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    {t.label}
                  </button>
                ))}
              </div>
            </div>
            <button
              onClick={() => setSelectedCall(null)}
              className="text-xs text-zinc-400 hover:text-zinc-200"
            >
              关闭
            </button>
          </div>

          {inspectorTab === "structured" && (
            <div className="space-y-3">
              {selectedStruct ? (
                <>
                  {selectedStruct.system && (
                    <div className="rounded-lg border border-indigo-500/25 bg-[#08090E] p-3">
                      <div className="text-[11px] font-semibold text-indigo-300 mb-1">
                        System / Instructions
                      </div>
                      <pre className="max-h-48 overflow-auto whitespace-pre-wrap break-words font-mono text-[11px] text-zinc-300">
                        {selectedStruct.system}
                      </pre>
                    </div>
                  )}
                  {selectedStruct.tools.length > 0 && (
                    <div className="rounded-lg border border-cyan-500/25 bg-[#08090E] p-3">
                      <div className="text-[11px] font-semibold text-cyan-300 mb-1.5">
                        Tools ({selectedStruct.tools.length})
                      </div>
                      <div className="flex flex-wrap gap-1.5">
                        {selectedStruct.tools.map((tn, i) => (
                          <span
                            key={`${tn}-${i}`}
                            className="rounded bg-cyan-500/15 px-2 py-0.5 font-mono text-[10.5px] text-cyan-200"
                          >
                            {tn}
                          </span>
                        ))}
                      </div>
                    </div>
                  )}
                  <div className="space-y-1.5 max-h-80 overflow-y-auto">
                    {selectedStruct.messages.map((m, i) => (
                      <div
                        key={i}
                        className="rounded-lg border border-white/[0.06] bg-[#08090E] p-2.5"
                      >
                        <div className="text-[10.5px] font-semibold uppercase text-amber-300 mb-1">
                          {m.role}
                        </div>
                        <pre className="whitespace-pre-wrap break-words font-mono text-[11px] text-zinc-300 max-h-40 overflow-auto">
                          {m.text}
                        </pre>
                      </div>
                    ))}
                  </div>
                </>
              ) : (
                <div className="text-xs text-zinc-500 py-4">
                  未能解析结构化 JSON（可能是非 JSON 请求或仅存有截断摘录）
                </div>
              )}
            </div>
          )}

          {inspectorTab === "diff" && (
            <div className="space-y-3 text-xs">
              {selectedStruct && prevStruct ? (
                <>
                  <div
                    className={`flex items-center gap-2 rounded-lg border p-3 ${
                      selectedStruct.system !== prevStruct.system
                        ? "border-amber-500/40 bg-amber-500/10 text-amber-200"
                        : "border-emerald-500/30 bg-emerald-500/10 text-emerald-200"
                    }`}
                  >
                    {selectedStruct.system !== prevStruct.system ? (
                      <>
                        <AlertTriangle className="h-4 w-4 text-amber-400" />
                        <span>System Prompt 变动 · 缓存失效</span>
                      </>
                    ) : (
                      <>
                        <Check className="h-4 w-4 text-emerald-400" />
                        <span>System Prompt 一致 · 命中前缀缓存</span>
                      </>
                    )}
                  </div>

                  <div className="rounded-lg border border-white/[0.06] bg-[#08090E] p-3 space-y-2">
                    <div className="flex items-center gap-2 font-medium text-zinc-200">
                      <FileDiff className="h-4 w-4 text-indigo-400" />
                      消息增量对比 ({prevStruct.messages.length} 条 →{" "}
                      {selectedStruct.messages.length} 条)
                    </div>
                    {selectedStruct.messages
                      .slice(prevStruct.messages.length)
                      .map((m, i) => (
                        <div
                          key={i}
                          className="rounded border border-emerald-500/25 bg-emerald-500/[0.06] p-2.5"
                        >
                          <div className="text-[10.5px] font-semibold text-emerald-300 mb-1">
                            + 新增 {m.role}
                          </div>
                          <pre className="whitespace-pre-wrap break-words font-mono text-[11px] text-zinc-200 max-h-40 overflow-auto">
                            {m.text}
                          </pre>
                        </div>
                      ))}
                    {selectedStruct.messages.length <= prevStruct.messages.length && (
                      <div className="text-zinc-400 text-[11px]">
                        消息数量未增加（可能是重试或部分消息被修改/截断）。
                      </div>
                    )}
                  </div>
                </>
              ) : (
                <div className="py-6 text-center text-zinc-500">
                  找不到同协议/同上游的前序完整请求可用于 Diff 对比
                </div>
              )}
            </div>
          )}

          {inspectorTab === "raw" && (
            <div className="grid grid-cols-1 lg:grid-cols-2 gap-3">
              <div>
                <div className="text-[11px] text-zinc-400 mb-1">Request Raw</div>
                <pre className="max-h-72 overflow-auto rounded-lg bg-[#08090E] p-3 font-mono text-[11px] text-zinc-300 whitespace-pre-wrap break-all">
                  {selectedCall.req_full || selectedCall.req_excerpt}
                </pre>
              </div>
              <div>
                <div className="text-[11px] text-zinc-400 mb-1">Response / SSE Raw</div>
                <pre className="max-h-72 overflow-auto rounded-lg bg-[#08090E] p-3 font-mono text-[11px] text-zinc-300 whitespace-pre-wrap break-all">
                  {selectedCall.resp_full || selectedCall.resp_excerpt}
                </pre>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
};
