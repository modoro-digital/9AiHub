// Card-level status for a provider, derived from account health and test-all results.
import type { AccountView, ModelInfo, ProviderView } from "@/lib/types";

export type TestState =
  | { status: "queued" }
  | { status: "running" }
  | { status: "ok"; latency_ms: number; model: string }
  | { status: "fail"; error: string; latency_ms: number };

export type TestMap = Record<string, TestState | undefined>;

export type AccountState = "ok" | "cooldown" | "error" | "disabled";

const CREDENTIAL_RE = /\b(401|403)\b|invalid.{0,20}key|unauthori[sz]ed|forbidden|credential|permission|insufficient.{0,10}(quota|balance)/i;

/** Remaining cooldown, ticking locally since the data was fetched. */
export function remainingMs(a: AccountView, now: number, fetchedAt: number): number {
  return Math.max(0, a.health.cooldown_ms - (now - fetchedAt));
}

export function accountState(a: AccountView, now: number, fetchedAt: number, test?: TestState): AccountState {
  if (!a.enabled) return "disabled";
  if (test?.status === "fail") return "error";
  if (test?.status === "ok") return "ok";
  if (a.health.state === "cooldown" && remainingMs(a, now, fetchedAt) > 0) {
    return CREDENTIAL_RE.test(a.health.last_error ?? "") ? "error" : "cooldown";
  }
  return "ok";
}

export type CardStatus =
  | { kind: "none" }
  | { kind: "paused"; total: number }
  | { kind: "testing"; done: number; total: number }
  | { kind: "ok"; ready: number; total: number; cooling: number; errors: number; soonestMs: number }
  | { kind: "cooldown"; total: number; soonestMs: number }
  | { kind: "error"; total: number; message?: string };

export function cardStatus(p: ProviderView, now: number, fetchedAt: number, tests: TestMap): CardStatus {
  if (p.accounts.length === 0) return { kind: "none" };
  const enabled = p.accounts.filter((a) => a.enabled);
  if (enabled.length === 0) return { kind: "paused", total: p.accounts.length };
  const inFlight = enabled.filter((a) => {
    const t = tests[a.id];
    return t?.status === "queued" || t?.status === "running";
  });
  if (inFlight.length > 0) return { kind: "testing", done: enabled.length - inFlight.length, total: enabled.length };
  let ready = 0;
  let cooling = 0;
  let errors = 0;
  let soonest = Infinity;
  let message: string | undefined;
  for (const a of enabled) {
    const t = tests[a.id];
    const s = accountState(a, now, fetchedAt, t);
    if (s === "ok") ready++;
    else if (s === "cooldown") {
      cooling++;
      soonest = Math.min(soonest, remainingMs(a, now, fetchedAt));
    } else if (s === "error") {
      errors++;
      message ??= t?.status === "fail" ? t.error : a.health.last_error;
    }
  }
  const soonestMs = Number.isFinite(soonest) ? soonest : 0;
  if (ready > 0) return { kind: "ok", ready, total: enabled.length, cooling, errors, soonestMs };
  if (cooling > 0) return { kind: "cooldown", total: enabled.length, soonestMs };
  return { kind: "error", total: enabled.length, message };
}

/** Cheapest listed model by input + output price (the "entry point" shown on cards). */
export function primaryModel(p: ProviderView): ModelInfo | undefined {
  if (p.models.length === 0) return undefined;
  return [...p.models].sort(
    (a, b) => a.input_per_mtok + a.output_per_mtok - (b.input_per_mtok + b.output_per_mtok),
  )[0];
}

export function fmtPrice(n: number): string {
  if (n === 0) return "0";
  if (n < 0.1) return n.toFixed(3).replace(/0+$/, "");
  if (n < 10) return n.toFixed(2).replace(/\.?0+$/, "");
  return n.toFixed(0);
}

/** "$1 / $5" per 1M tokens, or "Free" for local/zero-priced models. */
export function priceLabel(m: ModelInfo): string {
  if (m.input_per_mtok === 0 && m.output_per_mtok === 0) return "Free";
  return `$${fmtPrice(m.input_per_mtok)} / $${fmtPrice(m.output_per_mtok)}`;
}

export const WIRE_LABEL: Record<string, string> = {
  "openai-chat": "OpenAI API",
  "anthropic-messages": "Anthropic API",
  gemini: "Gemini API",
};

export const TIER_LABEL: Record<string, string> = {
  subscription: "Subscription",
  paid: "Paid",
  cheap: "Cheap",
  free: "Free",
  local: "Local",
  custom: "Custom",
};

/** Does the provider match a free-text query (name, id, tier, model ids/names)? */
export function matches(p: ProviderView, q: string): boolean {
  const s = q.trim().toLowerCase();
  if (!s) return true;
  if (p.name.toLowerCase().includes(s) || p.id.includes(s) || p.tier.includes(s)) return true;
  return p.models.some((m) => m.id.toLowerCase().includes(s) || (m.name ?? "").toLowerCase().includes(s));
}
