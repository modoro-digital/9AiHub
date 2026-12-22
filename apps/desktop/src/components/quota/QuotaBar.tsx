// Quota display helpers (ADR-011): progress bar with reset countdown, and a compact
// badge for provider cards driven by AccountHealth.
import { useEffect, useState } from "react";
import type { AccountHealth, QuotaStatus } from "@/lib/types";
import { cn } from "@/lib/utils";
import { fmtCompact, fmtUsd } from "@/lib/format";
import { Badge } from "@/components/ui/primitives";

/** Warn at or above this percentage (matches the hub's `warn_at_pct`). */
export const WARN_AT = 80;

/** `2d 4h`, `3h 05m`, `4m 10s`, `12s`. */
export function fmtResetIn(ms: number): string {
  const s = Math.max(0, Math.ceil(ms / 1000));
  const d = Math.floor(s / 86_400);
  const h = Math.floor((s % 86_400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d}d ${h}h`;
  if (h > 0) return `${h}h ${String(m).padStart(2, "0")}m`;
  if (m > 0) return `${m}m ${String(s % 60).padStart(2, "0")}s`;
  return `${s}s`;
}

/** Re-render every second while mounted (for countdowns). */
export function useNow(every = 1000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), every);
    return () => clearInterval(t);
  }, [every]);
  return now;
}

export function toneOf(pct: number | null | undefined, exhausted = false): "good" | "warn" | "bad" | "neutral" {
  if (exhausted || (pct ?? 0) >= 100) return "bad";
  if (pct == null) return "neutral";
  if (pct >= WARN_AT) return "warn";
  return "good";
}

export function fmtAmount(n: number, unit: string): string {
  if (unit === "usd") return fmtUsd(n);
  return fmtCompact(n);
}

/** Labelled progress bar: `name · used / limit` with a reset countdown. */
export function QuotaBar({
  label,
  usedPct,
  detail,
  resetAtMs,
  exhausted,
  className,
}: {
  label: string;
  usedPct: number | null;
  detail?: string;
  resetAtMs?: number | null;
  exhausted?: boolean;
  className?: string;
}) {
  const now = useNow();
  const tone = toneOf(usedPct, exhausted);
  const pct = Math.max(0, Math.min(100, usedPct ?? 0));
  const left = resetAtMs ? resetAtMs - now : null;
  return (
    <div className={cn("space-y-1", className)}>
      <div className="flex items-baseline justify-between gap-3 text-[12px]">
        <span className="min-w-0 truncate text-muted">
          {label}
          {detail && <span className="ml-1.5 text-faint tabular">{detail}</span>}
        </span>
        <span className="flex shrink-0 items-center gap-2 tabular">
          <span
            className={cn(
              "font-medium",
              tone === "bad" ? "text-bad" : tone === "warn" ? "text-warn" : tone === "good" ? "text-fg" : "text-faint",
            )}
          >
            {usedPct == null ? "—" : `${Math.round(usedPct)}%`}
          </span>
          {left != null && left > 0 && <span className="text-faint">resets in {fmtResetIn(left)}</span>}
        </span>
      </div>
      <div
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={usedPct == null ? undefined : Math.round(pct)}
        className="h-1.5 overflow-hidden rounded-full bg-surface-2"
      >
        <div
          className={cn(
            "h-full rounded-full transition-[width] duration-500",
            tone === "bad" ? "bg-bad" : tone === "warn" ? "bg-warn" : tone === "good" ? "bg-good" : "bg-faint/40",
          )}
          style={{ width: `${pct}%` }}
        />
      </div>
    </div>
  );
}

export function QuotaStatusBadge({ status }: { status: QuotaStatus | "revoked" | "expired" }) {
  const map = {
    ok: ["good", "OK"],
    warning: ["warn", "Near limit"],
    exhausted: ["bad", "Exhausted"],
    unknown: ["neutral", "No data"],
    revoked: ["neutral", "Revoked"],
    expired: ["neutral", "Expired"],
  } as const;
  const [tone, text] = map[status] ?? map.unknown;
  return <Badge tone={tone}>{text}</Badge>;
}

/** Small badge for an account row/card: `72% · 3h 05m`, only when the hub knows a quota. */
export function QuotaBadge({
  health,
  className,
  compact,
}: {
  health?: AccountHealth;
  className?: string;
  /** Short form for tight spots (provider cards): "87%" / "Exhausted", no countdown. */
  compact?: boolean;
}) {
  if (!health || health.quota_used_pct == null) return null;
  const pct = health.quota_used_pct;
  const exhausted = health.state === "exhausted" || pct >= 100;
  const tone = toneOf(pct, exhausted);
  if (tone === "good" && pct < 50) return null;
  // `quota_reset_ms` is relative to when the snapshot was taken; close enough for a badge.
  const reset = !compact && health.quota_reset_ms ? ` · ${fmtResetIn(health.quota_reset_ms)}` : "";
  return (
    <Badge
      tone={tone === "neutral" ? "neutral" : tone}
      className={cn("tabular", className)}
      title={`Quota ${Math.round(pct)}% used (${health.quota_source === "manual" ? "manual limit" : "provider headers"})${
        health.quota_reset_ms ? `, resets in ${fmtResetIn(health.quota_reset_ms)}` : ""
      }`}
    >
      {exhausted ? (compact ? "Exhausted" : "Quota exhausted") : compact ? `${Math.round(pct)}%` : `Quota ${Math.round(pct)}%`}
      {reset}
    </Badge>
  );
}
