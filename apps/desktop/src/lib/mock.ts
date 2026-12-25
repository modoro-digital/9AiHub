// In-memory fake hub for `VITE_MOCK=1`. Stateful: mutations persist for the session.
// Append `?empty=1` to the URL to see the first-run onboarding state.
import { ApiError, type HubEvent } from "./api";
import { mockAccountsRequest, mockKeyOf, NO_ROUTE } from "./mockAccounts";
import { mockDecisionRequest } from "./mockDecision";
import { mockGuardRequest } from "./mockGuard";
import { mockComboModels, mockQuotaHealth, mockQuotaRequest, redactQuota } from "./mockQuota";
import { flowOf, mockBreakdown, mockStats, mockTopology } from "./mockUsage";
import type {
  CatalogStatus,
  QuotaDoc,
  BridgeView,
  Account,
  AccountHealth,
  ClientDetails,
  ClientInfo,
  ConnectOptions,
  Dimension,
  ModelEntry,
  ModelInfo,
  ModelSlot,
  NewCustomProvider,
  ProfilesDoc,
  ProviderView,
  RequestLog,
  Settings,
  ShareState,
  Status,
} from "./types";

const STATS_RANGES = ["today", "24h", "7d", "30d", "90d", "all"];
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
      m("gemini-3.8-flash", 1_048_576, 0.75, 3.75, ["tools", "vision", "streaming", "thinking"], "Gemini 3.8 Flash"),
      m("gemini-3.5-flash-lite", 1_048_576, 0.3, 2.5, ["tools", "vision", "streaming"], "Gemini 3.5 Flash-Lite"),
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
      m("z-ai/glm-5.3:free", 1_048_576, 0, 0, ["tools", "streaming", "thinking"], "GLM-5.3 (free)"),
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
      ["lmstudio", "LM Studio (local)", "http://127.0.0.1:1234", "https://lmstudio.ai/docs/developer/openai-compat"],
      ["vllm", "vLLM (local)", "http://127.0.0.1:8000", "https://docs.vllm.ai"],
      ["llamacpp", "llama.cpp server (local)", "http://127.0.0.1:9931", "https://github.com/ggml-org/llama.cpp"],
      ["jan", "Jan (local)", "http://127.0.0.1:1337", "https://docs.jan.ai/desktop/api-server"],
    ] as const
  ).map(
    ([id, name, base_url, docs]): ProviderDef => ({
      id,
      name,
      wire: "openai-chat",
      base_url,
      tier: "local",
      key_url: null,
      docs,
      auth_kind: "none",
      open_catalog: true,
      models: [],
    }),
  ),
  ...(
    [
      // id, name, tier, base, models: [id, ctx, in, out]
      ["deepseek", "DeepSeek", "cheap", "https://api.deepseek.com", [["deepseek-chat", 128_000, 0.28, 0.42], ["deepseek-reasoner", 128_000, 0.28, 0.42]]],
      ["xai", "xAI", "paid", "https://api.x.ai", [["grok-4", 256_000, 3, 15], ["grok-code-fast-1", 256_000, 0.2, 1.5]]],
      ["mistral", "Mistral AI", "paid", "https://api.mistral.ai", [["mistral-large-latest", 128_000, 2, 6], ["devstral-medium", 128_000, 0.4, 2], ["codestral-latest", 256_000, 0.3, 0.9]]],
      ["cohere", "Cohere", "free", "https://api.cohere.ai/compatibility", [["command-a-plus-05-2026", 128_000, 0, 0]]],
      ["groq", "Groq", "cheap", "https://api.groq.com/openai", [["openai/gpt-oss-120b", 131_072, 0.33, 0.71], ["qwen/qwen3.8-27b", 131_072, 0.8, 4]]],
      ["together", "Together AI", "cheap", "https://api.together.xyz", [["Qwen/Qwen3-Coder-480B-A35B-Instruct-FP8", 262_144, 2, 2], ["deepseek-ai/DeepSeek-V3.1", 131_072, 0.6, 1.7]]],
      ["fireworks", "Fireworks AI", "cheap", "https://api.fireworks.ai/inference", [["accounts/fireworks/models/kimi-k2-instruct", 131_072, 0.6, 2.5], ["accounts/fireworks/models/glm-4p6", 202_752, 0.55, 2.19]]],
      ["cerebras", "Cerebras", "cheap", "https://api.cerebras.ai", [["qwen-3.8-27b", 131_072, 0.99, 1.49], ["gpt-oss-120b", 131_072, 0.35, 0.75]]],
      ["nvidia", "NVIDIA NIM", "free", "https://integrate.api.nvidia.com", [["moonshotai/kimi-k3", 1_048_576, 0, 0], ["deepseek-ai/deepseek-v4-pro", 1_000_000, 0, 0], ["z-ai/glm-5.3", 1_048_576, 0, 0]]],
      ["nebius", "Nebius AI Studio", "cheap", "https://api.studio.nebius.com", [["Qwen/Qwen3-Coder-480B-A35B-Instruct", 262_144, 0.4, 1.8], ["deepseek-ai/DeepSeek-V3-0324", 163_840, 0.5, 1.5]]],
      ["siliconflow", "SiliconFlow", "cheap", "https://api.siliconflow.com", [["Qwen/Qwen3-Coder-480B-A35B-Instruct", 262_144, 0.25, 1], ["zai-org/GLM-4.6", 202_752, 0.5, 1.9]]],
      ["hyperbolic", "Hyperbolic", "cheap", "https://api.hyperbolic.xyz", [["Qwen/Qwen3-Coder-480B-A35B-Instruct", 262_144, 2, 2], ["deepseek-ai/DeepSeek-V3", 131_072, 0.25, 0.25]]],
      ["moonshot", "Moonshot (Kimi)", "cheap", "https://api.moonshot.ai", [["kimi-k2-0905-preview", 262_144, 0.6, 2.5], ["kimi-k2-turbo-preview", 262_144, 1.15, 8]]],
      ["zai", "Z.ai (GLM)", "cheap", "https://api.z.ai/api/paas", [["glm-4.6", 202_752, 0.6, 2.2], ["glm-4.5-air", 131_072, 0.2, 1.1]]],
      ["minimax", "MiniMax", "cheap", "https://api.minimax.io", [["MiniMax-M2", 204_800, 0.3, 1.2]]],
      ["dashscope", "Alibaba Cloud (Qwen)", "cheap", "https://dashscope-intl.aliyuncs.com/compatible-mode", [["qwen3-coder-plus", 1_000_000, 1, 5], ["qwen3-max", 262_144, 1.2, 6]]],
      ["chutes", "Chutes", "cheap", "https://llm.chutes.ai", [["deepseek-ai/DeepSeek-V3.1", 163_840, 0.2, 0.8], ["zai-org/GLM-4.6", 202_752, 0.4, 1.75]]],
      ["sambanova", "SambaNova Cloud", "free", "https://api.sambanova.ai", [["gpt-oss-120b", 128_000, 0, 0], ["gemma-4-31B-it", 128_000, 0, 0]]],
      ["requesty", "Requesty", "paid", "https://router.requesty.ai", [["google/gemma-4-31b-it", 128_000, 0, 0], ["openai/gpt-6-luna", 1_050_000, 0.1, 0.5]]],
      ["vercel", "Vercel AI Gateway", "paid", "https://ai-gateway.vercel.sh", [["google/gemini-helium", 1_048_576, 1.5, 7.5], ["mistral/mistral-5-flash", 1_000_000, 0.21, 0.6]]],
      ["huggingface", "Hugging Face Inference Providers", "paid", "https://router.huggingface.co", [["deepseek-ai/DeepSeek-V4.1-Flash:novita", 1_000_000, 0.3, 1.2]]],
      ["deepinfra", "DeepInfra", "cheap", "https://api.deepinfra.com/v1/openai", [["deepseek-ai/DeepSeek-V4-Pro-0813", 1_048_576, 1.3, 2.6], ["tencent/Hy4-flash", 1_048_576, 0.07, 0.281]]],
      ["novita", "Novita AI", "cheap", "https://api.novita.ai/openai", [["deepseek/deepseek-v4.1-flash", 1_000_000, 0.3, 1.2], ["qwen/qwen4-35b-a3b", 1_000_000, 0.057, 0.339]]],
      ["inception", "Inception (Mercury)", "cheap", "https://api.inceptionlabs.ai", [["mercury-3", 1_000_000, 0.1, 0.35]]],
      ["ai21", "AI21 Labs (Jamba)", "paid", "https://api.ai21.com/studio", [["jamba-large", 256_000, 2, 8], ["jamba-mini", 256_000, 0.2, 0.4]]],
      ["upstage", "Upstage (Solar)", "cheap", "https://api.upstage.ai", [["solar-pro4", 512_000, 0.3, 1.2], ["solar-mini-4-5", 512_000, 0.1, 0.4]]],
      ["scaleway", "Scaleway Generative APIs", "cheap", "https://api.scaleway.ai", [["qwen3.8-27b", 256_000, 0.6, 3.3], ["gpt-oss-120b", 128_000, 0.15, 0.6]]],
      ["ovhcloud", "OVHcloud AI Endpoints", "cheap", "https://oai.endpoints.kepler.ai.cloud.ovh.net", [["Qwen3.8-27B", 262_144, 0.47, 3.19], ["gpt-oss-120b", 131_072, 0.09, 0.47]]],
      ["baseten", "Baseten Model APIs", "cheap", "https://inference.baseten.co", [["zai-org/GLM-5.3", 1_000_000, 1.4, 4.4]]],
      ["featherless", "Featherless", "paid", "https://api.featherless.ai", [["zai-org/GLM-5.3", 256_000, 1.4, 4.4]]],
      ["stepfun", "StepFun", "cheap", "https://api.stepfun.ai", [["step-3.7-flash", 256_000, 0.2, 1.15]]],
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

// Official free tiers (mirrors the `[free_tier]` blocks in /providers/*.toml).
const FREE_TIERS: Record<string, Pick<ProviderView, "free_tier" | "signup_url">> = {
  gemini: {
    signup_url: "https://aistudio.google.com",
    free_tier: {
      available: true,
      notes: "AI Studio keys without billing; per-model daily caps shown in AI Studio (about 20 req/day on 3.8 Flash)",
      docs_url: "https://ai.google.dev/gemini-api/docs/rate-limits",
      models: ["gemini-3.8-flash", "gemini-3.5-flash-lite"],
    },
  },
  groq: {
    signup_url: "https://console.groq.com",
    free_tier: {
      available: true,
      notes: "Free plan: 10 RPM, 100 req/day, 8K TPM, 200K tokens/day per model",
      docs_url: "https://console.groq.com/docs/rate-limits",
      models: ["openai/gpt-oss-120b", "qwen/qwen3.8-27b"],
    },
  },
  cerebras: {
    signup_url: "https://cloud.cerebras.ai",
    free_tier: {
      available: true,
      notes: "Free trial: 1M tokens/day on GPT-OSS 120B; Qwen 3.8 27B at 300 RPM; smaller context",
      docs_url: "https://inference-docs.cerebras.ai/support/rate-limits",
      models: ["gpt-oss-120b", "qwen-3.8-27b"],
    },
  },
  openrouter: {
    signup_url: "https://openrouter.ai",
    free_tier: {
      available: true,
      notes: ":free model variants: 50 req/day, 1,000 req/day after buying $10 of credits",
      docs_url: "https://openrouter.ai/docs/faq",
      models: ["z-ai/glm-5.3:free"],
    },
  },
  nvidia: {
    signup_url: "https://build.nvidia.com",
    free_tier: {
      available: true,
      notes: "API Catalog trial: no per-token charge, about 40 RPM; for prototyping under the trial terms",
      docs_url: "https://docs.api.nvidia.com/nim/reference/llm-apis",
      models: ["moonshotai/kimi-k3", "deepseek-ai/deepseek-v4-pro", "z-ai/glm-5.3"],
    },
  },
  cohere: {
    signup_url: "https://dashboard.cohere.com",
    free_tier: {
      available: true,
      notes: "Command A+ is free on trial and production keys until rate limits; trial keys are not for production",
      docs_url: "https://docs.cohere.com/docs/command-a-plus",
      models: ["command-a-plus-05-2026"],
    },
  },
  sambanova: {
    signup_url: "https://cloud.sambanova.ai",
    free_tier: {
      available: true,
      notes: "No payment method linked: 20 RPM, 20 req/day, 200K tokens/day per model",
      docs_url: "https://docs.sambanova.ai/docs/en/models/rate-limits",
      models: ["gpt-oss-120b", "gemma-4-31B-it"],
    },
  },
  requesty: {
    signup_url: "https://app.requesty.ai",
    free_tier: {
      available: true,
      notes: "Free models need no card or balance; daily request limit per account, each free model expires",
      docs_url: "https://docs.requesty.ai/quickstart",
      models: ["google/gemma-4-31b-it"],
    },
  },
  vercel: {
    signup_url: "https://vercel.com/signup",
    free_tier: {
      available: true,
      notes: "Monthly free credits on a subset of models, rate limited per model; ends when you buy credits",
      docs_url: "https://vercel.com/docs/ai-gateway/pricing",
    },
  },
  scaleway: {
    signup_url: "https://www.scaleway.com/en/generative-apis/",
    free_tier: {
      available: true,
      notes: "First 1,000,000 tokens free, then pay-as-you-go",
      docs_url: "https://www.scaleway.com/en/pricing/model-as-a-service/",
    },
  },
  ai21: {
    signup_url: "https://www.ai21.com",
    free_tier: {
      available: true,
      notes: "$10 trial credit for new accounts, valid for 3 months",
      docs_url: "https://docs.ai21.com/docs/usage-cost",
    },
  },
};
PROVIDERS = PROVIDERS.map((p) => ({ ...p, ...FREE_TIERS[p.id] }));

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
    ...(a.enabled ? mockQuotaHealth(a.id) : {}),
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
      id: "subscription",
      description: "Your Claude/ChatGPT/Gemini plans via their official CLIs first (local only), then paid keys.",
      tiers: [
        { name: "Subscription", targets: ["claude-cli/default", "codex-cli/default", "gemini-cli/default"] },
        { name: "Paid", targets: ["anthropic/claude-sonnet-4-5", "openai/gpt-5"], daily_budget_usd: 10 },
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
    {
      id: "free",
      description:
        "Official free tiers only (Gemini, Groq, Cerebras, NVIDIA, OpenRouter :free, Cohere, SambaNova, Requesty), strongest coding models first, then local models. Usage is costed at $0.",
      tiers: [
        {
          name: "free",
          targets: [
            "nvidia/moonshotai/kimi-k3",
            "nvidia/deepseek-ai/deepseek-v4-pro",
            "openrouter/z-ai/glm-5.3:free",
            "nvidia/z-ai/glm-5.3",
            "gemini/gemini-3.8-flash",
            "cerebras/qwen-3.8-27b",
            "groq/qwen/qwen3.8-27b",
            "cohere/command-a-plus-05-2026",
            "cerebras/gpt-oss-120b",
            "groq/openai/gpt-oss-120b",
            "sambanova/gpt-oss-120b",
            "requesty/google/gemma-4-31b-it",
            "gemini/gemini-3.5-flash-lite",
          ],
        },
        { name: "local", targets: ["ollama/qwen2.5-coder:14b", "ollama/llama3.1:8b"] },
      ],
    },
  ],
};

const BRIDGE_TERMS = {
  claude: "https://code.claude.com/docs/en/legal-and-compliance",
  codex: "https://openai.com/policies/terms-of-use/",
  gemini: "https://developers.google.com/gemini-code-assist/resources/privacy-notice-gemini-code-assist-individuals",
};
const bridge = (
  id: string,
  name: string,
  vendor: "claude" | "codex" | "gemini",
  command: string,
  login: string,
  models: string[],
  o: Partial<BridgeView> = {},
): BridgeView => ({
  id,
  name,
  vendor,
  cli_name: name,
  command,
  login,
  terms_url: BRIDGE_TERMS[vendor],
  docs: "https://github.com/9aihub/9aihub/blob/main/docs/cli-bridge.md",
  models,
  enabled: false,
  max_concurrency: 2,
  timeout_secs: 300,
  tools: "skip",
  command_override: false,
  running: 0,
  detected: {},
  health: null,
  ...o,
});
let bridges: BridgeView[] = EMPTY
  ? []
  : [
      bridge("claude-cli", "Claude Code", "claude", "claude", "claude login", ["default", "sonnet", "opus", "haiku"], {
        enabled: true,
        running: 1,
        detected: { path: "/Users/you/.local/bin/claude", version: "2.1.4 (Claude Code)" },
        health: {
          account_id: "bridge:claude-cli",
          provider: "claude-cli",
          state: "ok",
          cooldown_ms: 0,
          latency_ms_ewma: 4120,
          successes: 37,
          failures: 1,
        },
      }),
      bridge("codex-cli", "Codex", "codex", "codex", "codex login", ["default"], {
        detected: { path: "/opt/homebrew/bin/codex", version: "codex-cli 0.77.0" },
      }),
      bridge("gemini-cli", "Gemini CLI", "gemini", "gemini", "gemini", ["default", "pro", "flash"], {
        detected: { error: "`gemini` not found on PATH" },
      }),
    ];

let settings: Settings = {
  squeeze: { enabled: true, min_chars: 400, max_chars: 24_000, exempt_tools: ["notebook_read"] },
  retention_days: 30,
  model_map: {
    "claude-3-5-sonnet-latest": "hub/balanced",
    "gpt-4o": "openai/gpt-5-mini",
  },
};

const MOCK_BASE = "http://127.0.0.1:31391";
const MOCK_KEY = "sk-hub-mock7Qp2xV9kLm4Zr8TnB3wYc6Hd1Fs5Ga0";

type MockClient = ClientInfo & { protocol: "anthropic" | "openai"; slots: Omit<ModelSlot, "value" | "managed">[] };
const slot = (key: string, label: string, description: string, setting: string, def: string | null = null) => ({
  key,
  label,
  description,
  setting,
  default: def,
});
const mc = (
  id: string,
  name: string,
  description: string,
  o: Partial<MockClient> & { mode: "auto" | "manual" },
): MockClient => ({
  id,
  name,
  description,
  detected: false,
  connected: false,
  config_path: null,
  instructions: "",
  docs_url: "https://github.com/9aihub/9aihub/blob/main/docs/clients.md",
  mappable: !!o.slots?.length,
  protocol: "openai",
  slots: [],
  ...o,
});

const clients: MockClient[] = [
  mc("claude-code", "Claude Code", "Anthropic's terminal coding agent. Map its Opus, Sonnet and Haiku tiers to any 9AIHub model.", {
    mode: "auto",
    detected: true,
    connected: !EMPTY,
    protocol: "anthropic",
    config_path: "~/.claude/settings.json",
    docs_url: "https://code.claude.com/docs/en/llm-gateway-connect",
    slots: [
      slot("opus", "Opus", "Most capable tier: the `opus` alias and plan mode.", "env.ANTHROPIC_DEFAULT_OPUS_MODEL"),
      slot("sonnet", "Sonnet", "Everyday tier: the `sonnet` alias and the usual default.", "env.ANTHROPIC_DEFAULT_SONNET_MODEL"),
      slot("haiku", "Haiku", "Fast tier: the `haiku` alias and background tasks.", "env.ANTHROPIC_DEFAULT_HAIKU_MODEL"),
      slot("subagent", "Subagents", "Model used by subagents (Task tool).", "env.CLAUDE_CODE_SUBAGENT_MODEL"),
      slot("model", "Startup model", "Model new sessions start on (otherwise Claude Code picks one).", "env.ANTHROPIC_MODEL"),
    ],
  }),
  mc("codex", "Codex CLI", "OpenAI's coding agent for the terminal, via 9AIHub's Responses API (/v1/responses).", {
    mode: "auto",
    detected: true,
    config_path: "~/.codex/config.toml",
    docs_url: "https://developers.openai.com/codex/config-advanced",
    slots: [slot("model", "Model", "Model Codex sends (top-level `model`); any hub/* profile or provider/model.", "model", "hub/balanced")],
  }),
  mc("opencode", "OpenCode", "Open-source terminal agent. 9AIHub becomes a provider with a main and a small model.", {
    mode: "auto",
    detected: true,
    config_path: "~/.config/opencode/opencode.json",
    docs_url: "https://opencode.ai/v1/docs/providers",
    slots: [
      slot("model", "Main model", "Default model for the agent.", "model", "hub/balanced"),
      slot("small_model", "Small model", "Lightweight tasks such as session titles.", "small_model"),
    ],
  }),
  mc("qwen-code", "Qwen Code", "Qwen's open-source CLI agent, set up as an OpenAI-compatible model provider.", {
    mode: "auto",
    config_path: "~/.qwen/settings.json",
    docs_url: "https://qwenlm.github.io/qwen-code-docs/en/users/configuration/model-providers/",
    slots: [slot("model", "Model", "Default model (`model.name`), added under modelProviders.openai.", "model.name", "hub/balanced")],
  }),
  mc("droid", "Factory Droid", "Factory's agent CLI. Adds up to three 9AIHub custom models (BYOK) to its model picker.", {
    mode: "auto",
    protocol: "anthropic",
    config_path: "~/.factory/settings.json",
    docs_url: "https://docs.factory.ai/model-independence/byok",
    slots: [
      slot("primary", "Primary", "Custom model “9AIHub · <model>” in Droid's /model picker.", "customModels[id=9aihub-primary]", "hub/balanced"),
      slot("fast", "Fast", "Optional second custom model, e.g. a cheap profile.", "customModels[id=9aihub-fast]"),
      slot("strong", "Strong", "Optional third custom model, e.g. hub/best.", "customModels[id=9aihub-strong]"),
    ],
  }),
  mc("deepseek-harness", "DeepSeek Harness", "DeepSeek's open-source agent harness (dsh). Its DeepSeek route talks Anthropic Messages to 9AIHub.", {
    mode: "auto",
    detected: true,
    protocol: "anthropic",
    config_path: "~/.dsh/.env",
    docs_url: "https://github.com/deepseek-ai/deepseek-harness/blob/main/packages/llm/llm-deepseek/README.md",
  }),
  mc("cline", "Cline", "Autonomous coding agent for VS Code, via its OpenAI Compatible provider.", {
    mode: "manual",
    detected: true,
    docs_url: "https://docs.cline.bot/provider-config/openai-compatible",
  }),
  mc("kilo-code", "Kilo Code", "Open-source agent for VS Code and JetBrains, via a custom OpenAI Compatible provider.", {
    mode: "manual",
    docs_url: "https://kilo.ai/docs/providers/openai-compatible",
  }),
  mc("roo-code", "Roo Code", "Multi-mode coding agent for VS Code, via its OpenAI Compatible provider.", {
    mode: "manual",
    docs_url: "https://docs.roocode.com/providers/openai-compatible",
  }),
  mc("continue", "Continue", "Open-source IDE assistant. Add 9AIHub as a model in config.yaml.", {
    mode: "manual",
    detected: true,
    connected: !EMPTY,
    config_path: "~/.continue/config.yaml",
    docs_url: "https://docs.continue.dev/customize/model-providers/top-level/openai",
  }),
  mc("zed", "Zed", "Fast collaborative editor. Its agent panel can use 9AIHub as an OpenAI-compatible provider.", {
    mode: "manual",
    config_path: "~/.config/zed/settings.json",
    docs_url: "https://zed.dev/docs/ai/use-api-access",
  }),
  mc("crush", "Crush", "Charm's glamorous terminal coding agent, via a custom completions provider.", {
    mode: "manual",
    config_path: "~/.config/crush/crushrc",
    docs_url: "https://github.com/charmbracelet/crush#custom-providers",
  }),
  mc("goose", "Goose", "Block's open-source on-machine agent, via its OpenAI provider with a custom host.", {
    mode: "manual",
    config_path: "~/.config/goose/config.yaml",
    docs_url: "https://block.github.io/goose/docs/getting-started/providers",
  }),
  mc("aider", "Aider", "AI pair programming in your terminal, via an OpenAI-compatible API base.", {
    mode: "manual",
    detected: true,
    config_path: "~/.aider.conf.yml",
    docs_url: "https://aider.chat/docs/llms/openai-compat.html",
  }),
  mc("cursor", "Cursor", "AI code editor. Its custom endpoints are called from Cursor's cloud, so a local hub can't be used.", {
    mode: "manual",
    detected: true,
  }),
];

/** Applied model overrides per client (mock of the hub-connect sidecar). */
const clientOverrides: Record<string, Record<string, string>> = EMPTY
  ? {}
  : { "claude-code": { opus: "hub/best", sonnet: "hub/balanced", haiku: "zai/glm-4.5-air" } };

function mockInstructions(c: MockClient, ov: Record<string, string>): string {
  const base = `${MOCK_BASE}/v1`;
  const model = ov.model ?? ov.primary ?? `hub/${profiles.default_profile}`;
  const json = (o: unknown) => JSON.stringify(o, null, 2);
  switch (c.id) {
    case "claude-code": {
      const env: Record<string, string> = { ANTHROPIC_BASE_URL: MOCK_BASE, ANTHROPIC_AUTH_TOKEN: MOCK_KEY };
      for (const s of c.slots) if (ov[s.key]) env[s.setting.replace(/^env\./, "")] = ov[s.key];
      return `Run \`9aihub connect claude-code\`, or merge this into ~/.claude/settings.json:\n${json({ env })}\nThen restart \`claude\` and check \`/status\` shows the Anthropic base URL ${MOCK_BASE}. (Docs: ${c.docs_url})`;
    }
    case "opencode": {
      const models: Record<string, { name: string }> = { [model]: { name: `9AIHub ${model}` } };
      if (ov.small_model) models[ov.small_model] = { name: `9AIHub ${ov.small_model}` };
      const doc: Record<string, unknown> = {
        provider: { "9aihub": { npm: "@ai-sdk/openai-compatible", name: "9AIHub", options: { baseURL: base, apiKey: MOCK_KEY }, models } },
        model: `9aihub/${model}`,
      };
      if (ov.small_model) doc.small_model = `9aihub/${ov.small_model}`;
      return `Run \`9aihub connect opencode\`, or merge this into ~/.config/opencode/opencode.json:\n${json(doc)}\n(Docs: ${c.docs_url})`;
    }
    case "qwen-code":
      return `Run \`9aihub connect qwen-code\`, or merge this into ~/.qwen/settings.json:\n${json({
        security: { auth: { selectedType: "openai" } },
        env: { NINEAIHUB_PROXY_KEY: MOCK_KEY },
        modelProviders: { openai: [{ id: model, name: `9AIHub ${model}`, baseUrl: base, envKey: "NINEAIHUB_PROXY_KEY" }] },
        model: { name: model },
      })}\n(Docs: ${c.docs_url})`;
    case "droid":
      return `Run \`9aihub connect droid\`, or add these entries to the customModels array in ~/.factory/settings.json:\n${json({
        customModels: c.slots
          .filter((s) => ov[s.key] || s.default)
          .map((s) => {
            const m = ov[s.key] ?? s.default!;
            return { id: `9aihub-${s.key}`, model: m, displayName: `9AIHub · ${m}`, provider: "anthropic", baseUrl: MOCK_BASE, apiKey: MOCK_KEY };
          }),
      })}\n(Docs: ${c.docs_url})`;
    case "deepseek-harness":
      return `Run \`9aihub connect deepseek-harness\` (or \`9aihub connect dsh\`), or add these lines to ~/.dsh/.env ($DSH_HOME/.env if you set DSH_HOME):\nDEEPSEEK_BASE_URL=${MOCK_BASE}\nDEEPSEEK_API_KEY=${MOCK_KEY}\nThen restart \`dsh web\` or the desktop app. dsh keeps its own model names (deepseek-flash, deepseek-v4-pro); 9AIHub routes them, or add a model_map such as "deepseek-*" = "hub/best". A key saved on dsh's Settings → Models page wins over this file: clear it (Clear API key). (Docs: ${c.docs_url})`;
    case "continue":
      return `Add this model to ~/.continue/config.yaml (if the file already exists, add only the entry under \`models:\`):\nname: 9AIHub\nversion: 1.0.0\nschema: v1\nmodels:\n  - name: 9AIHub ${model}\n    provider: openai\n    model: ${model}\n    apiBase: ${base}\n    apiKey: ${MOCK_KEY}\n    roles:\n      - chat\n      - edit\n      - apply\n(Docs: ${c.docs_url})`;
    case "aider":
      return `Put this in ~/.aider.conf.yml (or your repo's .aider.conf.yml):\nopenai-api-base: ${base}\nopenai-api-key: ${MOCK_KEY}\nmodel: openai/${model}\nOr: export OPENAI_API_BASE=${base} OPENAI_API_KEY=${MOCK_KEY}; aider --model openai/${model}\n(Docs: ${c.docs_url})`;
    case "cursor":
      return `Cursor is not supported in 9AIHub v0.1. Cursor sends requests for custom models ("Override OpenAI Base URL") from Cursor's own servers, not from your computer, so this hub at ${base} is not reachable from Cursor.\nUse Cline, OpenCode or Claude Code instead: they call 9AIHub directly from your machine.`;
    case "codex":
      return `Run \`9aihub connect codex\`, or add this to ~/.codex/config.toml (top-level keys above the first [table]):\nmodel_provider = "9aihub"\nmodel = "${model}"\n\n[model_providers.9aihub]\nname = "9AIHub"\nbase_url = "${base}"\nwire_api = "responses"\nexperimental_bearer_token = "${MOCK_KEY}"`;
    default:
      return `In ${c.name}, add an OpenAI Compatible provider:\n- Base URL: ${base}\n- API key: ${MOCK_KEY}\n- Model: ${model}  (or any hub/* profile, or provider/model)\n(Docs: ${c.docs_url})`;
  }
}

function clientInfo(c: MockClient): ClientInfo {
  // eslint-disable-next-line @typescript-eslint/no-unused-vars
  const { protocol, slots, ...info } = c;
  return { ...info, instructions: mockInstructions(c, {}) };
}

function clientDetails(c: MockClient): ClientDetails {
  const ov = c.connected ? (clientOverrides[c.id] ?? {}) : {};
  return {
    ...clientInfo(c),
    instructions: mockInstructions(c, ov),
    protocol: c.protocol,
    endpoint: c.protocol === "anthropic" ? MOCK_BASE : `${MOCK_BASE}/v1`,
    slots: c.slots.map((s) => ({
      ...s,
      value: ov[s.key] ?? (c.connected ? s.default : null),
      managed: c.connected && (s.key in ov || !!s.default),
    })),
    model_overrides: { ...ov },
  };
}

function overridesFrom(c: MockClient, body: unknown): Record<string, string> {
  const raw = (body as ConnectOptions | undefined)?.model_overrides ?? {};
  const out: Record<string, string> = {};
  for (const [k, v] of Object.entries(raw)) {
    if (!v?.trim()) continue;
    if (!c.slots.some((s) => s.key === k))
      throw new ApiError(400, c.slots.length ? `unknown model setting \`${k}\` for ${c.id}` : `${c.id} has no model settings to map`);
    out[k] = v.trim();
  }
  return out;
}

// ---------- request log ----------
const CLIENTS = ["claude-code", "claude-code", "claude-code", "codex", "cursor", "cline", "opencode"];
const REQUESTED = ["hub/balanced", "hub/balanced", "hub/balanced", "claude-sonnet-4-5", "hub/best", "gpt-5", "hub/cheap", "hub/subscription"];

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
  } else if (requested === "hub/subscription") {
    provider = "claude-cli";
    model = "default";
    tier = "Subscription";
    account = "bridge:claude-cli";
    reason = "hub/subscription · tier Subscription → claude-cli/default (subscription via official CLI).";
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
    ...(provider.endsWith("-cli") ? { cost_usd: 0, saved_usd: 0, billing: "subscription" } : {}),
  };
}

