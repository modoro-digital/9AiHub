import { Area, AreaChart, CartesianGrid, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import type { DailyPoint } from "@/lib/types";
import { fmtCompact, fmtUsd } from "@/lib/format";

function dayLabel(d: string) {
  const dt = new Date(`${d}T00:00:00`);
  return dt.toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

interface TipProps {
  active?: boolean;
  label?: string;
  payload?: { payload: DailyPoint }[];
}
function Tip({ active, payload, label }: TipProps) {
  if (!active || !payload?.length) return null;
  const p = payload[0].payload;
  return (
    <div className="min-w-[180px] rounded-lg bg-elevated px-3 py-2.5 text-[12px] shadow-pop">
      <p className="mb-1.5 font-medium text-fg">{label ? dayLabel(label) : ""}</p>
      <Row color="var(--c-series-2)" label="Saved" value={fmtUsd(p.saved_usd)} />
      <Row color="var(--c-series-1)" label="Spent" value={fmtUsd(p.cost_usd)} />
      <div className="mt-1.5 flex justify-between border-t border-line pt-1.5 text-faint">
        <span>{fmtCompact(p.requests)} requests</span>
        <span>{fmtCompact(p.saved_tokens)} tok saved</span>
      </div>
    </div>
  );
}
function Row({ color, label, value }: { color: string; label: string; value: string }) {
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

/** Saved vs. spent per day (USD, single axis). */
export function SavingsChart({ data, height = 240 }: { data: DailyPoint[]; height?: number }) {
  const empty = data.every((p) => p.cost_usd === 0 && p.saved_usd === 0);
  return (
    <div style={{ height }} className="relative w-full" role="img" aria-label="Daily dollars saved versus spent">
      {empty && (
        <div className="absolute inset-0 z-10 grid place-items-center">
          <p className="rounded-lg border border-line bg-surface px-3 py-1.5 text-[12px] text-faint">
            No traffic yet. Savings and spend appear after your first request.
          </p>
        </div>
      )}
      <ResponsiveContainer width="100%" height="100%">
        <AreaChart data={data} margin={{ top: 8, right: 8, bottom: 0, left: 0 }}>
          <defs>
            <linearGradient id="gSaved" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="var(--c-series-2)" stopOpacity={0.28} />
              <stop offset="100%" stopColor="var(--c-series-2)" stopOpacity={0} />
            </linearGradient>
            <linearGradient id="gSpent" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="var(--c-series-1)" stopOpacity={0.18} />
              <stop offset="100%" stopColor="var(--c-series-1)" stopOpacity={0} />
            </linearGradient>
          </defs>
          <CartesianGrid vertical={false} stroke="var(--c-line)" strokeDasharray="0" />
          <XAxis
            dataKey="date"
            tickFormatter={dayLabel}
            tickLine={false}
            axisLine={false}
            tick={{ fill: "var(--c-faint)", fontSize: 11 }}
            minTickGap={24}
            dy={6}
          />
          <YAxis
            tickFormatter={(v: number) => `$${v}`}
            tickLine={false}
            axisLine={false}
            tick={{ fill: "var(--c-faint)", fontSize: 11 }}
            width={44}
          />
          <Tooltip content={<Tip />} cursor={{ stroke: "var(--c-line-strong)", strokeWidth: 1 }} />
          <Area
            type="monotone"
            dataKey="cost_usd"
            name="Spent"
            stroke="var(--c-series-1)"
            strokeWidth={2}
            fill="url(#gSpent)"
            animationDuration={500}
            activeDot={{ r: 4, strokeWidth: 2, stroke: "var(--c-surface)" }}
          />
          <Area
            type="monotone"
            dataKey="saved_usd"
            name="Saved"
            stroke="var(--c-series-2)"
            strokeWidth={2}
            fill="url(#gSaved)"
            animationDuration={500}
            activeDot={{ r: 4, strokeWidth: 2, stroke: "var(--c-surface)" }}
          />
        </AreaChart>
      </ResponsiveContainer>
    </div>
  );
}

/** Tiny inline sparkline (no axes, no hover) for KPI cards. */
export function Sparkline({ values, color = "var(--c-accent)" }: { values: number[]; color?: string }) {
  if (values.length < 2) return null;
  const w = 96;
  const h = 28;
  const max = Math.max(...values, 1);
  const min = Math.min(...values, 0);
  const pts = values.map((v, i) => [
    (i / (values.length - 1)) * w,
    h - 2 - ((v - min) / (max - min || 1)) * (h - 4),
  ]);
  const d = pts.map(([x, y], i) => `${i ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`).join(" ");
  return (
    <svg width={w} height={h} viewBox={`0 0 ${w} ${h}`} aria-hidden className="overflow-visible">
      <path d={`${d} L${w},${h} L0,${h} Z`} fill={color} opacity={0.08} />
      <path d={d} fill="none" stroke={color} strokeWidth={1.5} strokeLinejoin="round" strokeLinecap="round" />
      <circle cx={pts[pts.length - 1][0]} cy={pts[pts.length - 1][1]} r={2.25} fill={color} />
    </svg>
  );
}
