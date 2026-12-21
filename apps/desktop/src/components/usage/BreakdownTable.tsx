import { useMemo, useState } from "react";
import { ArrowDown, ArrowUp } from "lucide-react";
import type { BreakdownRow, Dimension } from "@/lib/types";
import { fmtCompact, fmtInt, fmtMs, fmtUsd } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Skeleton } from "@/components/ui/primitives";
import { KeyLogo, pctText, ShareBar, toolName, useProviderNames } from "@/components/overview/shared";

type SortKey = "key" | "requests" | "input" | "cached" | "output" | "cost_usd" | "saved_usd" | "p50_ms" | "errors";

const COLS: { key: SortKey; label: string; title?: string; align?: "left" }[] = [
  { key: "key", label: "Name", align: "left" },
  { key: "requests", label: "Requests" },
  { key: "input", label: "Input" },
  { key: "cached", label: "Cached" },
  { key: "output", label: "Output" },
  { key: "cost_usd", label: "Cost" },
  { key: "saved_usd", label: "Saved", title: "Squeeze + cheaper fallbacks vs. a direct baseline" },
  { key: "p50_ms", label: "p50", title: "Median latency of successful requests" },
  { key: "errors", label: "Errors" },
];

export function useRowLabel(by: Dimension): (r: BreakdownRow) => string {
  const names = useProviderNames();
  return (r) => {
    if (by === "provider") return names(r.key);
    if (by === "client") return toolName(r.key);
    if (by === "profile") return r.key === "direct" ? "Direct model" : `hub/${r.key}`;
    return r.key;
  };
}

export function BreakdownTable({ rows, by, loading }: { rows: BreakdownRow[]; by: Dimension; loading?: boolean }) {
  const [sort, setSort] = useState<{ key: SortKey; dir: 1 | -1 }>({ key: "requests", dir: -1 });
  const label = useRowLabel(by);
  const names = useProviderNames();
  const total = rows.reduce((a, r) => a + r.requests, 0);
  const sorted = useMemo(() => {
    const out = [...rows];
    out.sort((a, b) => {
      const k = sort.key;
      const va = k === "key" ? label(a).toLowerCase() : (a[k] ?? -1);
      const vb = k === "key" ? label(b).toLowerCase() : (b[k] ?? -1);
      const c = va < vb ? -1 : va > vb ? 1 : 0;
      return c * sort.dir || b.requests - a.requests;
    });
    return out;
    // `label` changes identity each render; it only depends on `by` and the provider list.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rows, sort, by]);

  const onSort = (key: SortKey) =>
    setSort((s) => (s.key === key ? { key, dir: s.dir === 1 ? -1 : 1 } : { key, dir: key === "key" ? 1 : -1 }));

  if (loading)
    return (
      <div className="space-y-2 p-4">
        {[0, 1, 2, 3, 4].map((i) => (
          <Skeleton key={i} className="h-10" />
        ))}
      </div>
    );
  if (!rows.length) return <p className="px-5 py-12 text-center text-[12.5px] text-faint">No requests in this range.</p>;

  return (
    <div className="overflow-x-auto">
      <table className="w-full min-w-[860px] border-collapse text-[12.5px]">
        <thead>
          <tr className="border-b border-line text-[11.5px] text-faint">
            {COLS.map((c) => {
              const active = sort.key === c.key;
              return (
                <th
                  key={c.key}
                  scope="col"
                  aria-sort={active ? (sort.dir === 1 ? "ascending" : "descending") : "none"}
                  className={cn("px-3 py-2 font-medium whitespace-nowrap first:pl-5 last:pr-5", c.align === "left" ? "text-left" : "text-right")}
                  title={c.title}
                >
                  <button
                    type="button"
                    onClick={() => onSort(c.key)}
                    className={cn(
                      "inline-flex items-center gap-1 rounded transition-colors hover:text-fg",
                      active && "text-fg",
                      c.align !== "left" && "flex-row-reverse",
                    )}
                  >
                    {c.label}
                    <span className={cn("[&_svg]:size-3", !active && "opacity-0")} aria-hidden>
                      {sort.dir === 1 ? <ArrowUp /> : <ArrowDown />}
                    </span>
                  </button>
                </th>
              );
            })}
          </tr>
        </thead>
        <tbody>
          {sorted.map((r) => {
            const share = total ? r.requests / total : 0;
            const errRate = r.requests ? r.errors / r.requests : 0;
            return (
              <tr key={`${r.key}|${r.provider ?? ""}`} className="border-b border-line/60 transition-colors last:border-0 hover:bg-surface-2/40">
                <td className="py-2.5 pr-3 pl-5">
                  <div className="flex min-w-[220px] items-center gap-2.5">
                    <KeyLogo kind={by} id={r.key} provider={r.provider} size={22} />
                    <div className="min-w-0 flex-1">
                      <p className={cn("truncate text-fg", by === "model" && "font-mono text-[12px]")}>{label(r)}</p>
                      <div className="mt-1 flex items-center gap-2">
                        <ShareBar value={share} className="w-24" />
                        <span className="text-[11px] text-faint tabular">
                          {pctText(share, 1)}
                          {by === "model" && r.provider ? ` · ${names(r.provider)}` : ""}
                        </span>
                      </div>
                    </div>
                  </div>
                </td>
                <Num v={fmtInt(r.requests)} strong />
                <Num v={fmtCompact(r.input)} />
                <Num v={fmtCompact(r.cached)} />
                <Num v={fmtCompact(r.output)} />
                <Num v={fmtUsd(r.cost_usd)} strong />
                <Num v={r.saved_usd > 0 ? fmtUsd(r.saved_usd) : "–"} className={r.saved_usd > 0 ? "text-good" : undefined} />
                <Num v={r.p50_ms != null ? fmtMs(r.p50_ms) : "–"} />
                <td className="py-2.5 pr-5 pl-3 text-right whitespace-nowrap tabular">
                  {r.errors ? (
                    <span className={cn(errRate > 0.05 ? "text-bad" : "text-muted")}>
                      {fmtInt(r.errors)} <span className="text-[11px] text-faint">({pctText(errRate)})</span>
                    </span>
                  ) : (
                    <span className="text-faint">0</span>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

function Num({ v, strong, className }: { v: string; strong?: boolean; className?: string }) {
  return (
    <td className={cn("px-3 py-2.5 text-right whitespace-nowrap tabular", strong ? "text-fg" : "text-muted", className)}>{v}</td>
  );
}
