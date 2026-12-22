import type { AccountHealth } from "@/lib/types";
import { cn } from "@/lib/utils";
import { fmtCountdown } from "@/lib/format";
import { monogram, providerIcon } from "@/lib/providerIcons";
import { Badge, StatusDot, type DotState } from "./ui/primitives";

/** Brand logo on a neutral tile; falls back to a 2-letter monogram with a hue derived from the id. */
export function ProviderLogo({
  id,
  name,
  size = 32,
  className,
}: {
  id: string;
  name?: string;
  /** Tile edge in px. */
  size?: number;
  className?: string;
}) {
  const svg = id === "hub" ? null : providerIcon(id, name);
  const radius = size >= 28 ? Math.round(size * 0.28) : Math.round(size * 0.25);
  if (!svg) {
    const { text, hue } = monogram(id, name);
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
            id === "hub"
              ? "linear-gradient(140deg, #8b7cf6, #5b45e0)"
              : `linear-gradient(140deg, oklch(0.64 0.13 ${hue}), oklch(0.48 0.12 ${hue}))`,
          boxShadow: "inset 0 1px 0 rgb(255 255 255 / 0.18)",
        }}
      >
        {id === "hub" ? "9" : text}
      </span>
    );
  }
  return (
    <span
      aria-hidden
      className={cn(
        "grid shrink-0 place-items-center border border-line bg-surface-2 text-fg [&>svg]:size-[62%]",
        "dark:border-white/[0.07] dark:bg-gradient-to-b dark:from-white/[0.07] dark:to-white/[0.03]",
        className,
      )}
      style={{ width: size, height: size, borderRadius: radius }}
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  );
}

/** Compact logo used in lists (kept for existing call sites). */
export function ProviderAvatar({ id, name, size = "md" }: { id: string; name?: string; size?: "sm" | "md" | "lg" }) {
  return <ProviderLogo id={id} name={name} size={size === "sm" ? 20 : size === "lg" ? 36 : 28} />;
}

const TIER_TONE: Record<string, "accent" | "good" | "warn" | "neutral"> = {
  subscription: "accent",
  paid: "accent",
  cheap: "warn",
  free: "good",
  local: "good",
  custom: "neutral",
};
export function TierBadge({ tier }: { tier: string }) {
  return (
    <Badge tone={TIER_TONE[tier] ?? "neutral"} className="capitalize">
      {tier}
    </Badge>
  );
}

export function healthDot(h: AccountHealth | undefined): DotState {
  if (!h) return "idle";
  if (h.state === "ok") return "ok";
  if (h.state === "cooldown" || h.state === "exhausted") return "cooldown";
  return "disabled";
}

export function HealthPill({ health, remainingMs }: { health: AccountHealth; remainingMs?: number }) {
  const left = remainingMs ?? health.cooldown_ms;
  if (health.state === "ok")
    return (
      <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[12px] text-good">
        <StatusDot state="ok" /> Healthy
      </span>
    );
  if (health.state === "exhausted")
    return (
      <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[12px] text-bad tabular">
        <StatusDot state="error" /> Quota exhausted
        {health.quota_reset_ms ? ` · resets in ${fmtCountdown(health.quota_reset_ms)}` : ""}
      </span>
    );
  if (health.state === "cooldown" && left > 0)
    return (
      <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[12px] text-warn tabular">
        <StatusDot state="cooldown" /> Cooldown · {fmtCountdown(left)}
      </span>
    );
  if (health.state === "cooldown")
    return (
      <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[12px] text-good">
        <StatusDot state="ok" /> Recovering
      </span>
    );
  return (
    <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[12px] text-faint">
      <StatusDot state="disabled" /> Disabled
    </span>
  );
}

export function StatusCode({ code }: { code: number }) {
  const tone = code < 300 ? "good" : code === 429 || code < 500 ? "warn" : "bad";
  return (
    <Badge tone={tone} className="font-mono tabular">
      {code}
    </Badge>
  );
}
