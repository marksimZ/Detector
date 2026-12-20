import React, { useState } from "react";
import { fmtClock, fmtSignedTokens, fmtTokens } from "../../lib/format";
import type { TurnStep } from "../../types/telemetry";

interface WaterlineChartTabProps {
  steps: TurnStep[];
  contextWindow: number;
  warnPct: number;
  critPct: number;
}

export const WaterlineChartTab: React.FC<WaterlineChartTabProps> = ({
  steps,
  contextWindow,
  warnPct,
  critPct,
}) => {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const validSteps = steps.filter((s) => s.surface_tokens > 0 || s.is_compaction);

  const w = 820;
  const h = 280;
  const padL = 58;
  const padR = 24;
  const padT = 22;
  const padB = 34;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;

  const maxData = Math.max(1, ...validSteps.map((s) => s.surface_tokens));
  const yMax = Math.max(contextWindow, maxData);

  const getX = (i: number) =>
    validSteps.length <= 1
      ? padL + plotW / 2
      : padL + (i / (validSteps.length - 1)) * plotW;
  const getY = (val: number) => padT + plotH - (val / yMax) * plotH;

  const points = validSteps.map((s, i) => `${getX(i)},${getY(s.surface_tokens)}`).join(" ");
  const areaPoints =
    validSteps.length > 0
      ? `${getX(0)},${padT + plotH} ${points} ${getX(validSteps.length - 1)},${padT + plotH}`
      : "";

  const warnY = getY((contextWindow * warnPct) / 100);
  const critY = getY((contextWindow * critPct) / 100);
  const hovered = hoverIdx !== null ? validSteps[hoverIdx] : null;

  return (
    <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4 space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-3">
          <h2 className="text-sm font-semibold text-zinc-100">水位曲线</h2>
          <div className="flex items-center gap-2.5 text-[10.5px] text-zinc-300">
            <span className="inline-flex items-center gap-1">
              <span className="h-2 w-2 rounded-full bg-amber-400" /> 切模
            </span>
            <span className="inline-flex items-center gap-1">
              <span className="h-2 w-2 rounded-full bg-cyan-400" /> 断崖
            </span>
            <span className="inline-flex items-center gap-1">
              <span className="h-2 w-2 rounded-full bg-purple-500" /> 压缩
            </span>
          </div>
        </div>
        {hovered && (
          <div className="rounded-lg border border-white/10 bg-[#0B0D14] px-3 py-1.5 text-xs font-mono tabular-nums">
            Step #{hovered.step_seq} · {hovered.routed_model} ·{" "}
            <span className="text-emerald-400">
              {fmtTokens(hovered.surface_tokens)}
            </span>{" "}
            <span className="text-zinc-400">
              (Δ{fmtSignedTokens(hovered.delta_surface_tokens)} · Hit {Math.round(hovered.cache_hit_pct)}%)
            </span>
            {hovered.is_cache_cliff && (
              <span className="ml-2 text-cyan-300">❄ Cache Cliff</span>
            )}
          </div>
        )}
      </div>

      {validSteps.length === 0 ? (
        <div className="py-16 text-center text-xs text-zinc-500">
          暂无足够的水位数据点绘制曲线
        </div>
      ) : (
        <div className="w-full overflow-x-auto">
          <svg viewBox={`0 0 ${w} ${h}`} className="w-full h-auto min-w-[600px]">
            <defs>
              <linearGradient id="waterFill" x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stopColor="#6366f1" stopOpacity="0.35" />
                <stop offset="100%" stopColor="#6366f1" stopOpacity="0.02" />
              </linearGradient>
            </defs>

            {[0, 0.25, 0.5, 0.75, 1].map((r) => {
              const val = yMax * r;
              const y = getY(val);
              return (
                <g key={r}>
                  <line
                    x1={padL}
                    x2={w - padR}
                    y1={y}
                    y2={y}
                    stroke="rgba(255,255,255,0.06)"
                  />
                  <text
                    x={padL - 8}
                    y={y + 3}
                    textAnchor="end"
                    fill="#71717a"
                    fontSize="10"
                    fontFamily="monospace"
                  >
                    {fmtTokens(val)}
                  </text>
                </g>
              );
            })}

            <line
              x1={padL}
              x2={w - padR}
              y1={warnY}
              y2={warnY}
              stroke="#f59e0b"
              strokeDasharray="4 4"
              strokeOpacity="0.55"
            />
            <text
              x={w - padR - 4}
              y={warnY - 4}
              textAnchor="end"
              fill="#fbbf24"
              fontSize="10"
            >
              Warn {warnPct}%
            </text>

            <line
              x1={padL}
              x2={w - padR}
              y1={critY}
              y2={critY}
              stroke="#ef4444"
              strokeDasharray="4 4"
              strokeOpacity="0.65"
            />
            <text
              x={w - padR - 4}
              y={critY - 4}
              textAnchor="end"
              fill="#f87171"
              fontSize="10"
            >
              Crit {critPct}%
            </text>

            <polygon points={areaPoints} fill="url(#waterFill)" />
            <polyline
              fill="none"
              stroke="#818cf8"
              strokeWidth="2"
              points={points}
            />

            {validSteps.map((s, i) => {
              const cx = getX(i);
              const cy = getY(s.surface_tokens);
              const r =
                s.is_cache_cliff || s.is_model_switch || hoverIdx === i ? 5 : 3;
              const fill = s.is_compaction
                ? "#a855f7"
                : s.is_cache_cliff
                  ? "#22d3ee"
                  : s.is_model_switch
                    ? "#fbbf24"
                    : "#818cf8";
              return (
                <g key={`${s.step_seq}-${i}`}>
                  {s.is_compaction && (
                    <line
                      x1={cx}
                      x2={cx}
                      y1={padT}
                      y2={padT + plotH}
                      stroke="#a855f7"
                      strokeDasharray="3 3"
                      strokeWidth="1.5"
                    />
                  )}
                  <circle
                    cx={cx}
                    cy={cy}
                    r={r}
                    fill={fill}
                    stroke="#090A0F"
                    strokeWidth="1.5"
                    className="cursor-pointer"
                    onMouseEnter={() => setHoverIdx(i)}
                    onMouseLeave={() => setHoverIdx(null)}
                  />
                </g>
              );
            })}

            <text x={padL} y={h - 10} fill="#71717a" fontSize="10" fontFamily="monospace">
              #{validSteps[0].step_seq} ({fmtClock(validSteps[0].timestamp)})
            </text>
            <text
              x={w - padR}
              y={h - 10}
              textAnchor="end"
              fill="#71717a"
              fontSize="10"
              fontFamily="monospace"
            >
              #{validSteps[validSteps.length - 1].step_seq} (
              {fmtClock(validSteps[validSteps.length - 1].timestamp)})
            </text>
          </svg>
        </div>
      )}
    </div>
  );
};
