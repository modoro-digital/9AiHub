// Types mirroring the Rust structs exposed by the admin API (docs/admin-api.md).
// Field names are the serde JSON keys (snake_case). Keep in sync with:
//   hub-store   (RequestLog, Stats, ProviderStat, DailyPoint, Account)
//   hub-router  (Profile, Tier, AccountHealth)
//   hub-connect (ClientInfo, ConnectReport)
//   hub-registry(ModelInfo, Capability)
//   hub-squeeze (SqueezeConfig)

export type Range = "today" | "24h" | "7d" | "30d" | "90d" | "all";

export interface Status {
  version: string;
  host: string;
  port: number;
  base_url: string;
  uptime_s: number;
  default_profile: string;
  squeeze_enabled: boolean;
  secrets_backend: string;
  /** Server mode (ADR-010): company hub on a VPS behind a reverse proxy. */
  server_mode?: boolean;
  /** Public URL in server mode, e.g. `https://hub.example.com`. */
  public_url?: string;
  /** Proxy key for AI tools (`/v1/*`). Empty in view-only mode. */
  api_key: string;
  /** `"viewer"` on the read-only API. */
  role?: "viewer";
}

/** hub-store::RequestLog */
export interface RequestLog {
  id: string;
  ts_ms: number;
  client_format: string;
  client: string | null;
  /** Hub key that made the request (ADR-008); absent for the owner's proxy key. */
  key_id?: string | null;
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
  /** "subscription" when served by a CLI bridge (cost is $0 to the hub). */
  billing?: "subscription" | (string & {});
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
  // Added with the usage analytics API (missing on older servers).
  cache_read_tokens?: number;
  cache_write_tokens?: number;
  /** cache_read_tokens + cache_write_tokens */
  cached_tokens?: number;
  /** Over successful requests; 0 when none. */
  p50_latency_ms?: number;
  p95_latency_ms?: number;
  /** errors / requests (0..1) */
  error_rate?: number;
  /** Requests with attempts > 1. */
  fallbacks?: number;
  fallback_rate?: number;
}

export interface StatsResponse {
  range: Range;
  stats: Stats;
  /** Legacy daily series (days ending today). */
  series: DailyPoint[];
  since_ms?: number;
  /** Granularity of `timeline`: hourly for today/24h, daily otherwise. */
  bucket?: "hour" | "day";
  timeline?: SeriesPoint[];
  insights?: Insights;
}

