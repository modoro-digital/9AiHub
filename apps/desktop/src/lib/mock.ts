// In-memory fake hub for `VITE_MOCK=1`. Stateful: mutations persist for the session.
// Append `?empty=1` to the URL to see the first-run onboarding state.
import { ApiError, type HubEvent } from "./api";
import type {
  Account,
  AccountHealth,
  ClientInfo,
  DailyPoint,
  ModelEntry,
  ModelInfo,
  NewCustomProvider,
  ProfilesDoc,
  ProviderView,
  RequestLog,
  Settings,
  Stats,
  Status,
} from "./types";

const EMPTY = typeof window !== "undefined" && new URLSearchParams(window.location.search).has("empty");
const now = () => Date.now();
const DAY = 86_400_000;

// Deterministic PRNG so screenshots are stable.
let seed = 42;
function rnd(): number {
  seed = (seed * 1664525 + 1013904223) % 4294967296;
  return seed / 4294967296;
}
const pick = <T,>(xs: T[]): T => xs[Math.floor(rnd() * xs.length)];
const uid = () => Math.floor(rnd() * 1e12).toString(36) + Math.floor(rnd() * 1e6).toString(36);

const m = (
  id: string,
  context: number,
  inp: number,
  out: number,
  caps: ModelInfo["caps"] = ["tools", "vision", "streaming"],
  name?: string,
): ModelInfo => ({ id, name, context, input_per_mtok: inp, output_per_mtok: out, caps });

type ProviderDef = Omit<ProviderView, "accounts">;

