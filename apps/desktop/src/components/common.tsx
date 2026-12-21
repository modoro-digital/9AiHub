import type { AccountHealth } from "@/lib/types";
import { cn } from "@/lib/utils";
import { fmtCountdown } from "@/lib/format";
import { Badge, StatusDot, type DotState } from "./ui/primitives";

const PROVIDER_COLORS: Record<string, string> = {
  anthropic: "#d97757",
  openai: "#10a37f",
  gemini: "#4f8df5",
  google: "#4f8df5",
  openrouter: "#7c7cf0",
  ollama: "#a1a1aa",
  deepseek: "#4d6bfe",
  groq: "#f55036",
  mistral: "#fa520f",
  xai: "#9ca3af",
  hub: "#8b7cf6",
};

export function ProviderAvatar({ id, name, size = "md" }: { id: string; name?: string; size?: "sm" | "md" | "lg" }) {
  const c = PROVIDER_COLORS[id] ?? "#71717a";
  const letter = (name ?? id).replace(/^google\s+/i, "").charAt(0).toUpperCase();
  return (
    <span
      aria-hidden
      className={cn(
        "grid shrink-0 place-items-center rounded-md font-semibold text-white",
        size === "sm" ? "size-5 text-[10px]" : size === "lg" ? "size-9 rounded-lg text-[15px]" : "size-7 text-[12px]",
      )}
      style={{ background: `linear-gradient(140deg, ${c}, color-mix(in oklab, ${c} 70%, black))` }}
    >
      {letter}
    </span>
  );
}

const TIER_TONE: Record<string, "accent" | "good" | "warn" | "neutral"> = {
  subscription: "accent",
  paid: "accent",
  cheap: "warn",
  free: "good",
  local: "good",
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
  if (h.state === "cooldown") return "cooldown";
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
