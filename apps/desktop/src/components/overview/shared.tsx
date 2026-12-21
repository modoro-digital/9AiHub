// Small building blocks shared by the Overview and Usage pages.
import { useId, useMemo } from "react";
import { clientIcon, monogram } from "@/lib/providerIcons";
import { clientLabel } from "@/lib/format";
import { useProviders } from "@/lib/queries";
import type { Range } from "@/lib/types";
import { cn } from "@/lib/utils";
import { ProviderLogo } from "@/components/common";

export const RANGE_OPTIONS: { value: Range; label: string; long: string }[] = [
  { value: "today", label: "Today", long: "today" },
  { value: "24h", label: "24h", long: "the last 24 hours" },
  { value: "7d", label: "7D", long: "the last 7 days" },
  { value: "30d", label: "30D", long: "the last 30 days" },
  { value: "90d", label: "90D", long: "the last 90 days" },
  { value: "all", label: "All", long: "all time" },
];
/** Series colour for prompt-cache tokens (not a theme token: same hue works on both themes). */
export const CACHE_COLOR = "oklch(0.7 0.12 215)";

export const rangeLong = (r: Range) => RANGE_OPTIONS.find((o) => o.value === r)?.long ?? r;

/** Display name for a client id from the analytics API ("unknown" = no User-Agent match). */
export function toolName(id: string): string {
  if (id === "unknown") return "Other tools";
  return clientLabel(id);
}

/** Provider id → display name, from the provider catalog when loaded. */
export function useProviderNames(): (id: string) => string {
  const providers = useProviders();
  return useMemo(() => {
    const m = new Map((providers.data ?? []).map((p) => [p.id, p.name]));
    return (id: string) => {
      if (id === "unrouted") return "Not routed";
      return m.get(id) ?? id.charAt(0).toUpperCase() + id.slice(1);
    };
  }, [providers.data]);
}

/** Logo for a coding tool (client id); monogram tile when we have no mark. */
export function ToolLogo({ id, size = 24, className }: { id: string; size?: number; className?: string }) {
  const svg = id === "unknown" ? null : clientIcon(id);
  const radius = Math.round(size * 0.28);
  if (!svg) {
    const { text, hue } = monogram(id, toolName(id));
    return (
      <span
        aria-hidden
        className={cn("grid shrink-0 place-items-center font-semibold tracking-tight text-white select-none", className)}
        style={{
          width: size,
          height: size,
          borderRadius: radius,
          fontSize: Math.max(9, Math.round(size * 0.36)),
          background:
            id === "unknown"
              ? "linear-gradient(150deg, oklch(0.55 0.01 270), oklch(0.42 0.01 270))"
              : `linear-gradient(150deg, oklch(0.62 0.12 ${hue}), oklch(0.44 0.11 ${hue}))`,
          boxShadow: "inset 0 1px 0 rgb(255 255 255 / 0.18)",
        }}
      >
        {id === "unknown" ? "?" : text}
      </span>
    );
  }
  return (
    <span
      aria-hidden
      className={cn(
        "grid shrink-0 place-items-center border border-line bg-surface-2 text-fg [&>svg]:size-[60%]",
        "dark:border-white/[0.08] dark:bg-gradient-to-b dark:from-white/[0.09] dark:to-white/[0.03]",
        className,
      )}
      style={{ width: size, height: size, borderRadius: radius }}
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  );
}

/** Logo for any analytics key: provider, client, model (by its provider) or profile. */
export function KeyLogo({
  kind,
  id,
  provider,
  size = 22,
}: {
  kind: "provider" | "client" | "model" | "profile";
  id: string;
  provider?: string;
  size?: number;
}) {
  if (kind === "client") return <ToolLogo id={id} size={size} />;
  if (kind === "model") return <ProviderLogo id={provider ?? id} size={size} />;
  if (kind === "profile")
    return (
      <span
        aria-hidden
        className="grid shrink-0 place-items-center rounded-md border border-line bg-surface-2 font-mono text-[10px] font-semibold text-muted"
        style={{ width: size, height: size }}
      >
        {id === "direct" ? "→" : id.slice(0, 2)}
      </span>
    );
  if (id === "unrouted")
    return (
      <span
        aria-hidden
        className="grid shrink-0 place-items-center rounded-md border border-dashed border-line-strong text-[11px] text-faint"
        style={{ width: size, height: size }}
      >
        ·
      </span>
    );
  return <ProviderLogo id={id} size={size} />;
}

