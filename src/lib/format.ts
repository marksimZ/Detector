import type { BlockCategory, HarnessKind } from "../types/telemetry";

export function fmtTokens(n: number): string {
  if (!Number.isFinite(n) || n <= 0) return "0";
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 10_000) return `${(n / 1_000).toFixed(1)}k`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(2)}k`;
  return `${Math.round(n)}`;
}

export function fmtSignedTokens(n: number): string {
  if (!Number.isFinite(n) || n === 0) return "0";
  const sign = n > 0 ? "+" : "-";
  return `${sign}${fmtTokens(Math.abs(n))}`;
}

export function fmtCost(usd: number): string {
  if (!Number.isFinite(usd) || usd <= 0) return "$0.00";
  if (usd < 0.01) return `$${usd.toFixed(4)}`;
  if (usd < 1) return `$${usd.toFixed(3)}`;
  return `$${usd.toFixed(2)}`;
}

export function fmtRelTime(ms: number): string {
  if (!ms) return "-";
  const diff = Math.max(0, Date.now() - ms);
  const sec = Math.floor(diff / 1000);
  if (sec < 10) return "刚刚";
  if (sec < 60) return `${sec}s前`;
  const min = Math.floor(sec / 60);
  if (min < 60) return `${min}m前`;
  const hr = Math.floor(min / 60);
  if (hr < 24) return `${hr}h前`;
  const days = Math.floor(hr / 24);
  return `${days}d前`;
}

export function fmtCountdown(resetsAtSec: number): string {
  if (!resetsAtSec) return "-";
  const diffSec = resetsAtSec - Math.floor(Date.now() / 1000);
  if (diffSec <= 0) return "即将重置";
  const d = Math.floor(diffSec / 86400);
  const h = Math.floor((diffSec % 86400) / 3600);
  const m = Math.floor((diffSec % 3600) / 60);
  if (d > 0) return `${d}d ${h}h`;
  if (h > 0) return `${h}h ${m}m`;
  return `${m}m`;
}

export function fmtWindowLabel(mins: number): string {
  if (mins >= 10080) return "7d 周配额";
  if (mins >= 1440) return `${Math.round(mins / 1440)}d 窗口`;
  if (mins >= 60) return `${Math.round(mins / 60)}h 窗口`;
  return `${mins}m 窗口`;
}

export function fmtClock(tsOrMs: string | number): string {
  const d =
    typeof tsOrMs === "number"
      ? new Date(tsOrMs)
      : tsOrMs
        ? new Date(tsOrMs)
        : null;
  if (!d || Number.isNaN(d.getTime())) return "--:--:--";
  return d.toLocaleTimeString("zh-CN", {
    hour12: false,
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

export function shortCwd(cwd: string): string {
  if (!cwd) return "Workspace";
  const parts = cwd.replace(/\\/g, "/").split("/").filter(Boolean);
  return parts[parts.length - 1] || cwd;
}

export function shortModel(model: string): string {
  return model
    .replace("gemini-4-", "g4-")
    .replace("claude-opus-", "opus-")
    .replace("claude-sonnet-", "sonnet-")
    .replace("deepseek-", "ds-");
}

export function harnessMeta(h: HarnessKind): {
  label: string;
  badgeClass: string;
  dotClass: string;
} {
  switch (h) {
    case "AGY":
      return {
        label: "Antigravity",
        badgeClass:
          "bg-violet-500/15 text-violet-300 border border-violet-500/30",
        dotClass: "bg-violet-400",
      };
    case "CDX":
      return {
        label: "Codex",
        badgeClass:
          "bg-emerald-500/15 text-emerald-300 border border-emerald-500/30",
        dotClass: "bg-emerald-400",
      };
    case "DSH":
      return {
        label: "DSH",
        badgeClass: "bg-sky-500/15 text-sky-300 border border-sky-500/30",
        dotClass: "bg-sky-400",
      };
    case "CLC":
      return {
        label: "Claude Code",
        badgeClass:
          "bg-orange-500/15 text-orange-300 border border-orange-500/30",
        dotClass: "bg-orange-400",
      };
    case "GEM":
      return {
        label: "Gemini CLI",
        badgeClass: "bg-teal-500/15 text-teal-300 border border-teal-500/30",
        dotClass: "bg-teal-400",
      };
    case "PRX":
      return {
        label: "Proxy",
        badgeClass:
          "bg-amber-500/15 text-amber-300 border border-amber-500/30",
        dotClass: "bg-amber-400",
      };
  }
}

export function categoryMeta(cat: BlockCategory): {
  label: string;
  color: string;
  bgClass: string;
  textClass: string;
} {
  switch (cat) {
    case "system_base":
      return {
        label: "系统底座",
        color: "#6366f1",
        bgClass: "bg-indigo-500",
        textClass: "text-indigo-300",
      };
    case "tools":
      return {
        label: "工具定义",
        color: "#06b6d4",
        bgClass: "bg-cyan-500",
        textClass: "text-cyan-300",
      };
    case "tool_results":
      return {
        label: "工具输出",
        color: "#10b981",
        bgClass: "bg-emerald-500",
        textClass: "text-emerald-300",
      };
    case "messages":
      return {
        label: "对话消息",
        color: "#f59e0b",
        bgClass: "bg-amber-500",
        textClass: "text-amber-300",
      };
    case "thinking":
      return {
        label: "思考",
        color: "#a855f7",
        bgClass: "bg-purple-500",
        textClass: "text-purple-300",
      };
  }
}
