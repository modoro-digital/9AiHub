// Types mirroring the Rust structs exposed by the admin API (docs/admin-api.md).
// Field names are the serde JSON keys (snake_case). Keep in sync with:
//   hub-store   (RequestLog, Stats, ProviderStat, DailyPoint, Account)
//   hub-router  (Profile, Tier, AccountHealth)
//   hub-connect (ClientInfo, ConnectReport)
//   hub-registry(ModelInfo, Capability)
//   hub-squeeze (SqueezeConfig)

export type Range = "today" | "7d" | "30d";

export interface Status {
  version: string;
  host: string;
  port: number;
  base_url: string;
  uptime_s: number;
  default_profile: string;
  squeeze_enabled: boolean;
  secrets_backend: string;
  /** Proxy key for AI tools (`/v1/*`). */
  api_key: string;
}

/** hub-store::RequestLog */
export interface RequestLog {
  id: string;
  ts_ms: number;
  client_format: string;
  client: string | null;
  requested_model: string;
  provider: string | null;
  model: string | null;
  account_id: string | null;
  profile: string | null;
  tier: string | null;
  status: number;
  stream: boolean;
  latency_ms: number;
  ttft_ms: number | null;
  input_tokens: number;
  output_tokens: number;
  cache_read_tokens: number;
  cache_write_tokens: number;
  cost_usd: number;
  squeeze_saved_tokens: number;
  saved_usd: number;
  attempts: number;
  route_reason: string;
  error: string | null;
}

/** hub-store::ProviderStat */
export interface ProviderStat {
  provider: string;
  requests: number;
  errors: number;
  input_tokens: number;
  output_tokens: number;
  cost_usd: number;
}

/** hub-store::DailyPoint */
export interface DailyPoint {
  date: string;
  requests: number;
  cost_usd: number;
  saved_tokens: number;
  saved_usd: number;
}

/** hub-store::Stats */
export interface Stats {
  requests: number;
  errors: number;
  input_tokens: number;
  output_tokens: number;
  cost_usd: number;
  saved_tokens: number;
  saved_usd: number;
  avg_latency_ms: number;
  by_provider: ProviderStat[];
}

export interface StatsResponse {
  range: Range;
  stats: Stats;
  series: DailyPoint[];
}

/** hub-router::AccountHealth */
export interface AccountHealth {
  account_id: string;
  provider: string;
  /** "ok" | "cooldown" | "disabled" */
  state: "ok" | "cooldown" | "disabled" | (string & {});
  cooldown_ms: number;
  last_error?: string;
  latency_ms_ewma: number | null;
  successes: number;
  failures: number;
}

/** hub-store::Account */
export interface Account {
  id: string;
  provider: string;
  label: string;
  enabled: boolean;
  base_url?: string;
  created_at_ms: number;
}

export interface AccountView extends Account {
  health: AccountHealth;
}

export type Capability = "tools" | "vision" | "streaming" | "thinking" | "prompt_cache";

/** hub-registry::ModelInfo */
export interface ModelInfo {
  id: string;
  name?: string;
  context: number;
  max_output?: number;
  input_per_mtok: number;
  output_per_mtok: number;
  cache_read_per_mtok?: number;
  cache_write_per_mtok?: number;
  caps: Capability[];
  aliases?: string[];
}

export interface ProviderView {
  id: string;
  name: string;
  /** hub-ir::WireFormat (kebab-case): "openai-chat" | "anthropic-messages" | "gemini" */
  wire: "openai-chat" | "anthropic-messages" | "gemini" | (string & {});
  base_url: string;
  /** "subscription" | "paid" | "cheap" | "free" | "local" | "custom" */
  tier: string;
  key_url?: string | null;
  docs?: string | null;
  /** "bearer" | "header" | "none" */
  auth_kind: string;
  open_catalog: boolean;
  /** Created from the app (`POST /api/custom-providers`); deletable. */
  custom?: boolean;
  models: ModelInfo[];
  accounts: AccountView[];
}

export type CustomWire = "openai-chat" | "anthropic-messages";

export interface NewCustomModel {
  id: string;
  context?: number;
  input_per_mtok?: number;
  output_per_mtok?: number;
}

/** Body of POST /api/custom-providers */
export interface NewCustomProvider {
  name: string;
  wire: CustomWire;
  base_url: string;
  models: NewCustomModel[];
  api_key?: string;
}

export interface CreatedCustomProvider {
  provider: { id: string; name: string };
  account?: Account;
}

export interface NewAccount {
  label: string;
  api_key?: string;
  base_url?: string;
}

export interface AccountPatch {
  label?: string;
  enabled?: boolean;
  base_url?: string;
  api_key?: string;
}

export interface TestResult {
  ok: boolean;
  latency_ms: number;
  model: string;
  error?: string;
}

/** hub-router::Tier */
export interface Tier {
  name: string;
  targets: string[];
  daily_budget_usd?: number;
}

/** hub-router::Profile */
export interface Profile {
  id: string;
  description: string;
  tiers: Tier[];
}

export interface ProfilesDoc {
  default_profile: string;
  profiles: Profile[];
}

/** hub-squeeze::SqueezeConfig */
export interface SqueezeConfig {
  enabled: boolean;
  min_chars: number;
  max_chars: number;
  exempt_tools: string[];
}

export interface Settings {
  squeeze: SqueezeConfig;
  retention_days: number;
  model_map: Record<string, string>;
}

/** hub-connect::ClientInfo */
export interface ClientInfo {
  id: string;
  name: string;
  detected: boolean;
  connected: boolean;
  /** "auto" | "manual" */
  mode: "auto" | "manual" | (string & {});
  config_path: string | null;
  instructions: string;
}

/** hub-connect::ConnectReport */
export interface ConnectReport {
  client: string;
  changed_files: string[];
  backups: string[];
  message: string;
}

/** Flat entry of GET /api/models */
export interface ModelEntry {
  id: string;
  provider: string;
  /** Display name (for `hub/<profile>`: the profile description). */
  name?: string;
  context: number;
  max_output?: number;
  input_per_mtok: number;
  output_per_mtok: number;
  /** For `hub/<profile>`: union over targets with an enabled account. Missing on older servers. */
  caps?: Capability[];
  available: boolean;
}

export interface Connection {
  base_url: string;
  /** Proxy key for AI tools (`/v1/*`). Empty in browser mode until /api/status is read. */
  api_key: string;
  /** Admin token for the dashboard (`/api/*`). Never shown or written into tool configs. */
  admin_token: string;
}
