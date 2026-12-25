// Provider id → brand logo. Logos: @lobehub/icons-static-svg (MIT, https://github.com/lobehub/lobe-icons).
// Only the SVGs imported here end up in the bundle (inlined as strings via `?raw`, so
// monochrome logos follow `currentColor` and adapt to light/dark themes).
// Unknown ids fall back to a generated monogram tile (see ProviderLogo).

import i_anthropic from "@lobehub/icons-static-svg/icons/anthropic.svg?raw";
import i_openai from "@lobehub/icons-static-svg/icons/openai.svg?raw";
import i_gemini from "@lobehub/icons-static-svg/icons/gemini-color.svg?raw";
import i_openrouter from "@lobehub/icons-static-svg/icons/openrouter.svg?raw";
import i_ollama from "@lobehub/icons-static-svg/icons/ollama.svg?raw";
import i_deepseek from "@lobehub/icons-static-svg/icons/deepseek-color.svg?raw";
import i_groq from "@lobehub/icons-static-svg/icons/groq.svg?raw";
import i_xai from "@lobehub/icons-static-svg/icons/xai.svg?raw";
import i_mistral from "@lobehub/icons-static-svg/icons/mistral-color.svg?raw";
import i_together from "@lobehub/icons-static-svg/icons/together-color.svg?raw";
import i_fireworks from "@lobehub/icons-static-svg/icons/fireworks-color.svg?raw";
import i_cerebras from "@lobehub/icons-static-svg/icons/cerebras-color.svg?raw";
import i_perplexity from "@lobehub/icons-static-svg/icons/perplexity-color.svg?raw";
import i_nvidia from "@lobehub/icons-static-svg/icons/nvidia-color.svg?raw";
import i_nebius from "@lobehub/icons-static-svg/icons/nebius.svg?raw";
import i_siliconcloud from "@lobehub/icons-static-svg/icons/siliconcloud-color.svg?raw";
import i_hyperbolic from "@lobehub/icons-static-svg/icons/hyperbolic-color.svg?raw";
import i_moonshot from "@lobehub/icons-static-svg/icons/moonshot.svg?raw";
import i_kimi from "@lobehub/icons-static-svg/icons/kimi-color.svg?raw";
import i_zai from "@lobehub/icons-static-svg/icons/zai.svg?raw";
import i_zhipu from "@lobehub/icons-static-svg/icons/zhipu-color.svg?raw";
import i_minimax from "@lobehub/icons-static-svg/icons/minimax-color.svg?raw";
import i_qwen from "@lobehub/icons-static-svg/icons/qwen-color.svg?raw";
import i_alibabacloud from "@lobehub/icons-static-svg/icons/alibabacloud-color.svg?raw";
import i_cohere from "@lobehub/icons-static-svg/icons/cohere-color.svg?raw";
import i_chutes from "@lobehub/icons-static-svg/icons/chutes.svg?raw";
import i_lmstudio from "@lobehub/icons-static-svg/icons/lmstudio.svg?raw";
import i_vllm from "@lobehub/icons-static-svg/icons/vllm-color.svg?raw";
import i_ai21 from "@lobehub/icons-static-svg/icons/ai21.svg?raw";
import i_baseten from "@lobehub/icons-static-svg/icons/baseten.svg?raw";
import i_deepinfra from "@lobehub/icons-static-svg/icons/deepinfra-color.svg?raw";
import i_featherless from "@lobehub/icons-static-svg/icons/featherless-color.svg?raw";
import i_huggingface from "@lobehub/icons-static-svg/icons/huggingface-color.svg?raw";
import i_inception from "@lobehub/icons-static-svg/icons/inception.svg?raw";
import i_novita from "@lobehub/icons-static-svg/icons/novita-color.svg?raw";
import i_sambanova from "@lobehub/icons-static-svg/icons/sambanova-color.svg?raw";
import i_stepfun from "@lobehub/icons-static-svg/icons/stepfun-color.svg?raw";
import i_upstage from "@lobehub/icons-static-svg/icons/upstage-color.svg?raw";
import i_vercel from "@lobehub/icons-static-svg/icons/vercel.svg?raw";
import i_aimlapi from "@lobehub/icons-static-svg/icons/aimlapi.svg?raw";
import i_cloudflare from "@lobehub/icons-static-svg/icons/cloudflare-color.svg?raw";
import i_poe from "@lobehub/icons-static-svg/icons/poe-color.svg?raw";
import i_wandb from "@lobehub/icons-static-svg/icons/wandb-color.svg?raw";
import i_arcee from "@lobehub/icons-static-svg/icons/arcee-color.svg?raw";
import i_volcengine from "@lobehub/icons-static-svg/icons/volcengine-color.svg?raw";
import i_crusoe from "@lobehub/icons-static-svg/icons/crusoe-color.svg?raw";
import i_digitalocean from "@lobehub/icons-static-svg/icons/digitalocean.svg?raw";
import i_gmicloud from "@lobehub/icons-static-svg/icons/gmicloud.svg?raw";
import i_huawei from "@lobehub/icons-static-svg/icons/huawei-color.svg?raw";
import i_longcat from "@lobehub/icons-static-svg/icons/longcat-color.svg?raw";
import i_metaai from "@lobehub/icons-static-svg/icons/metaai-color.svg?raw";
import i_modelscope from "@lobehub/icons-static-svg/icons/modelscope-color.svg?raw";
import i_morph from "@lobehub/icons-static-svg/icons/morph-color.svg?raw";
import i_nova from "@lobehub/icons-static-svg/icons/nova-color.svg?raw";
import i_bedrock from "@lobehub/icons-static-svg/icons/bedrock-color.svg?raw";
import i_phala from "@lobehub/icons-static-svg/icons/phala-color.svg?raw";
import i_qiniu from "@lobehub/icons-static-svg/icons/qiniu-color.svg?raw";
import i_sensenova from "@lobehub/icons-static-svg/icons/sensenova-color.svg?raw";
import i_snowflake from "@lobehub/icons-static-svg/icons/snowflake-color.svg?raw";
import i_hunyuan from "@lobehub/icons-static-svg/icons/hunyuan-color.svg?raw";
import i_xiaomimimo from "@lobehub/icons-static-svg/icons/xiaomimimo.svg?raw";
import i_llmgateway from "@lobehub/icons-static-svg/icons/llmgateway.svg?raw";
import i_poolside from "@lobehub/icons-static-svg/icons/poolside-color.svg?raw";
import i_venice from "@lobehub/icons-static-svg/icons/venice-color.svg?raw";
import i_friendli from "@lobehub/icons-static-svg/icons/friendli.svg?raw";
import i_parasail from "@lobehub/icons-static-svg/icons/parasail.svg?raw";
import i_xinference from "@lobehub/icons-static-svg/icons/xinference-color.svg?raw";
import i_internlm from "@lobehub/icons-static-svg/icons/internlm-color.svg?raw";
import i_claudecode from "@lobehub/icons-static-svg/icons/claudecode-color.svg?raw";
import i_codex from "@lobehub/icons-static-svg/icons/codex-color.svg?raw";
import i_geminicli from "@lobehub/icons-static-svg/icons/geminicli-color.svg?raw";

