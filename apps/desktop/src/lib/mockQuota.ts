// Mock data for quota tracking (ADR-011) and combo models (ADR-012), `VITE_MOCK=1`.
import { ApiError } from "./api";
import { NO_ROUTE } from "./mockAccounts";
import type { Account, AccountHealth, AccountQuota, Combo, ComboTest, KeyQuota, ModelEntry, QuotaConfig, QuotaDoc, QuotaLine, QuotaWindow } from "./types";

const EMPTY = typeof window !== "undefined" && new URLSearchParams(window.location.search).has("empty");
const T0 = Date.now();
const MIN = 60_000;
const HOUR = 3_600_000;

function nextMidnight(): number {
  const d = new Date();
  d.setHours(24, 0, 0, 0);
  return d.getTime();
}
function nextMonth(day = 1): number {
  const d = new Date();
  d.setMonth(d.getMonth() + (d.getDate() >= day ? 1 : 0), day);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

const pct = (used: number, limit: number) => Math.round((used / Math.max(limit, 1e-9)) * 1000) / 10;
const line = (name: string, unit: QuotaLine["unit"], used: number, limit: number, reset: number): QuotaLine => ({
  name,
  unit,
  used,
  limit,
  used_pct: pct(used, limit),
  reset_at_ms: reset,
});
const win = (model: string, name: string, limit: number, remaining: number, resetIn: number): QuotaWindow => ({
  model,
  name,
  limit,
  remaining,
  used_pct: pct(limit - remaining, limit),
  reset_at_ms: T0 + resetIn,
  observed_at_ms: T0 - 12_000,
});

let config: QuotaConfig = {
  probe_key_info: true,
  accounts: {
    acc_gem_main: { daily_requests: 250, reset_hour: 0, reset_day: 1, timezone: "America/Los_Angeles" },
    acc_ds_main: { monthly_usd: 30, reset_hour: 0, reset_day: 1 },
  },
  providers: {},
};

const WINDOWS: Record<string, QuotaWindow[]> = {
  acc_ant_work: [
    win("claude-sonnet-4-5", "requests", 4000, 3100, 40_000),
    win("claude-sonnet-4-5", "input-tokens", 400_000, 52_000, 50_000),
    win("claude-sonnet-4-5", "output-tokens", 80_000, 61_000, 50_000),
  ],
  acc_oai_main: [win("gpt-5", "requests", 5000, 4950, 1_000), win("gpt-5", "tokens", 800_000, 610_000, 6 * MIN)],
  acc_groq_main: [win("openai/gpt-oss-120b", "requests", 14_400, 1_300, 9 * HOUR), win("openai/gpt-oss-120b", "tokens", 8_000, 7_400, 7_000)],
};

function manualLines(id: string): QuotaLine[] {
  if (id === "acc_gem_main") return [line("daily requests", "requests", 250, config.accounts?.acc_gem_main?.daily_requests ?? 250, nextMidnight())];
  if (id === "acc_ds_main") return [line("monthly budget", "usd", 12.4, config.accounts?.acc_ds_main?.monthly_usd ?? 30, nextMonth())];
  return [];
}

function top(id: string): { used: number | null; reset: number | null; source: AccountQuota["source"] } {
  const ws = WINDOWS[id] ?? [];
  const manual = manualLines(id);
  const w = ws.reduce<QuotaWindow | null>((b, x) => (!b || (x.used_pct ?? 0) > (b.used_pct ?? 0) ? x : b), null);
  const m = manual.reduce<QuotaLine | null>((b, x) => (!b || x.used_pct > b.used_pct ? x : b), null);
  if (w && (!m || (w.used_pct ?? 0) >= m.used_pct)) return { used: w.used_pct, reset: w.reset_at_ms, source: "headers" };
  if (m) return { used: m.used_pct, reset: m.reset_at_ms, source: "manual" };
  if (id === "acc_or_main") return { used: 72, reset: null, source: "key_info" };
  return { used: null, reset: null, source: "none" };
}

const statusOf = (used: number | null): AccountQuota["status"] =>
  used == null ? "unknown" : used >= 100 ? "exhausted" : used >= 80 ? "warning" : "ok";

/** Quota fields merged into the mock AccountHealth. */
export function mockQuotaHealth(id: string): Partial<AccountHealth> {
  const t = top(id);
  if (t.used == null || t.source === "key_info") return {};
  return {
    quota_used_pct: t.used,
    quota_reset_ms: t.reset ? Math.max(0, t.reset - Date.now()) : undefined,
    quota_source: t.source === "manual" ? "manual" : "headers",
    ...(t.source === "manual" && t.used >= 100 ? { state: "exhausted" } : {}),
  };
}

function accountQuota(a: Account, providerName: string): AccountQuota {
  const t = top(a.id);
  const manualLimits = config.accounts?.[a.id] ?? config.providers?.[a.provider];
  return {
    account_id: a.id,
    provider: a.provider,
    provider_name: providerName,
    label: a.label,
    enabled: a.enabled,
    status: statusOf(t.used),
    source: t.source,
    used_pct: t.used,
    reset_at_ms: t.reset,
    windows: WINDOWS[a.id] ?? [],
    manual: manualLimits
      ? { limits: manualLimits, inherited: !config.accounts?.[a.id], lines: manualLines(a.id) }
      : undefined,
    key_info:
      config.probe_key_info && a.id === "acc_or_main"
        ? {
            fetched_at_ms: T0 - 2 * MIN,
            credit_limit_usd: 20,
            credit_remaining_usd: 5.6,
            credit_reset: "monthly",
            usage_daily_usd: 1.42,
            usage_monthly_usd: 14.4,
            free_requests_limit: 1000,
            free_requests_remaining: 962,
          }
        : config.probe_key_info && a.id === "acc_ds_main"
          ? { fetched_at_ms: T0 - 2 * MIN, available: true, balances: [{ currency: "USD", total: 17.6 }] }
          : undefined,
    key_info_supported: a.provider === "openrouter" || a.provider === "deepseek",
    suggested:
      a.provider === "openrouter"
        ? { daily_requests: 50, notes: ":free model variants: 50 req/day, 1,000 req/day after buying $10 of credits" }
        : a.provider === "gemini"
          ? { notes: "AI Studio keys without billing; per-model daily caps shown in AI Studio" }
          : undefined,
    bridge: a.provider.endsWith("-cli"),
  };
}

function keyQuotas(): KeyQuota[] {
  if (EMPTY) return [];
  const k = (key_id: string, name: string, username: string | null, lines: QuotaLine[]): KeyQuota => {
    const t = lines.reduce<QuotaLine | null>((b, x) => (!b || x.used_pct > b.used_pct ? x : b), null);
    return {
      key_id,
      name,
      prefix: `sk-hub-u-${key_id.slice(-4)}`,
      username,
      status: statusOf(t?.used_pct ?? null),
      used_pct: t?.used_pct ?? null,
      reset_at_ms: t?.reset_at_ms ?? null,
      lines,
    };
  };
  return [
    k("key_alice_laptop", "alice-laptop", "alice", [
      line("daily tokens", "tokens", 412_000, 500_000, nextMidnight()),
      line("monthly cost", "usd", 18.2, 40, nextMonth()),
    ]),
    k("key_bob_ci", "bob-ci", "bob", [line("daily tokens", "tokens", 1_000_000, 1_000_000, nextMidnight())]),
    k("key_team_shared", "team-shared", null, [line("monthly cost", "usd", 31.5, 200, nextMonth())]),
    k("key_dana", "dana", "dana", []),
  ];
}

/* ---------------- combos ---------------- */

let combos: Combo[] = EMPTY
  ? []
  : [
      {
        name: "my-coder",
        description: "Team default for coding agents",
        strategy: "fallback",
        targets: [
          { target: "anthropic/claude-sonnet-4-5", weight: 1 },
          { target: "openai/gpt-5", weight: 1 },
          { target: "deepseek/deepseek-chat", weight: 1 },
        ],
      },
      {
        name: "auto",
        description: "Decision router: easy → cheap, hard → strong (experimental)",
        strategy: "decision",
        targets: [
          { target: "anthropic/claude-sonnet-4-5", weight: 1, class: "hard" },
          { target: "deepseek/deepseek-chat", weight: 1, class: "easy" },
          { target: "gemini/gemini-2.5-flash", weight: 1, class: "easy" },
        ],
      },
      {
        name: "team-cheap",
        strategy: "round-robin",
        targets: [
          { target: "deepseek/deepseek-chat", weight: 3 },
          { target: "gemini/gemini-2.5-flash", weight: 1 },
        ],
      },
    ];

const NAME_RE = /^[a-z0-9][a-z0-9._-]{0,63}$/;

function validate(c: Combo, others: Combo[], profileIds: string[], providerIds: string[]): Combo {
  const name = c.name.trim().toLowerCase().replace(/^hub\//, "");
  if (!NAME_RE.test(name)) throw new ApiError(400, `combo name '${name}' must be 1-64 characters: lowercase letters, digits, '-', '_' or '.'`);
  if (name.startsWith("hub")) throw new ApiError(400, `combo name '${name}' must not start with 'hub' (reserved for profiles)`);
  if (profileIds.includes(name)) throw new ApiError(400, `combo name '${name}' clashes with the profile hub/${name}`);
  if (providerIds.includes(name)) throw new ApiError(400, `combo name '${name}' clashes with a provider id`);
  if (others.some((o) => o.name === name)) throw new ApiError(400, `a combo named '${name}' already exists`);
  if (c.targets.length === 0 || c.targets.length > 16) throw new ApiError(400, `combo '${name}' needs 1-16 targets`);
  if (c.strategy === "decision")
    for (const cls of ["easy", "hard"] as const)
      if (!c.targets.some((t) => (t.class ?? "hard") === cls))
        throw new ApiError(400, `combo '${name}' uses the decision strategy and needs at least one '${cls}' target`);
  return {
    ...c,
    name,
    targets: c.targets.map((t) => ({ target: t.target.trim(), weight: t.weight ?? 1, ...(t.class ? { class: t.class } : {}) })),
  };
}

export function mockComboModels(enabled: (provider: string) => boolean): ModelEntry[] {
  return combos.map((c) => ({
    id: c.name,
    provider: "combo",
    name: c.description || `Combo (${c.strategy}): ${c.targets.length} targets`,
    context: 0,
    input_per_mtok: 0,
    output_per_mtok: 0,
    caps: ["tools", "streaming"],
    available: c.targets.some((t) => enabled(t.target.split("/")[0])),
  }));
}

interface Ctx {
  accounts: () => Account[];
  providerName: (id: string) => string;
  profileIds: () => string[];
  providerIds: () => string[];
}

/** Handles `/api/quota*`, `/api/me/quota` and `/api/combos*`; NO_ROUTE otherwise. */
export function mockQuotaRequest(method: string, url: URL, body: unknown, ctx: Ctx): unknown {
  const p = url.pathname;
  const doc = (): QuotaDoc => ({
    warn_at_pct: 80,
    config: structuredClone(config),
    accounts: ctx.accounts().map((a) => accountQuota(a, ctx.providerName(a.provider))),
    keys: keyQuotas(),
  });
  if (p === "/api/quota" && method === "GET") return doc();
  if (p === "/api/quota/refresh" && method === "POST") return doc();
  if (p === "/api/quota/config" && method === "PUT") {
    config = structuredClone(body as QuotaConfig);
    return doc();
  }
  if (p === "/api/me/quota" && method === "GET")
    return { warn_at_pct: 80, accounts: [], keys: keyQuotas().filter((k) => k.username === "alice") } satisfies QuotaDoc;

  if (p === "/api/combos" && method === "GET") return combos;
  if (p === "/api/combos" && method === "POST") {
    const c = validate(body as Combo, combos, ctx.profileIds(), ctx.providerIds());
    combos = [...combos, c];
    return c;
  }
  const m = p.match(/^\/api\/combos\/([^/]+)(\/test)?$/);
  if (m) {
    const name = decodeURIComponent(m[1]);
    const i = combos.findIndex((c) => c.name === name);
    if (i < 0) throw new ApiError(404, `no combo named '${name}'`);
    if (m[2] && method === "POST") {
      const enabled = new Set(ctx.accounts().filter((a) => a.enabled).map((a) => a.provider));
      const hit = combos[i].targets.findIndex((t) => enabled.has(t.target.split("/")[0]));
      const res: ComboTest =
        hit >= 0
          ? { ok: true, answered_by: combos[i].targets[hit].target, attempts: hit + 1, latency_ms: 640, status: 200, reply: "OK", error: null }
          : { ok: false, answered_by: null, attempts: null, latency_ms: 3, status: 503, reply: null, error: "no enabled account for any target" };
      return res;
    }
    if (method === "PUT") {
      const c = validate(body as Combo, combos.filter((_, j) => j !== i), ctx.profileIds(), ctx.providerIds());
      combos = combos.map((x, j) => (j === i ? c : x));
      return c;
    }
    if (method === "DELETE") {
      combos = combos.filter((_, j) => j !== i);
      return undefined;
    }
  }
  return NO_ROUTE;
}

/** Viewer subset of `/api/quota`: no ids, labels, limits or key info; no keys. */
export function redactQuota(d: QuotaDoc): QuotaDoc {
  return {
    warn_at_pct: d.warn_at_pct,
    keys: [],
    accounts: d.accounts.map((a) => ({
      ...a,
      account_id: undefined,
      label: undefined,
      key_info: undefined,
      suggested: undefined,
      manual: a.manual ? { ...a.manual, limits: { reset_hour: 0, reset_day: 1 } } : undefined,
    })),
  };
}
