// Mock data for the decision router (ADR-017), `VITE_MOCK=1`. No network: the test
// button answers from a tiny keyword heuristic so the card can be tried offline.
import { ApiError } from "./api";
import { NO_ROUTE } from "./mockAccounts";
import type { DecisionConfig, DecisionDoc, DecisionPreset, DecisionTest } from "./types";

const EMPTY = typeof window !== "undefined" && new URLSearchParams(window.location.search).has("empty");

// Defaults and sources as in crates/hub-server/src/decision.rs.
export const DECISION_PRESETS: DecisionPreset[] = [
  {
    id: "jev",
    name: "TypeSafe Jev (hosted)",
    ledger: "typesafe",
    base_url: "https://api.typesafe.ai",
    model: "jev-latest",
    hosted: true,
    needs_key: true,
    input_per_mtok: 0.042,
    system_one: true,
    docs: "https://docs.typesafe.ai/api",
  },
  {
    id: "openrouter-jev",
    name: "Jev via OpenRouter (hosted)",
    ledger: "openrouter",
    base_url: "https://openrouter.ai/api",
    model: "typesafe/jev-1.14",
    hosted: true,
    needs_key: true,
    input_per_mtok: 0.042,
    system_one: true,
    docs: "https://openrouter.ai/docs/guides/community/jev.md",
  },
  {
    id: "ollaya",
    name: "Ollaya (local)",
    ledger: "ollaya",
    base_url: "http://127.0.0.1:11435",
    model: "laya",
    hosted: false,
    needs_key: false,
    input_per_mtok: 0,
    system_one: true,
    docs: "https://github.com/ollaya-dev/ollaya",
  },
  {
    id: "openai-chat",
    name: "Any chat model (OpenAI-compatible)",
    ledger: "openai-chat",
    base_url: "http://127.0.0.1:11434",
    model: "qwen3.5",
    hosted: false,
    needs_key: false,
    input_per_mtok: 0,
    system_one: false,
    docs: "https://docs.ollama.com/api/openai-compatibility",
  },
];

let config: DecisionConfig = {
  enabled: !EMPTY,
  provider: "ollaya",
  timeout_ms: 600,
  min_confidence: 0.7,
  max_chars: 1500,
};
let hasKey = false;
const stats = EMPTY
  ? { calls: 0, easy: 0, hard: 0, low_confidence: 0, failures: 0, skipped: 0, reused: 0, cost_usd: 0, last_latency_ms: null }
  : { calls: 41, easy: 27, hard: 12, low_confidence: 3, failures: 2, skipped: 1, reused: 318, cost_usd: 0, last_latency_ms: 74 };

function effective(c: DecisionConfig) {
  const p = DECISION_PRESETS.find((x) => x.id === c.provider) ?? DECISION_PRESETS[2];
  const base = (c.base_url?.trim() || p.base_url).replace(/\/+$/, "");
  const path = p.system_one ? "/systemone" : "/chat/completions";
  const url = base.endsWith("/v1") ? `${base}${path}` : `${base}/v1${path}`;
  const loopback = /^https?:\/\/(127\.\d+\.\d+\.\d+|localhost|\[::1\])(:|\/|$)/i.test(base);
  return { url, model: c.model?.trim() || p.model, hosted: p.hosted || !loopback, preset: p };
}

const doc = (): DecisionDoc => {
  const e = effective(config);
  return {
    config: structuredClone(config),
    has_key: hasKey,
    effective: { url: e.url, model: e.model, hosted: e.hosted },
    presets: DECISION_PRESETS,
    stats: { ...stats },
  };
};

function validate(c: DecisionConfig): DecisionConfig {
  if (c.timeout_ms < 50 || c.timeout_ms > 5000) throw new ApiError(400, "decision timeout_ms must be 50-5000");
  if (c.min_confidence < 0 || c.min_confidence > 1) throw new ApiError(400, "decision min_confidence must be between 0 and 1");
  if (c.base_url && !/^https?:\/\//.test(c.base_url.trim())) throw new ApiError(400, "decision base_url must start with http:// or https://");
  return { ...c, base_url: c.base_url?.trim().replace(/\/+$/, "") || undefined, model: c.model?.trim() || undefined };
}

const HARD_WORDS = /refactor|architect|design|migrat|race|deadlock|security|concurren|across|multi-file|debug|optimi/i;

function test(body: { prompt?: string; config?: DecisionConfig }): DecisionTest {
  const c = validate(body.config ?? config);
  const e = effective(c);
  if (e.preset.needs_key && !hasKey)
    return { ok: false, class: null, note: "decision: failed (no API key for " + e.preset.name + "); hard targets first", latency_ms: 0, masked: 0, cost_usd: 0, error: "no API key" };
  const prompt = body.prompt?.trim() || "Rename the variable `x` to `count` in src/main.rs.";
  const hard = HARD_WORDS.test(prompt);
  const confidence = hard ? 0.81 : 0.93;
  const cls = hard ? "hard" : "easy";
  const follow = cls === "easy" && confidence < c.min_confidence ? "hard" : cls;
  const latency = e.hosted ? 92 : 38;
  const model = c.provider === "jev" ? "jev-1.14.0" : c.provider === "ollaya" ? "laya:en" : e.model;
  const tokens = Math.min(512, 60 + Math.ceil(prompt.length / 4));
  const cost = e.preset.system_one ? (tokens * e.preset.input_per_mtok) / 1e6 : 0;
  const note =
    follow !== cls
      ? `decision: easy at confidence ${confidence.toFixed(2)} < ${c.min_confidence.toFixed(2)}, hard targets first (${model}, ${latency} ms)`
      : `decision: ${cls} (confidence ${confidence.toFixed(2)}, ${model}, ${latency} ms)`;
  return { ok: true, verdict: { class: cls, confidence, model, input_tokens: tokens, output_tokens: 0 }, class: follow, note, latency_ms: latency, masked: 0, cost_usd: cost };
}

/** Handles `/api/decision*`; NO_ROUTE otherwise. */
export function mockDecisionRequest(method: string, p: string, body: unknown): unknown {
  if (p === "/api/decision" && method === "GET") return doc();
  if (p === "/api/decision" && method === "PUT") {
    config = validate(body as DecisionConfig);
    return doc();
  }
  if (p === "/api/decision/key" && method === "PUT") {
    if (!(body as { key?: string })?.key?.trim()) throw new ApiError(400, "key must be 1-4096 characters");
    hasKey = true;
    return doc();
  }
  if (p === "/api/decision/key" && method === "DELETE") {
    hasKey = false;
    return doc();
  }
  if (p === "/api/decision/test" && method === "POST") return test((body ?? {}) as { prompt?: string; config?: DecisionConfig });
  return NO_ROUTE;
}