let logs: RequestLog[] = [];
if (!EMPTY) {
  let ts = now() - 2000;
  for (let i = 0; i < 80; i++) {
    logs.push(makeLog(ts));
    ts -= Math.floor(8_000 + rnd() * 70_000);
  }
  // Decision router (ADR-017): a routed request and the decision call's own ledger row.
  const t0 = now() - 1200;
  const base = makeLog(t0);
  logs.unshift(
    {
      ...base,
      id: uid(),
      requested_model: "auto",
      provider: "deepseek",
      model: "deepseek-chat",
      profile: "auto",
      tier: "easy",
      status: 200,
      attempts: 1,
      error: null,
      route_reason:
        "decision: easy (confidence 0.93, laya:en, 41 ms); combo 'auto' (decision); auto/easy #1: deepseek/deepseek-chat via 'Personal'",
    },
    {
      ...base,
      id: uid(),
      ts_ms: t0 - 60,
      client_format: "decision",
      client: null,
      requested_model: "laya",
      provider: "ollaya",
      model: "laya:en",
      account_id: null,
      profile: null,
      tier: null,
      status: 200,
      stream: false,
      latency_ms: 41,
      ttft_ms: null,
      input_tokens: 188,
      output_tokens: 0,
      cache_read_tokens: 0,
      cache_write_tokens: 0,
      cost_usd: 0,
      squeeze_saved_tokens: 0,
      saved_usd: 0,
      attempts: 1,
      error: null,
      route_reason: "decision for request req_mock: decision: easy (confidence 0.93, laya:en, 41 ms)",
    },
  );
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
  out.push(...mockComboModels(enabled));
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

/* ---------------- Signed model & price catalog (ADR-013) ---------------- */

const MOCK_BUILTIN_VERSION = 1_798_002_602; // 2026-12-22
let catalog: CatalogStatus = {
  auto_update: true,
  auto_update_locked: false,
  key_configured: true,
  url: "https://raw.githubusercontent.com/modoro-digital/9AiHub/catalog/catalog.json",
  source: "remote",
  version: MOCK_BUILTIN_VERSION + 86_400,
  builtin_version: MOCK_BUILTIN_VERSION,
  generated_at: "2026-12-23T08:20:00Z",
  source_commit: "735e278",
  fetched_at_ms: Date.now() - 5 * 3_600_000,
  last_checked_ms: Date.now() - 5 * 3_600_000,
  next_check_ms: Date.now() + 19 * 3_600_000,
  last_error: null,
  signature_ok: true,
  providers_updated: 117,
  providers_added: 1,
  skipped: [],
};

function mockCatalog(method: string, p: string, body: unknown): CatalogStatus | typeof NO_ROUTE {
  if (p === "/api/catalog" && method === "GET") return catalog;
  if (p === "/api/catalog" && method === "PUT") {
    catalog = { ...catalog, auto_update: !!(body as { auto_update?: boolean })?.auto_update };
    return catalog;
  }
  if (p === "/api/catalog/refresh" && method === "POST") {
    const now = Date.now();
    catalog = { ...catalog, last_checked_ms: now, next_check_ms: now + 86_400_000, last_error: null };
    return catalog;
  }
  return NO_ROUTE;
}

/* ---------------- Viewer API (`/view/api/*`) + sharing ---------------- */

const MOCK_VIEW_TOKEN = "sk-hub-view-mockV13wT0kenQrStUvWxYz012345";
let share: { token: string | null; hosts: string[] } = { token: MOCK_VIEW_TOKEN, hosts: ["quiet-lamp-river.trycloudflare.com"] };

function shareState(): ShareState {
  const t = share.token;
  return {
    enabled: !!t,
    token: t,
    local_link: t ? `http://127.0.0.1:31391/#/?view=${t}` : null,
    view_hosts: share.hosts,
    links: t ? share.hosts.map((h) => `https://${h}/#/?view=${t}`) : [],
    ui_served: true,
    rate_limit: { burst: 120, per_sec: 2 },
  };
}

/** Same redaction as the hub's viewer API (crates/hub-server/src/viewer.rs). */
export function redactLog(l: RequestLog): RequestLog {
  return {
    ...l,
    account_id: null,
    error: l.error ? "request failed (details are hidden in view-only mode)" : null,
    route_reason: l.error ? "" : l.route_reason.split(" (after: ")[0],
  };
}

async function mockViewer<T>(method: string, adminPath: string): Promise<T> {
  if (method !== "GET") throw new ApiError(405, "the viewer API is read-only");
  const p = adminPath.split("?")[0];
  const v = await mockRequest<unknown>("GET", adminPath);
  const out = (x: unknown) => clone(x) as T;
  if (p === "/api/status") {
    const s = v as Status;
    return out({ version: s.version, role: "viewer", uptime_s: s.uptime_s, default_profile: s.default_profile, squeeze_enabled: s.squeeze_enabled });
  }
  if (p === "/api/requests") return out((v as RequestLog[]).map(redactLog));
  if (p === "/api/providers")
    return out(
      (v as ProviderView[])
        .filter((x) => x.accounts.length > 0)
        .map((x) => ({
          ...x,
          base_url: "",
          accounts: x.accounts.map((a) => ({ ...a, base_url: undefined, health: { ...a.health, last_error: undefined } })),
        })),
    );
  if (["/api/stats", "/api/usage/breakdown", "/api/topology"].includes(p)) return out(v);
  if (p === "/api/quota") return out(redactQuota(v as QuotaDoc));
  throw new ApiError(404, `no such viewer endpoint: /view${p}`);
}

export async function mockRequest<T>(method: string, path: string, body?: unknown): Promise<T> {
  await sleep(120 + Math.random() * 180);
  const url = new URL(path, "http://mock");
  const p = url.pathname;
  const seg = p.split("/").filter(Boolean); // ["api", ...]
  const res = (x: unknown) => clone(x) as T;

  if (p.startsWith("/view/api/")) return mockViewer<T>(method, path.replace(/^\/view/, ""));
  const quota = mockQuotaRequest(method, url, body, {
    accounts: () => accounts,
    providerName: (id) => PROVIDERS.find((x) => x.id === id)?.name ?? id,
    profileIds: () => profiles.profiles.map((x) => x.id),
    providerIds: () => PROVIDERS.map((x) => x.id),
  });
  if (quota !== NO_ROUTE) return quota === undefined ? (undefined as T) : res(quota);
  const acc = mockAccountsRequest(method, url, body, { logs, models, redact: redactLog });
  if (acc !== NO_ROUTE) return acc === undefined ? (undefined as T) : res(acc);
  const cat = mockCatalog(method, p, body);
  if (cat !== NO_ROUTE) return res(cat);
  const guard = mockGuardRequest(method, p);
  if (guard !== NO_ROUTE) return res(guard);
  const decision = mockDecisionRequest(method, p, body);
  if (decision !== NO_ROUTE) return res(decision);
  if (p === "/api/share") {
    if (method === "POST") {
      const b = (body ?? {}) as { rotate?: boolean; host?: string };
      if (b.rotate || !share.token) share = { ...share, token: `sk-hub-view-${uid()}${uid()}${uid()}`.slice(0, 44) };
      if (b.host && !share.hosts.includes(b.host)) share = { ...share, hosts: [...share.hosts, b.host] };
    } else if (method === "DELETE") {
      share = { token: null, hosts: [] };
    }
    return res(shareState());
  }

  if (method === "GET" && p === "/api/status") {
    const st: Status = {
      version: "0.3.0",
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
  if (method === "GET" && p === "/api/stats") {
    const range = url.searchParams.get("range") ?? "today";
    if (!STATS_RANGES.includes(range)) throw new ApiError(400, "range must be today, 24h, 7d, 30d, 90d or all");
    return res(mockStats(range, EMPTY));
  }
  if (method === "GET" && p === "/api/usage/breakdown") {
    const range = url.searchParams.get("range") ?? "today";
    const by = (url.searchParams.get("by") ?? "provider") as Dimension;
    if (!STATS_RANGES.includes(range)) throw new ApiError(400, "range must be today, 24h, 7d, 30d, 90d or all");
    if (!["provider", "model", "client", "profile"].includes(by))
      throw new ApiError(400, "by must be provider, model, client or profile");
    return res(mockBreakdown(range, by, EMPTY));
  }
  if (method === "GET" && p === "/api/topology") return res(mockTopology(logs, url.searchParams.get("window") ?? "15m"));
  if (method === "GET" && p === "/api/requests") {
    const keyId = url.searchParams.get("key_id");
    const rows = keyId ? logs.filter((l) => mockKeyOf(l.id) === keyId).map((l) => ({ ...l, key_id: keyId })) : logs;
    return res(rows.slice(0, Number(url.searchParams.get("limit") ?? 100)));
  }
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
  if (method === "GET" && p === "/api/clients") return res(clients.map(clientInfo));
  if (seg[1] === "clients" && seg[2] && !seg[3] && method === "GET") {
    const c = clients.find((x) => x.id === seg[2]);
    if (!c) throw new ApiError(404, `unknown client: ${seg[2]}`);
    return res(clientDetails(c));
  }
  if (seg[1] === "clients" && method === "POST") {
    const c = clients.find((x) => x.id === seg[2]);
    if (!c) throw new ApiError(404, "unknown client");
    if (seg[3] === "preview") return res({ instructions: mockInstructions(c, overridesFrom(c, body)) });
    const connect = seg[3] === "connect";
    if (c.mode !== "auto")
      throw new ApiError(409, `${c.name} must be configured manually:\n${mockInstructions(c, {})}`);
    if (connect) clientOverrides[c.id] = overridesFrom(c, body);
    else delete clientOverrides[c.id];
    const mapped = Object.entries(clientOverrides[c.id] ?? {});
    c.connected = connect;
    return res({
      client: c.id,
      changed_files: c.config_path ? [c.config_path] : [],
      backups: connect && c.config_path ? [`${c.config_path}.9aihub.bak`] : [],
      message: connect
        ? `${c.name} now uses 9AIHub (${c.config_path}).${mapped.length ? ` Model mapping: ${mapped.map(([k, v]) => `${k} → ${v}`).join(", ")}.` : ""}`
        : `${c.name} no longer uses 9AIHub; previous settings restored in ${c.config_path}.`,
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
  if (method === "GET" && p === "/api/bridges") return res(bridges);
  if (seg[1] === "bridges" && seg[2]) {
    const b = bridges.find((x) => x.id === seg[2]);
    if (!b) throw new ApiError(404, "unknown bridge");
    if (method === "PATCH" && !seg[3]) {
      const patch = (body ?? {}) as Partial<BridgeView>;
      const next: BridgeView = { ...b };
      if (patch.enabled !== undefined) next.enabled = patch.enabled;
      if (patch.max_concurrency !== undefined) next.max_concurrency = Math.min(16, Math.max(1, patch.max_concurrency));
      if (patch.timeout_secs !== undefined) next.timeout_secs = Math.min(3600, Math.max(5, patch.timeout_secs));
      if (patch.tools !== undefined) next.tools = patch.tools;
      bridges = bridges.map((x) => (x.id === b.id ? next : x));
      return res(next);
    }
    if (method === "POST" && seg[3] === "test") {
      await sleep(900);
      const model = `${b.id}/${(body as { model?: string })?.model ?? "default"}`;
      if (!b.detected.path)
        return res({ ok: false, latency_ms: 3, model, error: `credential (${b.command}: not found on PATH; install ${b.cli_name})` });
      if (b.vendor === "codex")
        return res({
          ok: false,
          latency_ms: 1840,
          model,
          error: `credential (codex: 401 Unauthorized (run \`${b.login}\` in a terminal))`,
        });
      return res({ ok: true, latency_ms: Math.floor(2800 + Math.random() * 2000), model, reply: "OK" });
    }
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
    on({ type: "flow", data: flowOf(log) });
    setTimeout(tick, 2500 + Math.random() * 4000);
  };
  // Extra flow-only events (not logged) so the Overview's live graph stays lively.
  const flowTick = () => {
    if (!alive) return;
    on({ type: "flow", data: flowOf(makeLog(now())) });
    setTimeout(flowTick, 450 + Math.random() * 1100);
  };
  const t = setTimeout(tick, 1500);
  const f = setTimeout(flowTick, 400);
  const h = setInterval(() => on({ type: "health", data: accounts.map(health) }), 5000);
  return () => {
    alive = false;
    clearTimeout(t);
    clearTimeout(f);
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