let PROVIDERS: ProviderDef[] = [
  {
    id: "anthropic",
    name: "Anthropic",
    wire: "anthropic-messages",
    base_url: "https://api.anthropic.com",
    tier: "paid",
    key_url: "https://console.anthropic.com/settings/keys",
    docs: "https://docs.anthropic.com",
    auth_kind: "header",
    open_catalog: false,
    models: [
      m("claude-opus-4-5", 200_000, 5, 25, ["tools", "vision", "streaming", "thinking", "prompt_cache"], "Claude Opus 4.5"),
      m("claude-sonnet-4-5", 200_000, 3, 15, ["tools", "vision", "streaming", "thinking", "prompt_cache"], "Claude Sonnet 4.5"),
      m("claude-haiku-4-5", 200_000, 1, 5, ["tools", "vision", "streaming", "prompt_cache"], "Claude Haiku 4.5"),
    ],
  },
  {
    id: "openai",
    name: "OpenAI",
    wire: "openai-chat",
    base_url: "https://api.openai.com/v1",
    tier: "paid",
    key_url: "https://platform.openai.com/api-keys",
    docs: "https://platform.openai.com/docs",
    auth_kind: "bearer",
    open_catalog: false,
    models: [
      m("gpt-5", 400_000, 1.25, 10, ["tools", "vision", "streaming", "thinking"], "GPT-5"),
      m("gpt-5-mini", 400_000, 0.25, 2, ["tools", "vision", "streaming"], "GPT-5 mini"),
      m("gpt-5-codex", 400_000, 1.25, 10, ["tools", "streaming", "thinking"], "GPT-5 Codex"),
    ],
  },
  {
    id: "gemini",
    name: "Google Gemini",
    wire: "gemini",
    base_url: "https://generativelanguage.googleapis.com",
    tier: "paid",
    key_url: "https://aistudio.google.com/app/apikey",
    docs: "https://ai.google.dev/gemini-api/docs",
    auth_kind: "header",
    open_catalog: false,
    models: [
      m("gemini-2.5-pro", 1_048_576, 1.25, 10, ["tools", "vision", "streaming", "thinking"], "Gemini 2.5 Pro"),
      m("gemini-2.5-flash", 1_048_576, 0.3, 2.5, ["tools", "vision", "streaming"], "Gemini 2.5 Flash"),
    ],
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    wire: "openai-chat",
    base_url: "https://openrouter.ai/api/v1",
    tier: "cheap",
    key_url: "https://openrouter.ai/settings/keys",
    docs: "https://openrouter.ai/docs",
    auth_kind: "bearer",
    open_catalog: true,
    models: [
      m("deepseek/deepseek-chat-v3.1", 163_840, 0.27, 1.1, ["tools", "streaming"]),
      m("qwen/qwen3-coder", 262_144, 0.22, 0.95, ["tools", "streaming"]),
      m("z-ai/glm-4.6", 202_752, 0.4, 1.75, ["tools", "streaming"]),
      m("moonshotai/kimi-k2", 131_072, 0.38, 1.52, ["tools", "streaming"]),
    ],
  },
  {
    id: "ollama",
    name: "Ollama",
    wire: "openai-chat",
    base_url: "http://127.0.0.1:11434/v1",
    tier: "local",
    key_url: null,
    docs: "https://ollama.com",
    auth_kind: "none",
    open_catalog: true,
    models: [
      m("qwen2.5-coder:14b", 32_768, 0, 0, ["tools", "streaming"]),
      m("llama3.1:8b", 131_072, 0, 0, ["tools", "streaming"]),
    ],
  },
  ...(
    [
      // id, name, tier, base, models: [id, ctx, in, out]
      ["deepseek", "DeepSeek", "cheap", "https://api.deepseek.com", [["deepseek-chat", 128_000, 0.28, 0.42], ["deepseek-reasoner", 128_000, 0.28, 0.42]]],
      ["xai", "xAI", "paid", "https://api.x.ai", [["grok-4", 256_000, 3, 15], ["grok-code-fast-1", 256_000, 0.2, 1.5]]],
      ["mistral", "Mistral AI", "paid", "https://api.mistral.ai", [["mistral-large-latest", 128_000, 2, 6], ["devstral-medium", 128_000, 0.4, 2], ["codestral-latest", 256_000, 0.3, 0.9]]],
      ["cohere", "Cohere", "paid", "https://api.cohere.ai/compatibility", [["command-a-03-2025", 256_000, 2.5, 10]]],
      ["perplexity", "Perplexity", "paid", "https://api.perplexity.ai", [["sonar-pro", 200_000, 3, 15], ["sonar", 128_000, 1, 1]]],
      ["groq", "Groq", "cheap", "https://api.groq.com/openai", [["moonshotai/kimi-k2-instruct", 131_072, 1, 3], ["openai/gpt-oss-120b", 131_072, 0.15, 0.75]]],
      ["together", "Together AI", "cheap", "https://api.together.xyz", [["Qwen/Qwen3-Coder-480B-A35B-Instruct-FP8", 262_144, 2, 2], ["deepseek-ai/DeepSeek-V3.1", 131_072, 0.6, 1.7]]],
      ["fireworks", "Fireworks AI", "cheap", "https://api.fireworks.ai/inference", [["accounts/fireworks/models/kimi-k2-instruct", 131_072, 0.6, 2.5], ["accounts/fireworks/models/glm-4p6", 202_752, 0.55, 2.19]]],
      ["cerebras", "Cerebras", "cheap", "https://api.cerebras.ai", [["qwen-3-coder-480b", 131_072, 2, 2], ["gpt-oss-120b", 131_072, 0.35, 0.75]]],
      ["nvidia", "NVIDIA NIM", "cheap", "https://integrate.api.nvidia.com", [["moonshotai/kimi-k2-instruct", 131_072, 0, 0], ["qwen/qwen3-coder-480b-a35b-instruct", 262_144, 0, 0]]],
      ["nebius", "Nebius AI Studio", "cheap", "https://api.studio.nebius.com", [["Qwen/Qwen3-Coder-480B-A35B-Instruct", 262_144, 0.4, 1.8], ["deepseek-ai/DeepSeek-V3-0324", 163_840, 0.5, 1.5]]],
      ["siliconflow", "SiliconFlow", "cheap", "https://api.siliconflow.com", [["Qwen/Qwen3-Coder-480B-A35B-Instruct", 262_144, 0.25, 1], ["zai-org/GLM-4.6", 202_752, 0.5, 1.9]]],
      ["hyperbolic", "Hyperbolic", "cheap", "https://api.hyperbolic.xyz", [["Qwen/Qwen3-Coder-480B-A35B-Instruct", 262_144, 2, 2], ["deepseek-ai/DeepSeek-V3", 131_072, 0.25, 0.25]]],
      ["moonshot", "Moonshot (Kimi)", "cheap", "https://api.moonshot.ai", [["kimi-k2-0905-preview", 262_144, 0.6, 2.5], ["kimi-k2-turbo-preview", 262_144, 1.15, 8]]],
      ["zai", "Z.ai (GLM)", "cheap", "https://api.z.ai/api/paas", [["glm-4.6", 202_752, 0.6, 2.2], ["glm-4.5-air", 131_072, 0.2, 1.1]]],
      ["minimax", "MiniMax", "cheap", "https://api.minimax.io", [["MiniMax-M2", 204_800, 0.3, 1.2]]],
      ["dashscope", "Alibaba Cloud (Qwen)", "cheap", "https://dashscope-intl.aliyuncs.com/compatible-mode", [["qwen3-coder-plus", 1_000_000, 1, 5], ["qwen3-max", 262_144, 1.2, 6]]],
      ["chutes", "Chutes", "cheap", "https://llm.chutes.ai", [["deepseek-ai/DeepSeek-V3.1", 163_840, 0.2, 0.8], ["zai-org/GLM-4.6", 202_752, 0.4, 1.75]]],
    ] as [string, string, string, string, [string, number, number, number][]][]
  ).map(
    ([id, name, tier, base_url, ms]): ProviderDef => ({
      id,
      name,
      wire: "openai-chat",
      base_url,
      tier,
      key_url: `${base_url.replace(/\/\/api\.|\/\/integrate\.api\./, "//")}`,
      docs: `${base_url.replace(/\/\/api\.|\/\/integrate\.api\./, "//")}/docs`,
      auth_kind: "bearer",
      open_catalog: false,
      models: ms.map(([mid, ctx, inp, out]) => m(mid, ctx, inp, out, ["tools", "streaming"])),
    }),
  ),
  {
    id: "custom-lm-studio",
    name: "LM Studio (desk)",
    wire: "openai-chat",
    base_url: "http://192.168.1.20:1234",
    tier: "custom",
    key_url: null,
    docs: null,
    auth_kind: "none",
    open_catalog: true,
    custom: true,
    models: [m("qwen3-coder-30b-a3b", 131_072, 0, 0, ["tools", "streaming"]), m("gpt-oss-20b", 131_072, 0, 0, ["tools", "streaming"])],
  },
];