/** Logo SVG markup by provider id (and common aliases). */
const BY_ID: Record<string, string> = {
  anthropic: i_anthropic,
  claude: i_anthropic,
  openai: i_openai,
  "azure-openai": i_openai,
  gemini: i_gemini,
  google: i_gemini,
  vertex: i_gemini,
  "google-ai": i_gemini,
  openrouter: i_openrouter,
  ollama: i_ollama,
  deepseek: i_deepseek,
  groq: i_groq,
  xai: i_xai,
  "x-ai": i_xai,
  grok: i_xai,
  mistral: i_mistral,
  mistralai: i_mistral,
  codestral: i_mistral,
  together: i_together,
  togetherai: i_together,
  "together-ai": i_together,
  fireworks: i_fireworks,
  "fireworks-ai": i_fireworks,
  fireworksai: i_fireworks,
  cerebras: i_cerebras,
  perplexity: i_perplexity,
  pplx: i_perplexity,
  nvidia: i_nvidia,
  "nvidia-nim": i_nvidia,
  nim: i_nvidia,
  nebius: i_nebius,
  "nebius-ai-studio": i_nebius,
  siliconflow: i_siliconcloud,
  siliconcloud: i_siliconcloud,
  "silicon-flow": i_siliconcloud,
  hyperbolic: i_hyperbolic,
  moonshot: i_moonshot,
  moonshotai: i_moonshot,
  "moonshot-ai": i_moonshot,
  kimi: i_kimi,
  zai: i_zai,
  "z-ai": i_zai,
  glm: i_zai,
  zhipu: i_zhipu,
  zhipuai: i_zhipu,
  bigmodel: i_zhipu,
  minimax: i_minimax,
  qwen: i_qwen,
  alibaba: i_alibabacloud,
  alibabacloud: i_alibabacloud,
  dashscope: i_alibabacloud,
  bailian: i_alibabacloud,
  aliyun: i_alibabacloud,
  cohere: i_cohere,
  chutes: i_chutes,
  lmstudio: i_lmstudio,
  "lm-studio": i_lmstudio,
  vllm: i_vllm,
  ai21: i_ai21,
  baseten: i_baseten,
  deepinfra: i_deepinfra,
  featherless: i_featherless,
  huggingface: i_huggingface,
  "hugging-face": i_huggingface,
  hf: i_huggingface,
  inception: i_inception,
  novita: i_novita,
  sambanova: i_sambanova,
  stepfun: i_stepfun,
  upstage: i_upstage,
  vercel: i_vercel,
  aimlapi: i_aimlapi,
  "cloudflare-workers-ai": i_cloudflare,
  cloudflare: i_cloudflare,
  poe: i_poe,
  wandb: i_wandb,
  arcee: i_arcee,
  volcengine: i_volcengine,
  byteplus: i_volcengine,
  crusoe: i_crusoe,
  digitalocean: i_digitalocean,
  gmicloud: i_gmicloud,
  "huawei-maas": i_huawei,
  longcat: i_longcat,
  meta: i_metaai,
  modelscope: i_modelscope,
  morph: i_morph,
  "amazon-nova": i_nova,
  bedrock: i_bedrock,
  phala: i_phala,
  qiniu: i_qiniu,
  sensenova: i_sensenova,
  "snowflake-cortex": i_snowflake,
  "tencent-tokenhub": i_hunyuan,
  xiaomi: i_xiaomimimo,
  llmgateway: i_llmgateway,
  poolside: i_poolside,
  venice: i_venice,
  friendli: i_friendli,
  parasail: i_parasail,
  xinference: i_xinference,
  lmdeploy: i_internlm,
  "ollama-cloud": i_ollama,
  "moonshot-cn": i_moonshot,
  "dashscope-cn": i_alibabacloud,
  "siliconflow-cn": i_siliconcloud,
  kilo: i_kilocode,
  opencode: i_opencode,
  "claude-code": i_claudecode,
  codex: i_codex,
  "gemini-cli": i_geminicli,
};