/**
 * Smooth area sparkline that fills its container width. Pure SVG; the path
 * is drawn in a 100×H viewBox and stretched (non-scaling stroke).
 */
export function AreaSpark({
  values,
  color = "var(--c-accent)",
  height = 40,
  className,
  label,
}: {
  values: number[];
  color?: string;
  height?: number;
  className?: string;
  label?: string;
}) {
  const gid = useId().replace(/:/g, "");
  const { line, area, last } = useMemo(() => {
    if (values.length < 2) return { line: "", area: "", last: null as null | [number, number] };
    const max = Math.max(...values);
    const min = Math.min(...values, 0);
    const span = max - min || 1;
    const pts = values.map((v, i) => [(i / (values.length - 1)) * 100, height - 3 - ((v - min) / span) * (height - 8)] as [number, number]);
    // Monotone-ish smoothing with short horizontal control points.
    let d = `M${pts[0][0]},${pts[0][1]}`;
    for (let i = 1; i < pts.length; i++) {
      const [x0, y0] = pts[i - 1];
      const [x1, y1] = pts[i];
      const dx = (x1 - x0) / 2.4;
      d += ` C${x0 + dx},${y0} ${x1 - dx},${y1} ${x1},${y1}`;
    }
    return { line: d, area: `${d} L100,${height} L0,${height} Z`, last: pts[pts.length - 1] };
  }, [values, height]);
  if (!line) return <div style={{ height }} className={className} />;
  const flat = values.every((v) => v === 0);
  return (
    <div className={cn("relative", className)} style={{ height }} role={label ? "img" : undefined} aria-label={label} aria-hidden={!label}>
      <svg viewBox={`0 0 100 ${height}`} preserveAspectRatio="none" className="absolute inset-0 size-full overflow-visible">
        <defs>
          <linearGradient id={`g${gid}`} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor={color} stopOpacity={flat ? 0 : 0.22} />
            <stop offset="100%" stopColor={color} stopOpacity={0} />
          </linearGradient>
        </defs>
        <path d={area} fill={`url(#g${gid})`} />
        <path
          d={line}
          fill="none"
          stroke={color}
          strokeOpacity={flat ? 0.35 : 1}
          strokeWidth={1.6}
          vectorEffect="non-scaling-stroke"
          strokeLinejoin="round"
          strokeLinecap="round"
        />
      </svg>
      {last && !flat && (
        <span
          className="absolute size-[7px] -translate-x-1/2 -translate-y-1/2 rounded-full ring-2 ring-surface"
          style={{ left: `${last[0]}%`, top: `${(last[1] / height) * 100}%`, background: color }}
        />
      )}
    </div>
  );
}

/** Thin proportional bar (0..1). */
export function ShareBar({ value, color = "var(--c-accent)", className }: { value: number; color?: string; className?: string }) {
  return (
    <span className={cn("block h-1 w-full overflow-hidden rounded-full bg-surface-2", className)} aria-hidden>
      <span
        className="block h-full rounded-full transition-[width] duration-500"
        style={{ width: `${Math.max(0, Math.min(1, value)) * 100}%`, background: color }}
      />
    </span>
  );
}

export function pctText(x: number | undefined, digits = 1): string {
  if (x === undefined || !Number.isFinite(x)) return "–";
  const v = x * 100;
  if (v > 0 && v < 0.1) return "<0.1%";
  return `${v.toFixed(v >= 10 ? 0 : digits)}%`;
}

/** Bucket label for a timeline point. */
export function bucketLabel(ts: number, bucket: "hour" | "day" | undefined, long = false): string {
  const d = new Date(ts);
  if (bucket === "hour")
    return long
      ? d.toLocaleString("en-US", { weekday: "short", hour: "numeric", hour12: true })
      : d.toLocaleTimeString("en-US", { hour: "numeric", hour12: true });
  return d.toLocaleDateString("en-US", long ? { weekday: "short", month: "short", day: "numeric" } : { month: "short", day: "numeric" });
}