const t0 = now() - 40 * DAY;
let accounts: Account[] = EMPTY
  ? []
  : [
      { id: "acc_ant_work", provider: "anthropic", label: "Work", enabled: true, created_at_ms: t0 },
      { id: "acc_ant_personal", provider: "anthropic", label: "Personal", enabled: true, created_at_ms: t0 + DAY },
      { id: "acc_oai_main", provider: "openai", label: "Main", enabled: true, created_at_ms: t0 + 2 * DAY },
      { id: "acc_or_main", provider: "openrouter", label: "Default", enabled: true, created_at_ms: t0 + 3 * DAY },
      { id: "acc_or_team", provider: "openrouter", label: "Team credits", enabled: false, created_at_ms: t0 + 4 * DAY },
      { id: "acc_gem_main", provider: "gemini", label: "AI Studio", enabled: true, created_at_ms: t0 + 2 * DAY + 5 },
      { id: "acc_ds_main", provider: "deepseek", label: "Default", enabled: true, created_at_ms: t0 + 6 * DAY },
      { id: "acc_groq_main", provider: "groq", label: "Hackathon", enabled: true, created_at_ms: t0 + 7 * DAY },
      { id: "acc_xai_main", provider: "xai", label: "Default", enabled: true, created_at_ms: t0 + 8 * DAY },
      { id: "acc_lms", provider: "custom-lm-studio", label: "Desk GPU", enabled: true, created_at_ms: t0 + 9 * DAY },
      {
        id: "acc_ollama",
        provider: "ollama",
        label: "Local GPU",
        enabled: true,
        base_url: "http://127.0.0.1:11434/v1",
        created_at_ms: t0 + 5 * DAY,
      },
    ];

const cooldownUntil: Record<string, number> = { acc_ant_personal: now() + 47_000, acc_groq_main: now() + 3_540_000 };
const lastErrors: Record<string, string> = {
  acc_ant_personal: "429 rate_limit_error: Number of request tokens has exceeded your per-minute rate limit",
  acc_groq_main: "HTTP 401: Invalid API Key",
};

function health(a: Account): AccountHealth {
  const cd = Math.max(0, (cooldownUntil[a.id] ?? 0) - now());
  const state = !a.enabled ? "disabled" : cd > 0 ? "cooldown" : "ok";
  const h = [...a.id].reduce((s, c) => s * 31 + c.charCodeAt(0), 7) >>> 0;
  return {
    account_id: a.id,
    provider: a.provider,
    state,
    cooldown_ms: state === "cooldown" ? cd : 0,
    last_error: cd > 0 ? lastErrors[a.id] : undefined,
    latency_ms_ewma: a.enabled ? 380 + (h % 900) : null,
    successes: 120 + (h % 700),
    failures: (h % 9) + (cd > 0 ? 6 : 0),
  };
}

let profiles: ProfilesDoc = {
  default_profile: "balanced",
  profiles: [
    {
      id: "best",
      description: "Strongest models first; fall back only on failure.",
      tiers: [
        { name: "Frontier", targets: ["anthropic/claude-opus-4-5", "openai/gpt-5"] },
        { name: "Strong", targets: ["anthropic/claude-sonnet-4-5", "gemini/gemini-2.5-pro"] },
      ],
    },
    {
      id: "balanced",
      description: "Paid keys first, then cheap open models, then local.",
      tiers: [
        { name: "Paid", targets: ["anthropic/claude-sonnet-4-5", "openai/gpt-5"], daily_budget_usd: 10 },
        {
          name: "Cheap",
          targets: ["openrouter/deepseek/deepseek-chat-v3.1", "openrouter/qwen/qwen3-coder"],
          daily_budget_usd: 2,
        },
        { name: "Local", targets: ["ollama/qwen2.5-coder:14b"] },
      ],
    },
    {
      id: "cheap",
      description: "Cheapest capable model first.",
      tiers: [
        { name: "Cheap", targets: ["openrouter/qwen/qwen3-coder", "openai/gpt-5-mini"], daily_budget_usd: 1 },
        { name: "Local", targets: ["ollama/qwen2.5-coder:14b", "ollama/llama3.1:8b"] },
      ],
    },
  ],
};

let settings: Settings = {
  squeeze: { enabled: true, min_chars: 400, max_chars: 24_000, exempt_tools: ["notebook_read"] },
  retention_days: 30,
  model_map: {
    "claude-3-5-sonnet-latest": "hub/balanced",
    "gpt-4o": "openai/gpt-5-mini",
  },
};