/** Keywords matched against custom endpoint names/ids (e.g. "custom-my-lm-studio"). */
const KEYWORDS: [RegExp, string][] = [
  [/lm[- ]?studio/i, i_lmstudio],
  [/vllm/i, i_vllm],
  [/ollama/i, i_ollama],
  [/claude|anthropic/i, i_anthropic],
  [/openai|gpt/i, i_openai],
  [/gemini|google/i, i_gemini],
  [/deepseek/i, i_deepseek],
  [/qwen/i, i_qwen],
  [/mistral/i, i_mistral],
  [/openrouter/i, i_openrouter],
];

/** SVG markup for a provider, or null when there is no known logo. */
export function providerIcon(id: string, name?: string): string | null {
  const direct = BY_ID[id.toLowerCase()];
  if (direct) return direct;
  const hay = `${id} ${name ?? ""}`;
  if (id.startsWith("custom-")) return KEYWORDS.find(([re]) => re.test(hay))?.[1] ?? null;
  return null;
}

/** Two-letter monogram + deterministic hue for providers without a logo. */
export function monogram(id: string, name?: string): { text: string; hue: number } {
  const base = (name ?? id).replace(/^custom[- ]/i, "").trim() || id;
  const words = base.split(/[^A-Za-z0-9]+/).filter(Boolean);
  const text =
    words.length >= 2 ? `${words[0][0]}${words[1][0]}` : (words[0] ?? id).slice(0, 2);
  let h = 2166136261;
  for (const c of id) h = Math.imul(h ^ c.charCodeAt(0), 16777619);
  return { text: text.toUpperCase(), hue: (h >>> 0) % 360 };
}

/** Logos for the CLI Bridge preview card. */
export const CLI_ICONS = { claudeCode: i_claudecode, codex: i_codex, geminiCli: i_geminicli };

// ---- Coding tools (Connect screen). Same source; unknown ids use monogram tiles.
import i_cline from "@lobehub/icons-static-svg/icons/cline.svg?raw";
import i_cursor from "@lobehub/icons-static-svg/icons/cursor.svg?raw";
import i_goose from "@lobehub/icons-static-svg/icons/goose.svg?raw";
import i_kilocode from "@lobehub/icons-static-svg/icons/kilocode.svg?raw";
import i_opencode from "@lobehub/icons-static-svg/icons/opencode.svg?raw";
import i_roocode from "@lobehub/icons-static-svg/icons/roocode.svg?raw";

const CLIENT_ICONS: Record<string, string> = {
  "claude-code": i_claudecode,
  codex: i_codex,
  opencode: i_opencode,
  "qwen-code": i_qwen,
  "deepseek-harness": i_deepseek,
  cline: i_cline,
  "kilo-code": i_kilocode,
  "roo-code": i_roocode,
  goose: i_goose,
  cursor: i_cursor,
};

/** Logo SVG for a coding tool id (hub-connect client id), or null. */
export function clientIcon(id: string): string | null {
  return CLIENT_ICONS[id] ?? null;
}
