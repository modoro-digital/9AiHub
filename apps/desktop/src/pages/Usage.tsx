import { useMemo, useState, type ReactNode } from "react";
import { Download, FileDown } from "lucide-react";
import { useBreakdown, useStats, useUsageByKey } from "@/lib/queries";
import { useRole } from "@/lib/session";
import type { BreakdownRow, Dimension, Range, SeriesPoint } from "@/lib/types";
import { fmtCompact, fmtInt, fmtMs, fmtUsd } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Button, Card, CardHeader, ErrorState, PageHeader, Segmented, Skeleton } from "@/components/ui/primitives";
import { bucketLabel, CACHE_COLOR, pctText, RANGE_OPTIONS, rangeLong } from "@/components/overview/shared";
import { TokenChart } from "@/components/usage/TokenChart";
import { BreakdownTable, useRowLabel } from "@/components/usage/BreakdownTable";
import { downloadCsv, toCsv } from "@/components/usage/csv";

const DIMENSIONS: { value: Dimension; label: string }[] = [
  { value: "provider", label: "Provider" },
  { value: "model", label: "Model" },
  { value: "client", label: "Tool" },
  { value: "profile", label: "Profile" },
];

function stamp(): string {
  const d = new Date();
  return `${d.getFullYear()}${String(d.getMonth() + 1).padStart(2, "0")}${String(d.getDate()).padStart(2, "0")}`;
}

export function UsagePage() {
  const [range, setRange] = useState<Range>("7d");
  const [by, setBy] = useState<Dimension>("provider");
  const stats = useStats(range);
  const breakdown = useBreakdown(range, by);
  const rowLabel = useRowLabel(by);
  const role = useRole();

  const s = stats.data?.stats;
  const timeline: SeriesPoint[] = useMemo(() => stats.data?.timeline ?? [], [stats.data]);
  const bucket = stats.data?.bucket ?? "day";
  const rows: BreakdownRow[] = breakdown.data?.rows ?? [];
  const span = timeline.length
    ? `${bucketLabel(timeline[0].ts_ms, bucket, true)} – ${bucketLabel(timeline[timeline.length - 1].ts_ms, bucket, true)}`
    : "";

  const exportBreakdown = () => {
    const csv = toCsv(rows, [
      { header: by, value: (r) => r.key },
      { header: "name", value: (r) => rowLabel(r) },
      ...(by === "model" ? [{ header: "provider", value: (r: BreakdownRow) => r.provider ?? "" }] : []),
      { header: "requests", value: (r) => r.requests },
      { header: "errors", value: (r) => r.errors },
      { header: "fallbacks", value: (r) => r.fallbacks },
      { header: "input_tokens", value: (r) => r.input },
      { header: "cached_tokens", value: (r) => r.cached },
      { header: "output_tokens", value: (r) => r.output },
      { header: "cost_usd", value: (r) => r.cost_usd },
      { header: "saved_tokens", value: (r) => r.saved_tokens },
      { header: "saved_usd", value: (r) => r.saved_usd },
      { header: "p50_ms", value: (r) => r.p50_ms },
    ]);
    downloadCsv(`9aihub-usage-${by}-${range}-${stamp()}.csv`, csv);
  };
  const exportTimeline = () => {
    const csv = toCsv(timeline, [
      { header: bucket === "hour" ? "hour_start" : "day_start", value: (p) => new Date(p.ts_ms).toISOString() },
      { header: "requests", value: (p) => p.requests },
      { header: "errors", value: (p) => p.errors },
      { header: "input_tokens", value: (p) => p.input_tokens },
      { header: "cached_tokens", value: (p) => p.cached_tokens },
      { header: "output_tokens", value: (p) => p.output_tokens },
      { header: "cost_usd", value: (p) => p.cost_usd },
      { header: "saved_tokens", value: (p) => p.saved_tokens },
      { header: "saved_usd", value: (p) => p.saved_usd },
    ]);
    downloadCsv(`9aihub-usage-timeline-${range}-${stamp()}.csv`, csv);
  };

  const cached = s?.cached_tokens ?? 0;
  const loading = stats.isLoading;

  return (
    <>
      <PageHeader
        title="Usage"
        description="Tokens, spend and savings over time, by provider, model, tool and profile."
        actions={
          <Button size="sm" variant="outline" onClick={exportBreakdown} disabled={!rows.length}>
            <Download /> Export CSV
          </Button>
        }
      />

      <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
        <Segmented label="Range" value={range} onChange={setRange} options={RANGE_OPTIONS} />
        <span className="text-[12px] text-faint tabular">{span}</span>
      </div>

      {stats.isError ? (
        <ErrorState error={stats.error} onRetry={() => stats.refetch()} className="mb-3" />
      ) : (
        <Card className="grid grid-cols-2 divide-line overflow-hidden md:grid-cols-3 xl:grid-cols-6 xl:divide-x">
          <Stat loading={loading} label="Requests" value={s ? fmtInt(s.requests) : ""} sub={s?.requests ? `${pctText(s.error_rate)} errors · ${pctText(s.fallback_rate)} fallback` : "–"} />
          <Stat loading={loading} dot="var(--c-accent)" label="Input tokens" value={s ? fmtCompact(s.input_tokens) : ""} sub={s?.requests ? `${fmtCompact(s.input_tokens / s.requests)} / request` : "–"} />
          <Stat
            loading={loading}
            dot={CACHE_COLOR}
            label="Cached tokens"
            value={s ? fmtCompact(cached) : ""}
            sub={s ? `${fmtCompact(s.cache_read_tokens ?? 0)} read · ${fmtCompact(s.cache_write_tokens ?? 0)} write` : "–"}
          />
          <Stat loading={loading} dot="var(--c-series-2)" label="Output tokens" value={s ? fmtCompact(s.output_tokens) : ""} sub={s?.p50_latency_ms ? `${fmtMs(s.p50_latency_ms)} p50 · ${fmtMs(s.p95_latency_ms ?? 0)} p95` : "–"} />
          <Stat loading={loading} dot="var(--c-warn)" label="Spent" value={s ? fmtUsd(s.cost_usd) : ""} sub={s?.requests ? `${fmtUsd(s.cost_usd / s.requests, { precise: true })} / request` : "–"} />
          <Stat
            loading={loading}
            dot="var(--c-good)"
            label="Saved"
            value={s ? fmtUsd(s.saved_usd) : ""}
            valueClass={s && s.saved_usd > 0 ? "text-good" : undefined}
            sub={s ? `${fmtCompact(s.saved_tokens)} tokens squeezed` : "–"}
          />
        </Card>
      )}

      <Card className="mt-3">
        <CardHeader
          title="Tokens & cost"
          description={`${bucket === "hour" ? "Hourly" : "Daily"} for ${rangeLong(range)}. Click a series to hide it.`}
          actions={
            <Button size="sm" variant="ghost" onClick={exportTimeline} disabled={!timeline.length} aria-label="Export timeline as CSV">
              <FileDown /> CSV
            </Button>
          }
        />
        {loading ? <Skeleton className="m-5 h-[300px]" /> : <TokenChart data={timeline} bucket={bucket} height={300} />}
      </Card>

      {role === "admin" && <KeyUsageCard range={range} />}

      <Card className="mt-3 overflow-hidden">
        <CardHeader
          title="Breakdown"
          description={`${rows.length} ${by === "client" ? "tools" : `${by}s`} · ${rangeLong(range)}`}
          actions={<Segmented label="Group by" value={by} onChange={setBy} options={DIMENSIONS} />}
        />
        <div className={cn("mt-3 border-t border-line", breakdown.isFetching && !breakdown.isLoading && "opacity-80")}>
          {breakdown.isError ? (
            <ErrorState error={breakdown.error} onRetry={() => breakdown.refetch()} className="m-4" />
          ) : (
            <BreakdownTable rows={rows} by={by} loading={breakdown.isLoading} />
          )}
        </div>
      </Card>
    </>
  );
}