const clients: ClientInfo[] = [
  {
    id: "claude-code",
    name: "Claude Code",
    detected: true,
    connected: !EMPTY,
    mode: "auto",
    config_path: "~/.claude/settings.json",
    instructions:
      'export ANTHROPIC_BASE_URL="http://127.0.0.1:31391"\nexport ANTHROPIC_AUTH_TOKEN="<your hub key>"\nexport ANTHROPIC_MODEL="hub/balanced"',
  },
  {
    id: "codex",
    name: "Codex CLI",
    detected: true,
    connected: false,
    mode: "auto",
    config_path: "~/.codex/config.toml",
    instructions:
      '[model_providers.9aihub]\nname = "9AIHub"\nbase_url = "http://127.0.0.1:31391/v1"\nenv_key = "NINEAIHUB_API_KEY"\n\nmodel_provider = "9aihub"\nmodel = "hub/balanced"',
  },
  {
    id: "opencode",
    name: "OpenCode",
    detected: false,
    connected: false,
    mode: "auto",
    config_path: "~/.config/opencode/opencode.json",
    instructions: "Run `9aihub connect opencode`, or add a provider with baseURL http://127.0.0.1:31391/v1.",
  },
  {
    id: "cursor",
    name: "Cursor",
    detected: true,
    connected: false,
    mode: "manual",
    config_path: null,
    instructions:
      "Cursor is not supported in 9AIHub v0.1. Cursor sends requests for custom models from Cursor's own servers, so this hub at http://127.0.0.1:31391/v1 is not reachable from Cursor.\nExposing 9AIHub to the internet is not supported and not recommended.\nUse Cline, OpenCode or Claude Code instead.",
  },
  {
    id: "cline",
    name: "Cline",
    detected: false,
    connected: false,
    mode: "manual",
    config_path: null,
    instructions:
      "1. In Cline settings choose API Provider “OpenAI Compatible”.\n2. Base URL: http://127.0.0.1:31391/v1\n3. API Key: your hub key\n4. Model ID: hub/balanced",
  },
];

// ---------- request log ----------
const CLIENTS = ["claude-code", "claude-code", "claude-code", "codex", "cursor", "cline", "opencode"];
const REQUESTED = ["hub/balanced", "hub/balanced", "hub/balanced", "claude-sonnet-4-5", "hub/best", "gpt-5", "hub/cheap"];

function priceOf(provider: string, model: string): ModelInfo | undefined {
  return PROVIDERS.find((p) => p.id === provider)?.models.find((x) => x.id === model);
}

