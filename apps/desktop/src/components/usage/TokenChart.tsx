import { useState } from "react";
import { Area, CartesianGrid, ComposedChart, Line, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import type { SeriesPoint } from "@/lib/types";
import { fmtCompact, fmtInt, fmtUsd } from "@/lib/format";
import { cn } from "@/lib/utils";
import { bucketLabel, CACHE_COLOR } from "@/components/overview/shared";

type Key = "input_tokens" | "cached_tokens" | "output_tokens" | "cost_usd";
export const TOKEN_SERIES: { key: Key; label: string; color: string }[] = [
  { key: "input_tokens", label: "Input", color: "var(--c-accent)" },
  { key: "cached_tokens", label: "Cached", color: CACHE_COLOR },
  { key: "output_tokens", label: "Output", color: "var(--c-series-2)" },
  { key: "cost_usd", label: "Cost", color: "var(--c-warn)" },
];

interface TipProps {
  active?: boolean;
  payload?: { payload: SeriesPoint }[];
  bucket?: "hour" | "day";
  hidden: Set<Key>;
}
function Tip({ active, payload, bucket, hidden }: TipProps) {
  if (!active || !payload?.length) return null;
  const p = payload[0].payload;
  const total = p.input_tokens + p.cached_tokens + p.output_tokens;
  return (
    <div className="min-w-[210px] rounded-lg bg-elevated px-3 py-2.5 text-[12px] shadow-pop">
      <p className="mb-1.5 flex justify-between gap-3 font-medium text-fg">
        {bucketLabel(p.ts_ms, bucket, true)}
        <span className="font-normal text-faint tabular">{fmtInt(p.requests)} req</span>
      </p>
      {TOKEN_SERIES.filter((s) => !hidden.has(s.key)).map((s) => (
        <div key={s.key} className="flex items-center justify-between gap-4 py-0.5">
          <span className="flex items-center gap-2 text-muted">
            <span className={cn("rounded-full", s.key === "cost_usd" ? "h-0.5 w-3" : "size-2 rounded-[3px]")} style={{ background: s.color }} />
            {s.label}
          </span>
          <span className="font-medium text-fg tabular">{s.key === "cost_usd" ? fmtUsd(p.cost_usd) : fmtCompact(p[s.key])}</span>
        </div>
      ))}
      <div className="mt-1.5 flex justify-between gap-3 border-t border-line pt-1.5 text-faint">
        <span>{fmtCompact(total)} tokens</span>
        {p.errors > 0 && <span className="text-bad">{p.errors} errors</span>}
      </div>
    </div>
  );
}

/** Stacked token area (input / cached / output) with a cost line on the right axis. */
export function TokenChart({ data, bucket, height = 300 }: { data: SeriesPoint[]; bucket?: "hour" | "day"; height?: number }) {
  const [hidden, setHidden] = useState<Set<Key>>(new Set());
  const toggle = (k: Key) =>
    setHidden((h) => {
      const n = new Set(h);
      if (n.has(k)) n.delete(k);
      else n.add(k);
      return n;
    });
  const empty = data.every((p) => p.requests === 0);
  return (
    <div>
      <div className="flex flex-wrap items-center gap-1 px-5 pt-3" role="group" aria-label="Series">
        {TOKEN_SERIES.map((s) => {
          const off = hidden.has(s.key);
          const sum = data.reduce((a, p) => a + (p[s.key] as number), 0);
          return (
            <button
              key={s.key}
              type="button"
              aria-pressed={!off}
              onClick={() => toggle(s.key)}
              className={cn(
                "flex h-7 items-center gap-2 rounded-md px-2 text-[12px] transition-colors hover:bg-surface-2",
                off ? "text-faint" : "text-muted",
              )}
            >
              <span
                className={cn(s.key === "cost_usd" ? "h-0.5 w-3 rounded-full" : "size-2.5 rounded-[3px]", off && "opacity-30")}
                style={{ background: s.color }}
              />
              {s.label}
              <span className={cn("font-medium tabular", off ? "text-faint line-through" : "text-fg")}>
                {s.key === "cost_usd" ? fmtUsd(sum) : fmtCompact(sum)}
              </span>
            </button>
          );
        })}
      </div>
      <div style={{ height }} className="relative w-full px-3 pt-2 pb-3" role="img" aria-label="Tokens and cost over time">
        {empty && (
          <div className="absolute inset-0 z-10 grid place-items-center">
            <p className="rounded-lg border border-line bg-surface px-3 py-1.5 text-[12px] text-faint">No traffic in this range.</p>
          </div>
        )}
        <ResponsiveContainer width="100%" height="100%">
          <ComposedChart data={data} margin={{ top: 8, right: 4, bottom: 0, left: 0 }}>
            <defs>
              {TOKEN_SERIES.slice(0, 3).map((s) => (
                <linearGradient key={s.key} id={`tk-${s.key}`} x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0%" stopColor={s.color} stopOpacity={0.42} />
                  <stop offset="100%" stopColor={s.color} stopOpacity={0.08} />
                </linearGradient>
              ))}
            </defs>
            <CartesianGrid vertical={false} stroke="var(--c-line)" />
            <XAxis
              dataKey="ts_ms"
              tickFormatter={(t: number) => bucketLabel(t, bucket)}
              tickLine={false}
              axisLine={false}
              tick={{ fill: "var(--c-faint)", fontSize: 11 }}
              minTickGap={28}
              dy={6}
            />
            <YAxis
              yAxisId="tok"
              tickFormatter={(v: number) => fmtCompact(v)}
              tickLine={false}
              axisLine={false}
              tick={{ fill: "var(--c-faint)", fontSize: 11 }}
              width={44}
            />
            <YAxis
              yAxisId="usd"
              orientation="right"
              hide={hidden.has("cost_usd")}
              tickFormatter={(v: number) => `$${v >= 100 ? Math.round(v) : +v.toFixed(2)}`}
              tickLine={false}
              axisLine={false}
              tick={{ fill: "var(--c-faint)", fontSize: 11 }}
              width={48}
            />
            <Tooltip content={<Tip bucket={bucket} hidden={hidden} />} cursor={{ stroke: "var(--c-line-strong)", strokeWidth: 1 }} />
            {TOKEN_SERIES.slice(0, 3).map((s) =>
              hidden.has(s.key) ? null : (
                <Area
                  key={s.key}
                  yAxisId="tok"
                  type="monotone"
                  dataKey={s.key}
                  stackId="tokens"
                  stroke={s.color}
                  strokeWidth={1.25}
                  fill={`url(#tk-${s.key})`}
                  animationDuration={450}
                  activeDot={false}
                />
              ),
            )}
            {!hidden.has("cost_usd") && (
              <Line
                yAxisId="usd"
                type="monotone"
                dataKey="cost_usd"
                stroke="var(--c-warn)"
                strokeWidth={2}
                strokeDasharray="5 4"
                dot={false}
                animationDuration={450}
                activeDot={{ r: 3.5, strokeWidth: 2, stroke: "var(--c-surface)" }}
              />
            )}
          </ComposedChart>
        </ResponsiveContainer>
      </div>
    </div>
  );
}
