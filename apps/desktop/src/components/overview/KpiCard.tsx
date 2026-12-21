import type { ReactNode } from "react";
import { Card, Skeleton } from "@/components/ui/primitives";
import { cn } from "@/lib/utils";
import { AreaSpark } from "./shared";

/** KPI tile: label, big value, one-line context and a full-width sparkline. */
export function KpiCard({
  label,
  icon,
  value,
  unit,
  sub,
  spark,
  color = "var(--c-accent)",
  loading,
  tone,
  highlight,
}: {
  label: string;
  icon: ReactNode;
  value: string;
  /** Small suffix after the value (e.g. "tok"). */
  unit?: string;
  sub?: ReactNode;
  spark?: number[];
  color?: string;
  loading?: boolean;
  tone?: "good";
  /** Accent wash for the headline metric. */
  highlight?: boolean;
}) {
  return (
    <Card
      className={cn(
        "group relative flex min-w-0 flex-col overflow-hidden pt-3.5",
        highlight && "bg-[radial-gradient(120%_100%_at_100%_0%,var(--c-accent-soft),transparent_60%)]",
      )}
    >
      <div className="flex items-center gap-2 px-4 text-[12px] text-muted">
        <span
          className="grid size-5 place-items-center rounded-md [&_svg]:size-3"
          style={{ background: `color-mix(in oklab, ${color} 16%, transparent)`, color }}
          aria-hidden
        >
          {icon}
        </span>
        <span className="truncate">{label}</span>
      </div>
      {loading ? (
        <div className="px-4 pb-4">
          <Skeleton className="mt-3 h-7 w-24" />
          <Skeleton className="mt-2 h-3.5 w-32" />
          <Skeleton className="mt-4 h-8 w-full" />
        </div>
      ) : (
        <>
          <div className="mt-2 flex items-baseline gap-1 px-4">
            <span
              className={cn(
                "text-[25px] leading-none font-semibold tracking-[-0.025em] text-fg tabular",
                tone === "good" && "text-good",
              )}
            >
              {value}
            </span>
            {unit && <span className="text-[12px] font-medium text-faint">{unit}</span>}
          </div>
          <div className="mt-1.5 min-h-[18px] truncate px-4 text-[11.5px] text-faint">{sub}</div>
          <AreaSpark values={spark ?? []} color={color} height={38} className="mt-auto -mb-px pt-2" />
        </>
      )}
    </Card>
  );
}