function makeLog(ts: number): RequestLog {
  const client = pick(CLIENTS);
  const requested = pick(REQUESTED);
  const r = rnd();
  let provider = "anthropic";
  let model = "claude-sonnet-4-5";
  let tier: string | null = "Paid";
  const profile: string | null = requested.startsWith("hub/") ? requested.slice(4) : null;
  let account: string | null = "acc_ant_work";
  let attempts = 1;
  let status = 200;
  let error: string | null = null;
  let reason: string;

  if (requested === "gpt-5") {
    provider = "openai";
    model = "gpt-5";
    tier = null;
    account = "acc_oai_main";
    reason = "Direct model openai/gpt-5 → OpenAI “Main” (only healthy account).";
  } else if (requested === "claude-sonnet-4-5") {
    tier = null;
    reason = "Direct model anthropic/claude-sonnet-4-5 → Anthropic “Work” (round-robin; “Personal” cooling down).";
  } else if (requested === "hub/best") {
    model = "claude-opus-4-5";
    tier = "Frontier";
    reason = "hub/best · tier Frontier → anthropic/claude-opus-4-5 via “Work” (first healthy target).";
  } else if (requested === "hub/cheap") {
    provider = "openrouter";
    model = "qwen/qwen3-coder";
    tier = "Cheap";
    account = "acc_or_main";
    reason = "hub/cheap · tier Cheap → openrouter/qwen/qwen3-coder (cheapest capable target with tools).";
  } else if (r < 0.18) {
    provider = "openrouter";
    model = "deepseek/deepseek-chat-v3.1";
    tier = "Cheap";
    account = "acc_or_main";
    attempts = 2;
    reason =
      "hub/balanced · tier Paid: Anthropic “Personal” cooling down 42s after 429, “Work” returned 529 overloaded → fell back to tier Cheap: openrouter/deepseek/deepseek-chat-v3.1.";
  } else if (r < 0.24) {
    provider = "ollama";
    model = "qwen2.5-coder:14b";
    tier = "Local";
    account = "acc_ollama";
    attempts = 3;
    reason =
      "hub/balanced · tier Paid over daily budget ($10.00) · tier Cheap: OpenRouter 502 upstream → fell back to tier Local: ollama/qwen2.5-coder:14b.";
  } else if (r < 0.3) {
    provider = "openai";
    model = "gpt-5";
    account = "acc_oai_main";
    reason = "hub/balanced · tier Paid → openai/gpt-5 (anthropic/claude-sonnet-4-5: all accounts cooling down).";
  } else {
    reason = "hub/balanced · tier Paid → anthropic/claude-sonnet-4-5 via “Work” (round-robin, lowest latency).";
  }
  if (rnd() < 0.04) {
    status = pick([400, 429, 502]);
    error =
      status === 400
        ? "400 invalid_request_error: prompt is too long: 212043 tokens > 200000 maximum (request-at-fault, not retried)"
        : status === 429
          ? "All candidates exhausted: anthropic 429 rate_limit_error; openrouter 429 Rate limit exceeded"
          : "502 Bad Gateway from upstream after 3 attempts";
    attempts = status === 400 ? 1 : 3;
  }
  const input = status >= 400 ? 0 : Math.floor(2000 + rnd() * 48_000);
  const output = status >= 400 ? 0 : Math.floor(120 + rnd() * 2400);
  const cacheRead = provider === "anthropic" && status < 400 ? Math.floor(input * (0.4 + rnd() * 0.4)) : 0;
  const saved = status >= 400 ? 0 : rnd() < 0.7 ? Math.floor(400 + rnd() * 9000) : 0;
  const price = priceOf(provider, model);
  const cost = price ? ((input - cacheRead) * price.input_per_mtok + cacheRead * price.input_per_mtok * 0.1 + output * price.output_per_mtok) / 1e6 : 0;
  const savedUsd = (saved * (price?.input_per_mtok ?? 3)) / 1e6 + (tier === "Cheap" || tier === "Local" ? cost * 4 : 0);
  return {
    id: uid(),
    ts_ms: ts,
    client_format: client === "claude-code" ? "anthropic-messages" : "openai-chat",
    client,
    requested_model: requested,
    provider,
    model,
    account_id: account,
    profile,
    tier,
    status,
    stream: rnd() < 0.85,
    latency_ms: provider === "ollama" ? Math.floor(3000 + rnd() * 9000) : Math.floor(600 + rnd() * 7000),
    ttft_ms: Math.floor(180 + rnd() * 900),
    input_tokens: input,
    output_tokens: output,
    cache_read_tokens: cacheRead,
    cache_write_tokens: provider === "anthropic" ? Math.floor(rnd() * 3000) : 0,
    cost_usd: status >= 400 ? 0 : cost,
    squeeze_saved_tokens: saved,
    saved_usd: savedUsd,
    attempts,
    route_reason: reason,
    error,
  };
}

let logs: RequestLog[] = [];
if (!EMPTY) {
  let ts = now() - 2000;
  for (let i = 0; i < 80; i++) {
    logs.push(makeLog(ts));
    ts -= Math.floor(8_000 + rnd() * 70_000);
  }
}

function series(days: number): DailyPoint[] {
  const out: DailyPoint[] = [];
  let s = 7;
  for (let i = days - 1; i >= 0; i--) {
    const d = new Date(now() - i * DAY);
    s = (s * 9301 + 49297) % 233280;
    const noise = s / 233280;
    const weekday = d.getDay();
    const weekend = weekday === 0 || weekday === 6 ? 0.45 : 1;
    const growth = 0.55 + ((days - i) / days) * 0.6;
    const req = EMPTY ? 0 : Math.round((140 + noise * 160) * weekend * growth);
    const saved_tokens = Math.round(req * (2600 + noise * 1800));
    out.push({
      date: d.toISOString().slice(0, 10),
      requests: req,
      cost_usd: +(req * (0.021 + noise * 0.012)).toFixed(2),
      saved_tokens,
      saved_usd: +(saved_tokens * 3.1e-6 + req * 0.006).toFixed(2),
    });
  }
  return out;
}

function stats(range: string): { range: string; stats: Stats; series: DailyPoint[] } {
  const days = range === "30d" ? 30 : range === "7d" ? 7 : 1;
  const ser = series(days);
  const today = ser[ser.length - 1];
  const req = ser.reduce((a, p) => a + p.requests, 0);
  const byProv = ["anthropic", "openrouter", "openai", "ollama"].map((p, i) => {
    const share = [0.62, 0.2, 0.12, 0.06][i];
    return {
      provider: p,
      requests: Math.round(req * share),
      errors: Math.round(req * share * 0.02),
      input_tokens: Math.round(req * share * 21000),
      output_tokens: Math.round(req * share * 900),
      cost_usd: +(ser.reduce((a, x) => a + x.cost_usd, 0) * [0.78, 0.07, 0.15, 0][i]).toFixed(2),
    };
  });
  return {
    range,
    stats: {
      requests: range === "today" ? today.requests : req,
      errors: Math.round(req * 0.021),
      input_tokens: req * 21_400,
      output_tokens: req * 880,
      cost_usd: +ser.reduce((a, p) => a + p.cost_usd, 0).toFixed(2),
      saved_tokens: ser.reduce((a, p) => a + p.saved_tokens, 0),
      saved_usd: +ser.reduce((a, p) => a + p.saved_usd, 0).toFixed(2),
      avg_latency_ms: EMPTY ? 0 : 2140,
      by_provider: EMPTY ? [] : byProv,
    },
    series: range === "today" ? series(7) : ser,
  };
}