/** Usage per hub key (ADR-008); hidden until the first key exists. */
function KeyUsageCard({ range }: { range: Range }) {
  const q = useUsageByKey(range);
  const rows = q.data?.rows ?? [];
  if (!q.isSuccess || !rows.length) return null;
  const max = Math.max(1, ...rows.map((r) => r.usage.input_tokens + r.usage.output_tokens));
  return (
    <Card className="mt-3 overflow-hidden">
      <CardHeader title="By key" description={`Hub keys · ${rangeLong(range)}. Open a key on the Keys page for its requests.`} />
      <div className="mt-3 overflow-x-auto border-t border-line">
        <table className="w-full text-[12.5px]">
          <thead>
            <tr className="border-b border-line text-left text-[11px] text-faint">
              <th className="px-4 py-2 font-medium">Key</th>
              <th className="px-2 py-2 font-medium">User</th>
              <th className="w-[30%] px-2 py-2 font-medium">Tokens</th>
              <th className="px-2 py-2 text-right font-medium">Requests</th>
              <th className="px-4 py-2 text-right font-medium">Cost</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => {
              const t = r.usage.input_tokens + r.usage.output_tokens;
              return (
                <tr key={r.key_id} className={cn("border-b border-line/60 last:border-0", r.revoked && "text-faint")}>
                  <td className="px-4 py-2">
                    <span className="font-medium">{r.name}</span>{" "}
                    <code className="font-mono text-[11px] text-faint">{r.prefix}…</code>
                    {r.revoked && <span className="ml-1.5 text-[11px] text-bad">revoked</span>}
                  </td>
                  <td className="px-2 py-2 text-muted">{r.username ?? "owner"}</td>
                  <td className="px-2 py-2">
                    <div className="flex items-center gap-2">
                      <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-surface-2">
                        <div className="h-full rounded-full bg-accent/80" style={{ width: `${(t / max) * 100}%` }} />
                      </div>
                      <span className="w-14 text-right text-muted tabular">{fmtCompact(t)}</span>
                    </div>
                  </td>
                  <td className="px-2 py-2 text-right text-muted tabular">{fmtInt(r.usage.requests)}</td>
                  <td className="px-4 py-2 text-right tabular">{fmtUsd(r.usage.cost_usd)}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </Card>
  );
}

function Stat({
  label,
  value,
  sub,
  dot,
  loading,
  valueClass,
}: {
  label: string;
  value: string;
  sub: ReactNode;
  dot?: string;
  loading?: boolean;
  valueClass?: string;
}) {
  return (
    <div className="min-w-0 px-4 py-3.5">
      <p className="flex items-center gap-1.5 text-[11.5px] text-muted">
        {dot && <span className="size-2 rounded-[3px]" style={{ background: dot }} aria-hidden />}
        {label}
      </p>
      {loading ? (
        <>
          <Skeleton className="mt-2 h-6 w-20" />
          <Skeleton className="mt-1.5 h-3 w-24" />
        </>
      ) : (
        <>
          <p className={cn("mt-1 text-[20px] leading-tight font-semibold tracking-[-0.02em] text-fg tabular", valueClass)}>{value}</p>
          <p className="mt-0.5 truncate text-[11px] text-faint">{sub}</p>
        </>
      )}
    </div>
  );
}
