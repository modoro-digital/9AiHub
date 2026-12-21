import { Area, AreaChart, CartesianGrid, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import type { SeriesPoint } from "@/lib/types";
import { fmtCompact, fmtUsd } from "@/lib/format";
import { bucketLabel } from "./shared";

interface TipProps {
  active?: boolean;
  payload?: { payload: SeriesPoint }[];
  bucket?: "hour" | "day";
}
function Tip({ active, payload, bucket }: TipProps) {
  if (!active || !payload?.length) return null;
  const p = payload[0].payload;
  return (
    <div className="min-w-[190px] rounded-lg bg-elevated px-3 py-2.5 text-[12px] shadow-pop">
      <p className="mb-1.5 font-medium text-fg">{bucketLabel(p.ts_ms, bucket, true)}</p>
      <Line color="var(--c-good)" label="Saved" value={fmtUsd(p.saved_usd)} />
      <Line color="var(--c-series-1)" label="Spent" value={fmtUsd(p.cost_usd)} />
      <div className="mt-1.5 flex justify-between gap-3 border-t border-line pt-1.5 text-faint">
        <span>{fmtCompact(p.requests)} requests</span>
        <span>{fmtCompact(p.saved_tokens)} tok squeezed</span>
      </div>
    </div>
  );
}
function Line({ color, label, value }: { color: string; label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-4 py-0.5">
      <span className="flex items-center gap-2 text-muted">
        <span className="h-0.5 w-3 rounded-full" style={{ background: color }} />
        {label}
      </span>
      <span className="font-medium text-fg tabular">{value}</span>
    </div>
  );
}

/** Saved vs. spent per bucket (USD). */
export function SavingsTimeline({ data, bucket, height = 220 }: { data: SeriesPoint[]; bucket?: "hour" | "day"; height?: number }) {
  const empty = data.every((p) => p.cost_usd === 0 && p.saved_usd === 0);
  return (
    <div style={{ height }} className="relative w-full" role="img" aria-label="Dollars saved versus spent over time">
      {empty && (
        <div className="absolute inset-0 z-10 grid place-items-center">
          <p className="rounded-lg border border-line bg-surface px-3 py-1.5 text-[12px] text-faint">
            No traffic in this range yet.
          </p>
        </div>
      )}
      <ResponsiveContainer width="100%" height="100%">
        <AreaChart data={data} margin={{ top: 8, right: 8, bottom: 0, left: 0 }}>
          <defs>
            <linearGradient id="ovSaved" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="var(--c-good)" stopOpacity={0.26} />
              <stop offset="100%" stopColor="var(--c-good)" stopOpacity={0} />
            </linearGradient>
            <linearGradient id="ovSpent" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="var(--c-series-1)" stopOpacity={0.16} />
              <stop offset="100%" stopColor="var(--c-series-1)" stopOpacity={0} />
            </linearGradient>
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
            tickFormatter={(v: number) => `$${v >= 100 ? Math.round(v) : +v.toFixed(2)}`}
            tickLine={false}
            axisLine={false}
            tick={{ fill: "var(--c-faint)", fontSize: 11 }}
            width={46}
          />
          <Tooltip content={<Tip bucket={bucket} />} cursor={{ stroke: "var(--c-line-strong)", strokeWidth: 1 }} />
          <Area
            type="monotone"
            dataKey="cost_usd"
            stroke="var(--c-series-1)"
            strokeWidth={1.75}
            fill="url(#ovSpent)"
            animationDuration={500}
            activeDot={{ r: 3.5, strokeWidth: 2, stroke: "var(--c-surface)" }}
          />
          <Area
            type="monotone"
            dataKey="saved_usd"
            stroke="var(--c-good)"
            strokeWidth={1.75}
            fill="url(#ovSaved)"
            animationDuration={500}
            activeDot={{ r: 3.5, strokeWidth: 2, stroke: "var(--c-surface)" }}
          />
        </AreaChart>
      </ResponsiveContainer>
    </div>
  );
}