function providersView(): ProviderView[] {
  return PROVIDERS.map((p) => ({
    ...p,
    accounts: accounts.filter((a) => a.provider === p.id).map((a) => ({ ...a, health: health(a) })),
  }));
}

function models(): ModelEntry[] {
  // Same order and shape as the server: profiles first, then the catalog.
  const out: ModelEntry[] = [];
  const enabled = (prov: string) => accounts.some((a) => a.provider === prov && a.enabled);
  for (const pr of profiles.profiles) {
    const caps = new Set<ModelInfo["caps"][number]>();
    let available = false;
    for (const t of pr.tiers.flatMap((x) => x.targets)) {
      const i = t.indexOf("/");
      const prov = t.slice(0, i);
      if (!enabled(prov)) continue;
      available = true;
      for (const c of priceOf(prov, t.slice(i + 1))?.caps ?? []) caps.add(c);
    }
    out.push({
      id: `hub/${pr.id}`,
      provider: "hub",
      name: pr.description || undefined,
      context: 0,
      input_per_mtok: 0,
      output_per_mtok: 0,
      caps: [...caps],
      available,
    });
  }
  for (const p of PROVIDERS) {
    const has = enabled(p.id);
    for (const mm of p.models)
      out.push({
        id: `${p.id}/${mm.id}`,
        provider: p.id,
        name: mm.name,
        context: mm.context,
        max_output: mm.max_output,
        input_per_mtok: mm.input_per_mtok,
        output_per_mtok: mm.output_per_mtok,
        caps: mm.caps,
        available: has,
      });
  }
  return out;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const clone = <T,>(x: T): T => JSON.parse(JSON.stringify(x)) as T;

export async function mockRequest<T>(method: string, path: string, body?: unknown): Promise<T> {
  await sleep(120 + Math.random() * 180);
  const url = new URL(path, "http://mock");
  const p = url.pathname;
  const seg = p.split("/").filter(Boolean); // ["api", ...]
  const res = (x: unknown) => clone(x) as T;

  if (method === "GET" && p === "/api/status") {
    const st: Status = {
      version: "0.1.0",
      host: "127.0.0.1",
      port: 31391,
      base_url: "http://127.0.0.1:31391",
      uptime_s: 3 * 3600 + 1240,
      default_profile: profiles.default_profile,
      squeeze_enabled: settings.squeeze.enabled,
      secrets_backend: "keychain",
      api_key: "sk-hub-mock7Qp2xV9kLm4Zr8TnB3wYc6Hd1Fs5Ga0",
    };
    return res(st);
  }
  if (method === "GET" && p === "/api/stats") return res(stats(url.searchParams.get("range") ?? "today"));
  if (method === "GET" && p === "/api/requests")
    return res(logs.slice(0, Number(url.searchParams.get("limit") ?? 100)));
  if (method === "GET" && p === "/api/providers") return res(providersView());
  if (method === "GET" && p === "/api/models") return res(models());
  if (method === "GET" && p === "/api/profiles") return res(profiles);
  if (method === "PUT" && p === "/api/profiles") {
    const doc = body as ProfilesDoc;
    if (!doc.profiles.some((x) => x.id === doc.default_profile))
      throw new ApiError(400, `default_profile "${doc.default_profile}" does not exist`);
    profiles = clone(doc);
    return res(profiles);
  }
  if (method === "GET" && p === "/api/settings") return res(settings);
  if (method === "PUT" && p === "/api/settings") {
    settings = clone(body as Settings);
    return res(settings);
  }
  if (method === "GET" && p === "/api/clients") return res(clients);
  if (seg[1] === "clients" && method === "POST") {
    const c = clients.find((x) => x.id === seg[2]);
    if (!c) throw new ApiError(404, "unknown client");
    const connect = seg[3] === "connect";
    c.connected = connect;
    return res({
      client: c.id,
      changed_files: c.config_path ? [c.config_path] : [],
      backups: connect && c.config_path ? [`${c.config_path}.9aihub.bak`] : [],
      message: connect ? `${c.name} now routes through 9AIHub.` : `${c.name} restored from backup.`,
    });
  }
  if (seg[1] === "custom-providers" && method === "POST" && !seg[2]) {
    const b = body as NewCustomProvider;
    if (!b.name?.trim()) throw new ApiError(400, "name must not be empty");
    if (!/^https?:\/\/[^/]/.test(b.base_url ?? "")) throw new ApiError(400, "base_url must be an http:// or https:// URL");
    if (!b.models?.length) throw new ApiError(400, "add at least one model id");
    const slug =
      b.name
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-+|-+$/g, "")
        .slice(0, 40) || "endpoint";
    let id = `custom-${slug}`;
    for (let n = 2; PROVIDERS.some((x) => x.id === id); n++) id = `custom-${slug}-${n}`;
    const key = b.api_key?.trim();
    const prov: ProviderDef = {
      id,
      name: b.name.trim(),
      wire: b.wire,
      base_url: b.base_url.replace(/\/+$/, "").replace(/\/v1$/, ""),
      tier: "custom",
      key_url: null,
      docs: null,
      auth_kind: key ? (b.wire === "anthropic-messages" ? "header" : "bearer") : "none",
      open_catalog: true,
      custom: true,
      models: b.models.map((x) => m(x.id, x.context ?? 128_000, x.input_per_mtok ?? 0, x.output_per_mtok ?? 0, ["tools", "streaming"])),
    };
    PROVIDERS = [...PROVIDERS, prov];
    const a: Account = { id: `acc_${uid()}`, provider: id, label: prov.name, enabled: true, created_at_ms: now() };
    accounts = [...accounts, a];
    return res({ provider: prov, account: a });
  }
  if (seg[1] === "custom-providers" && method === "DELETE") {
    const id = seg[2] ?? "";
    if (!id.startsWith("custom-")) throw new ApiError(400, "only custom endpoints can be deleted");
    if (!PROVIDERS.some((x) => x.id === id)) throw new ApiError(404, `unknown provider: ${id}`);
    PROVIDERS = PROVIDERS.filter((x) => x.id !== id);
    accounts = accounts.filter((a) => a.provider !== id);
    return undefined as T;
  }
  if (seg[1] === "providers" && seg[3] === "accounts" && method === "POST") {
    const b = body as { label: string; api_key?: string; base_url?: string };
    if (!b.label?.trim()) throw new ApiError(400, "label is required");
    const prov = PROVIDERS.find((x) => x.id === seg[2]);
    if (!prov) throw new ApiError(404, "unknown provider");
    if (prov.auth_kind !== "none" && !b.api_key?.trim()) throw new ApiError(400, "api_key is required");
    const a: Account = {
      id: `acc_${uid()}`,
      provider: prov.id,
      label: b.label.trim(),
      enabled: true,
      base_url: b.base_url || undefined,
      created_at_ms: now(),
    };
    accounts = [...accounts, a];
    return res(a);
  }
  if (seg[1] === "accounts") {
    const a = accounts.find((x) => x.id === seg[2]);
    if (!a) throw new ApiError(404, "unknown account");
    if (method === "PATCH") {
      const b = body as Partial<Account> & { api_key?: string };
      if (b.label !== undefined) a.label = b.label;
      if (b.enabled !== undefined) a.enabled = b.enabled;
      if (b.base_url !== undefined) a.base_url = b.base_url || undefined;
      return res(a);
    }
    if (method === "DELETE") {
      accounts = accounts.filter((x) => x.id !== a.id);
      return undefined as T;
    }
    if (method === "POST" && seg[3] === "test") {
      await sleep(600);
      const prov = PROVIDERS.find((x) => x.id === a.provider)!;
      const model = (body as { model?: string })?.model ?? prov.models[prov.models.length - 1].id;
      if (cooldownUntil[a.id] && cooldownUntil[a.id] > now())
        return res({ ok: false, latency_ms: 212, model, error: lastErrors[a.id] });
      return res({ ok: true, latency_ms: Math.floor(250 + Math.random() * 500), model });
    }
  }
  throw new ApiError(404, `mock: no route for ${method} ${p}`);
}