/** hub-router::AccountHealth */
export interface AccountHealth {
  account_id: string;
  provider: string;
  /** "ok" | "cooldown" | "disabled" | "exhausted" (manual quota reached, ADR-011) */
  state: "ok" | "cooldown" | "disabled" | "exhausted" | (string & {});
  cooldown_ms: number;
  last_error?: string;
  latency_ms_ewma: number | null;
  successes: number;
  failures: number;
  /** Highest known quota use 0–100 (provider headers or a manual limit). */
  quota_used_pct?: number;
  /** Milliseconds until that quota window resets. */
  quota_reset_ms?: number;
  quota_source?: "headers" | "manual";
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

/** hub-registry::FreeTier */
export interface FreeTier {
  available: boolean;
  /** One line on the limits, e.g. "30 RPM, 14,400 req/day". */
  notes?: string | null;
  docs_url?: string | null;
  /** Model ids usable at no cost; these feed the `hub/free` profile. Empty = trial credit. */
  models?: string[];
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
  /** Where to create an account (shown with free tiers). */
  signup_url?: string | null;
  docs?: string | null;
  /** Official free tier (`[free_tier]` in the provider file). */
  free_tier?: FreeTier | null;
  /** Server mode (ADR-014): why `hub/free` skips this provider (trial-only terms). */
  free_profile_excluded?: string | null;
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
  /** One-line description (missing on older servers). */
  description?: string;
  /** Official setup docs. */
  docs_url?: string;
  /** Has model settings that can be mapped to 9AIHub targets. */
  mappable?: boolean;
}

/** hub-connect::ModelSlot: a client model setting (e.g. Claude Code's Opus tier). */
export interface ModelSlot {
  /** Key for `model_overrides`, e.g. "opus". */
  key: string;
  label: string;
  description: string;
  /** Where it lives, e.g. "env.ANTHROPIC_DEFAULT_OPUS_MODEL". */
  setting: string;
  /** Used when unset (null: the tool decides). */
  default: string | null;
  /** Value currently in the tool's config. */
  value: string | null;
  /** Set by 9AIHub (restored on disconnect). */
  managed: boolean;
}

/** GET /api/clients/{id} (hub-connect::ClientDetails) */
export interface ClientDetails extends ClientInfo {
  /** "anthropic" | "openai" */
  protocol: "anthropic" | "openai" | (string & {});
  /** URL the tool is pointed at. */
  endpoint: string;
  slots: ModelSlot[];
  /** Overrides 9AIHub currently applies (slot key → model). */
  model_overrides: Record<string, string>;
}

/** Body of POST /api/clients/{id}/connect and /preview */
export interface ConnectOptions {
  model_overrides?: Record<string, string>;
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

/** `admin`: full dashboard (desktop app, the hub's computer, or the owner signed in).
 *  `viewer`: read-only dashboard over `/view/api/*` (local share link).
 *  `user`: a basic account signed in: own keys, own usage and Chat (ADR-008). */
export type Role = "admin" | "viewer" | "user";

export interface Connection {
  base_url: string;
  /** Proxy key for AI tools (`/v1/*`). Empty in browser mode until /api/status is read. */
  api_key: string;
  /** Admin token for the dashboard (`/api/*`). Never shown or written into tool configs. Empty for viewers. */
  admin_token: string;
  /** Bearer token sent with every request (admin or viewer token). Empty for account sessions. */
  token: string;
  role: Role;
  /** `session`: signed in with an account (HttpOnly cookie + CSRF token). */
  auth?: "token" | "session";
  /** CSRF token for unsafe requests of a session. */
  csrf?: string;
  user?: SessionUser;
}

/** `GET/POST/DELETE /api/share`: read-only dashboard sharing (ADR-007). */
export interface ShareState {
  enabled: boolean;
  /** Viewer token (`sk-hub-view-…`), null when sharing is off. */
  token: string | null;
  /** `http://127.0.0.1:<port>/#/?view=…` */
  local_link: string | null;
  /** Recorded tunnel / tailnet host names. */
  view_hosts: string[];
  /** One link per view host. */
  links: string[];
  /** Whether this hub serves the web dashboard at `/`. */
  ui_served: boolean;
  rate_limit: { burst: number; per_sec: number };
}

/* ---------------- Usage analytics (docs/admin-api.md#usage-analytics) ---------------- */

/** hub-store::SeriesPoint */
export interface SeriesPoint {
  /** Bucket start (unix ms). */
  ts_ms: number;
  requests: number;
  errors: number;
  input_tokens: number;
  output_tokens: number;
  cached_tokens: number;
  cost_usd: number;
  saved_tokens: number;
  saved_usd: number;
}

/** hub-store::Insight */
export interface Insight {
  key: string;
  provider?: string;
  requests: number;
  /** Share of all requests in range (0..1). */
  share: number;
  p50_ms?: number;
  saved_tokens: number;
  saved_usd: number;
}

/** hub-store::Insights */
export interface Insights {
  fastest_provider: Insight | null;
  most_used_provider: Insight | null;
  most_used_model: Insight | null;
  most_used_client: Insight | null;
  biggest_saver: Insight | null;
}

export type Dimension = "provider" | "model" | "client" | "profile";

/** hub-store::BreakdownRow */
export interface BreakdownRow {
  key: string;
  /** by=model only */
  provider?: string;
  requests: number;
  errors: number;
  fallbacks: number;
  input: number;
  output: number;
  cached: number;
  cost_usd: number;
  saved_tokens: number;
  saved_usd: number;
  p50_ms: number | null;
}

export interface BreakdownResponse {
  range: Range;
  by: Dimension;
  rows: BreakdownRow[];
}

export interface TopoNode {
  /** `client:<id>`, `hub` or `provider:<id>` */
  id: string;
  kind: "client" | "hub" | "provider";
  key: string;
  requests: number;
  errors: number;
  fallbacks: number;
  tokens: number;
  last_seen_ms: number;
  models?: { model: string; requests: number }[];
}

export interface TopoEdge {
  source: string;
  target: string;
  requests: number;
  errors: number;
  fallbacks: number;
  tokens: number;
  last_seen_ms: number;
}

/** GET /api/topology */
export interface Topology {
  window: string;
  window_s: number;
  since_ms: number;
  generated_ms: number;
  nodes: TopoNode[];
  edges: TopoEdge[];
}

/** `event: flow` on /api/events */
export interface FlowEvent {
  id: string;
  ts_ms: number;
  client: string;
  requested_model: string;
  provider: string | null;
  model: string | null;
  status: number;
  ok: boolean;
  fallback: boolean;
  attempts: number;
  latency_ms: number;
  tokens: number;
  cost_usd: number;
}

/** hub-bridge::Detection: the CLI found on PATH. */
export interface BridgeDetection {
  path?: string | null;
  version?: string | null;
  error?: string | null;
}

/** GET /api/bridges: a subscription CLI bridge (experimental, local only). */
export interface BridgeView {
  id: string;
  name: string;
  vendor: "claude" | "codex" | "gemini" | (string & {});
  cli_name: string;
  command: string;
  login: string;
  terms_url: string | null;
  docs: string | null;
  models: string[];
  enabled: boolean;
  max_concurrency: number;
  timeout_secs: number;
  /** Requests with client tools: "skip" the bridge (default) or "ignore" the tools. */
  tools: "skip" | "ignore";
  command_override: boolean;
  running: number;
  detected: BridgeDetection;
  health: AccountHealth | null;
}

export interface BridgePatch {
  enabled?: boolean;
  max_concurrency?: number;
  timeout_secs?: number;
  tools?: "skip" | "ignore";
}

export interface BridgeTestResult {
  ok: boolean;
  latency_ms: number;
  model: string;
  reply?: string;
  error?: string;
}

// ---------------------------------------------------------------- ADR-008

export type UserRole = "owner" | "user";

/** The signed-in account (`GET /auth/session`). */
export interface SessionUser {
  id: string;
  username: string;
  role: UserRole;
  totp_enabled: boolean;
}

export interface SessionState {
  user: SessionUser;
  csrf: string;
  expires_at_ms: number;
  /** Signed in over the public host name. */
  public: boolean;
}

/** `POST /auth/login`: either a session or a TOTP challenge. */
export type LoginResult = SessionState | { totp_required: true; challenge: string };

/** `GET /api/users` row. */
export interface HubUser {
  id: string;
  username: string;
  role: UserRole;
  disabled: boolean;
  totp_enabled: boolean;
  created_at_ms: number;
  last_login_ms: number | null;
  locked_until_ms: number;
  keys?: number;
  sessions?: number;
}

export interface UserPatch {
  disabled?: boolean;
  password?: string;
  unlock?: boolean;
  reset_totp?: boolean;
}

export interface KeyLimits {
  daily_tokens?: number | null;
  monthly_tokens?: number | null;
  daily_usd?: number | null;
  monthly_usd?: number | null;
  rpm?: number | null;
  /** Model globs (empty = any model). */
  models?: string[];
  /** Runaway Guard caps per agent session (ADR-015); replace the `[guard]` defaults. */
  session_tokens?: number | null;
  session_usd?: number | null;
}

export interface KeyUsage {
  requests: number;
  errors: number;
  input_tokens: number;
  output_tokens: number;
  cost_usd: number;
}

/** `GET /api/keys` row: a hub-issued key (`sk-hub-u-…`); the token itself is never returned. */
export interface HubKey extends KeyLimits {
  id: string;
  name: string;
  user_id: string | null;
  username: string | null;
  prefix: string;
  expires_at_ms: number | null;
  revoked_at_ms: number | null;
  created_at_ms: number;
  last_used_ms: number | null;
  status: "active" | "expired" | "revoked";
  usage: { today: KeyUsage; month: KeyUsage };
  live: { reserved_tokens: number; in_flight: number; requests_last_minute: number };
  resets: { day_ms: number; month_ms: number };
}

export interface NewKey extends KeyLimits {
  name: string;
  /** Owning user id or name; omit for a key of the owner. */
  user?: string;
  expires_in_days?: number;
}

export interface CreatedKey {
  key: HubKey;
  /** Shown once. */
  token: string;
}

export interface AuditEntry {
  id: number;
  ts_ms: number;
  actor: string;
  ip: string | null;
  action: string;
  target: string | null;
  detail: string | null;
  ok: boolean;
}

export interface TunnelStatus {
  state: "stopped" | "starting" | "running" | "error" | "not_installed";
  message: string | null;
  url: string | null;
  pid: number | null;
  since_ms: number;
}

/** `GET /api/public`: Cloudflare public access (the API token itself is never returned). */
export interface PublicState {
  enabled: boolean;
  mode: "named" | "quick";
  hostname: string | null;
  zone_name: string | null;
  zone_id: string | null;
  tunnel_id: string | null;
  quick_hosts: string[];
  allow_owner_key: boolean;
  has_api_token: boolean;
  owner: string | null;
  cloudflared: string | null;
  tunnel: TunnelStatus;
  service: string;
  teardown_errors?: string[];
}

export interface Zone {
  id: string;
  name: string;
  account_id: string;
  account_name: string;
}

export interface OwnerInput {
  username: string;
  password: string;
}

export interface PublicSetup {
  zone_id: string;
  subdomain: string;
  token?: string;
  owner?: OwnerInput;
  allow_owner_key?: boolean;
}

/** `GET /api/me/usage`. */
export interface MyUsage {
  days: number;
  total: KeyUsage;
  series: { day: string; usage: KeyUsage }[];
  recent: RequestLog[];
}

/** `GET /api/usage/keys` row. */
export interface KeyUsageRow {
  key_id: string;
  name: string;
  prefix: string;
  username: string | null;
  revoked: boolean;
  usage: KeyUsage;
}

export interface TotpSetup {
  secret: string;
  uri: string;
}

// ---------------------------------------------------------------- quota (ADR-011)

/** hub-store::ManualLimits (`[quota.accounts.<id>]` / `[quota.providers.<id>]`). */
export interface ManualLimits {
  daily_requests?: number;
  monthly_requests?: number;
  daily_tokens?: number;
  monthly_tokens?: number;
  monthly_usd?: number;
  /** Local hour 0–23 at which daily windows reset. */
  reset_hour: number;
  /** Day of month 1–28 at which monthly windows reset. */
  reset_day: number;
  /** IANA timezone; absent = the hub machine's. */
  timezone?: string;
}

/** hub-store::QuotaConfig */
export interface QuotaConfig {
  probe_key_info: boolean;
  accounts?: Record<string, ManualLimits>;
  providers?: Record<string, ManualLimits>;
}

export interface QuotaLine {
  name: string;
  unit: "requests" | "tokens" | "usd";
  used: number;
  limit: number;
  used_pct: number;
  reset_at_ms: number;
}

export interface QuotaWindow {
  model: string;
  /** e.g. `requests`, `tokens`, `input-tokens`, `tokens-per-day`. */
  name: string;
  limit: number | null;
  remaining: number | null;
  used_pct: number | null;
  reset_at_ms: number | null;
  observed_at_ms: number;
}

export interface KeyInfo {
  fetched_at_ms: number;
  credit_limit_usd?: number;
  credit_remaining_usd?: number;
  credit_reset?: string;
  usage_usd?: number;
  usage_daily_usd?: number;
  usage_monthly_usd?: number;
  free_requests_limit?: number;
  free_requests_remaining?: number;
  balances?: { currency: string; total: number }[];
  available?: boolean;
  error?: string;
}

export type QuotaStatus = "ok" | "warning" | "exhausted" | "unknown";

export interface AccountQuota {
  /** Absent on the viewer API. */
  account_id?: string;
  provider: string;
  provider_name: string;
  label?: string;
  enabled: boolean;
  status: QuotaStatus;
  source: "headers" | "manual" | "key_info" | "none";
  used_pct: number | null;
  reset_at_ms: number | null;
  windows: QuotaWindow[];
  manual?: { limits: ManualLimits; inherited: boolean; lines: QuotaLine[] };
  key_info?: KeyInfo;
  key_info_supported: boolean;
  suggested?: { daily_requests?: number; daily_tokens?: number; notes?: string };
  bridge: boolean;
}

export interface KeyQuota {
  key_id: string;
  name: string;
  prefix: string;
  username: string | null;
  status: QuotaStatus | "revoked" | "expired";
  used_pct: number | null;
  reset_at_ms: number | null;
  lines: QuotaLine[];
}

export interface QuotaDoc {
  warn_at_pct: number;
  /** Owner only. */
  config?: QuotaConfig;
  accounts: AccountQuota[];
  keys: KeyQuota[];
}

// ---------------------------------------------------------------- combos (ADR-012)

export type ComboStrategy = "fallback" | "round-robin" | "cheapest-first" | "decision";

/** Task class of a `decision` combo target (ADR-017); missing means `hard`. */
export type TargetClass = "easy" | "hard";

export interface ComboTarget {
  target: string;
  weight: number;
  class?: TargetClass;
}

/** hub-router::Combo (`[[router.combos]]`). */
export interface Combo {
  name: string;
  description?: string;
  strategy: ComboStrategy;
  targets: ComboTarget[];
}

export interface ComboTest {
  ok: boolean;
  answered_by: string | null;
  attempts: number | null;
  latency_ms: number;
  status: number;
  reply: string | null;
  error: string | null;
}

/** `GET /api/catalog`: the free, signed model & price catalog (ADR-013). */
export interface CatalogStatus {
  auto_update: boolean;
  /** `NINEAIHUB_CATALOG_AUTO_UPDATE` pins `auto_update`. */
  auto_update_locked: boolean;
  /** A signing public key is configured: remote updates are possible. */
  key_configured: boolean;
  url: string;
  source: "builtin" | "remote";
  /** Active catalog version (unix seconds of the source commit). */
  version: number;
  builtin_version: number;
  generated_at: string | null;
  source_commit: string | null;
  fetched_at_ms: number | null;
  last_checked_ms: number | null;
  next_check_ms: number | null;
  last_error: string | null;
  signature_ok: boolean | null;
  providers_updated: number;
  providers_added: number;
  skipped: string[];
}

// ---- Runaway Guard + Secret Shield (ADR-015)

export type GuardMode = "off" | "warn" | "block";
export type GuardState = "ok" | "warned" | "blocked";

export interface GuardConfig {
  mode: GuardMode;
  repeat_turns: number;
  max_rpm: number;
  session_tokens: number;
  session_usd: number;
  block_after: number;
  cooldown_secs: number;
  idle_secs: number;
  max_sessions: number;
  block_status: "auto" | "429" | "400";
}

export interface GuardSession {
  /** First 12 hex chars of the session hash (no prompt text). */
  id: string;
  state: GuardState;
  reason: string | null;
  since_ms: number | null;
  blocked_until_ms: number | null;
  key_id: string | null;
  key_name: string | null;
  client: string | null;
  model: string;
  first_seen_ms: number;
  last_seen_ms: number;
  requests: number;
  tokens: number;
  cost_usd: number;
  requests_last_minute: number;
  blocked_requests: number;
  saved_tokens: number;
  saved_usd: number;
}

export interface GuardTotals {
  warnings: number;
  blocks: number;
  blocked_requests: number;
  saved_tokens: number;
  saved_usd: number;
  resumed: number;
}

export interface ShieldStats {
  requests_scanned: number;
  requests_masked: number;
  secrets_masked: number;
  /** Counts by secret type, never values. */
  by_type: Record<string, number>;
  restored: number;
}

export interface GuardDoc {
  config: GuardConfig;
  sessions: GuardSession[];
  totals: GuardTotals;
  tracked_sessions: number;
  shield: {
    config: { mode: "off" | "mask" | "mask_restore"; allowlist?: string[]; mandatory_for_hub_keys?: boolean };
    stats: ShieldStats;
  };
}

/** `guard` SSE event: a session was warned, blocked, resumed, cleared or expired. */
export interface GuardEvent {
  id: string;
  action: "warn" | "block" | "resume" | "cleared" | "expired";
  reason: string | null;
  key_name: string | null;
  client: string | null;
  ts_ms: number;
  blocked_until_ms: number | null;
}

// ---------------------------------------------------------------- decision router (ADR-017)

export type DecisionProvider = "jev" | "openrouter-jev" | "ollaya" | "openai-chat";

/** hub-store::DecisionConfig (`[decision]`). The API key is never part of it. */
export interface DecisionConfig {
  enabled: boolean;
  provider: DecisionProvider;
  base_url?: string;
  model?: string;
  timeout_ms: number;
  min_confidence: number;
  max_chars: number;
  input_per_mtok?: number;
  output_per_mtok?: number;
}

export interface DecisionPreset {
  id: DecisionProvider;
  name: string;
  ledger: string;
  base_url: string;
  model: string;
  hosted: boolean;
  needs_key: boolean;
  input_per_mtok: number;
  system_one: boolean;
  docs: string;
}

export interface DecisionStats {
  calls: number;
  easy: number;
  hard: number;
  low_confidence: number;
  failures: number;
  skipped: number;
  reused: number;
  cost_usd: number;
  last_latency_ms: number | null;
}

/** `GET /api/decision` (owner). */
export interface DecisionDoc {
  config: DecisionConfig;
  has_key: boolean;
  effective: { url: string; model: string; hosted: boolean };
  presets: DecisionPreset[];
  stats: DecisionStats;
}

/** `POST /api/decision/test`. */
export interface DecisionTest {
  ok: boolean;
  verdict?: { class: TargetClass; confidence: number; model: string; input_tokens: number; output_tokens: number };
  class: TargetClass | null;
  note: string;
  latency_ms: number;
  masked: number;
  cost_usd: number;
  error?: string;
}