/** Emits a fake request every few seconds and health every 5s. */
export function mockSubscribe(on: (e: HubEvent) => void): () => void {
  if (EMPTY) return () => {};
  let alive = true;
  const tick = () => {
    if (!alive) return;
    const log = makeLog(now());
    logs = [log, ...logs].slice(0, 500);
    on({ type: "request", data: clone(log) });
    setTimeout(tick, 2500 + Math.random() * 4000);
  };
  const t = setTimeout(tick, 1500);
  const h = setInterval(() => on({ type: "health", data: accounts.map(health) }), 5000);
  return () => {
    alive = false;
    clearTimeout(t);
    clearInterval(h);
  };
}

/* ---------------- Chat (`POST /v1/chat/completions`, stream) ---------------- */

type MockPart = { type: string; text?: string };
interface MockChatBody {
  model?: string;
  messages?: { role: string; content: string | MockPart[] }[];
}

const MOCK_CODE_ANSWER = `Here's a small, dependency-free **token bucket** in Rust. It refills lazily on each call, so there's no background thread:

\`\`\`rust
use std::time::Instant;

pub struct TokenBucket {
    capacity: f64,
    tokens: f64,
    refill_per_sec: f64,
    last: Instant,
}

impl TokenBucket {
    pub fn new(capacity: f64, refill_per_sec: f64) -> Self {
        Self { capacity, tokens: capacity, refill_per_sec, last: Instant::now() }
    }

    /// Take \`n\` tokens if available.
    pub fn try_take(&mut self, n: f64) -> bool {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.refill_per_sec).min(self.capacity);
        self.last = now;
        if self.tokens >= n {
            self.tokens -= n;
            true
        } else {
            false
        }
    }
}
\`\`\`

A few notes:

- Use \`f64\` tokens so fractional refills don't get lost between calls.
- Wrap it in a \`Mutex\` (or one bucket per worker) if several threads share it.
- For per-key limits, keep a \`HashMap<String, TokenBucket>\` and evict idle keys.`;

const MOCK_IMAGE_ANSWER = `This is a **bar chart of daily spend** over the last week:

| Day | Spend | Note |
| --- | ---: | --- |
| Mon | $1.20 | baseline |
| Thu | $3.85 | peak, mostly \`claude-sonnet-4-5\` |
| Sun | $0.40 | weekend |

The Thursday spike lines up with the fallback burst in your logs. Routing that traffic through \`hub/cheap\` would have cut it by roughly **60%**.`;

const MOCK_PLAIN_ANSWER = `Good question. In short:

1. **\`hub/best\`** tries the strongest models first and only falls back on failure.
2. **\`hub/balanced\`** spends paid keys first, then cheap open models, then local ones.
3. **\`hub/cheap\`** starts with the cheapest capable model.

Pick a profile when you want resilience, or a specific model when you need exact behaviour. You can switch at any time from the model picker; each message footer shows which model actually answered.`;

/** Fake streaming completion with the same headers and SSE framing as the real proxy. */
export async function mockChatCompletion(body: unknown, signal?: AbortSignal): Promise<Response> {
  await sleep(160);
  const b = (body ?? {}) as MockChatBody;
  const model = b.model ?? "hub/balanced";
  const last = [...(b.messages ?? [])].reverse().find((x) => x.role === "user");
  const parts: MockPart[] = typeof last?.content === "string" ? [{ type: "text", text: last.content }] : (last?.content ?? []);
  const text = parts.map((x) => x.text ?? "").join(" ").toLowerCase();
  const hasImage = parts.some((x) => x.type === "image_url");

  if (/\b(fail|error)\b/.test(text)) {
    const err = {
      error: {
        message:
          "all targets failed: anthropic/claude-sonnet-4-5: 429 rate_limit_error (cooling down 47s); openai/gpt-5: 503 upstream overloaded",
        type: "api_error",
      },
    };
    return new Response(JSON.stringify(err), { status: 502, headers: { "content-type": "application/json" } });
  }

  // Profiles fall back once (the first Anthropic account is cooling down in the mock).
  let route = model;
  let attempts = 1;
  if (model.startsWith("hub/")) {
    const pr = profiles.profiles.find((x) => x.id === model.slice(4));
    const targets = pr?.tiers.flatMap((t) => t.targets) ?? [];
    route = targets[1] ?? targets[0] ?? "openai/gpt-5";
    attempts = 2;
  }
  const answer = hasImage
    ? MOCK_IMAGE_ANSWER
    : /code|rust|function|implement|write|limit/.test(text)
      ? MOCK_CODE_ANSWER
      : MOCK_PLAIN_ANSWER;
  const promptText = JSON.stringify(b.messages ?? []).replace(/data:image\/[^"]+/g, "");
  const images = (b.messages ?? []).flatMap((x) => (typeof x.content === "string" ? [] : x.content)).filter((x) => x.type === "image_url").length;
  const promptTokens = Math.round(promptText.length / 4) + images * 1100;
  const completionTokens = Math.round(answer.length / 3.6);

  const enc = new TextEncoder();
  const frame = (o: unknown) => enc.encode(`data: ${JSON.stringify(o)}\n\n`);
  const id = `chatcmpl-mock${uid()}`;
  const stream = new ReadableStream<Uint8Array>({
    async start(ctrl) {
      const aborted = () => signal?.aborted ?? false;
      await sleep(380);
      ctrl.enqueue(frame({ id, object: "chat.completion.chunk", model: route, choices: [{ index: 0, delta: { role: "assistant", content: "" } }] }));
      for (let i = 0; i < answer.length; ) {
        if (aborted()) {
          ctrl.error(new DOMException("Aborted", "AbortError"));
          return;
        }
        const n = 3 + Math.floor(Math.random() * 6);
        ctrl.enqueue(frame({ id, object: "chat.completion.chunk", model: route, choices: [{ index: 0, delta: { content: answer.slice(i, i + n) } }] }));
        i += n;
        await sleep(14);
      }
      ctrl.enqueue(frame({ id, object: "chat.completion.chunk", model: route, choices: [{ index: 0, delta: {}, finish_reason: "stop" }] }));
      ctrl.enqueue(frame({ id, object: "chat.completion.chunk", model: route, choices: [], usage: { prompt_tokens: promptTokens, completion_tokens: completionTokens, total_tokens: promptTokens + completionTokens } }));
      ctrl.enqueue(enc.encode("data: [DONE]\n\n"));
      ctrl.close();
    },
  });
  return new Response(stream, {
    status: 200,
    headers: { "content-type": "text/event-stream", "x-9aihub-route": route, "x-9aihub-attempts": String(attempts) },
  });
}
