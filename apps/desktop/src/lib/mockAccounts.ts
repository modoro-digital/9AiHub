// Mock of the ADR-008 endpoints (accounts, hub keys, audit log, Cloudflare
// public access) for `VITE_MOCK=1`. Stateful for the tab, deterministic data.
//
// Sign-in on the mock (`?login`): any username below, any password except
// "wrong". The owner has 2FA on: any 6 digits pass. `?as=user` / `?as=owner`
// start already signed in.
import { ApiError } from "./api";
import { currentSession } from "./connection";
import type {
  AuditEntry,
  HubKey,
  HubUser,
  KeyUsage,
  LoginResult,
  ModelEntry,
  MyUsage,
  NewKey,
  PublicSetup,
  PublicState,
  RequestLog,
  SessionState,
  UserPatch,
  Zone,
} from "./types";

const now = () => Date.now();
const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const clone = <T,>(x: T): T => JSON.parse(JSON.stringify(x)) as T;

function nextMidnight(): number {
  const d = new Date();
  d.setHours(24, 0, 0, 0);
  return d.getTime();
}
function nextMonth(): number {
  const d = new Date();
  return new Date(d.getFullYear(), d.getMonth() + 1, 1).getTime();
}

const usage = (requests: number, input: number, output: number, cost: number, errors = 0): KeyUsage => ({
  requests,
  errors,
  input_tokens: input,
  output_tokens: output,
  cost_usd: cost,
});

let users: HubUser[] = [
  { id: "usr_owner", username: "owner", role: "owner", disabled: false, totp_enabled: true, created_at_ms: now() - 40 * DAY, last_login_ms: now() - 2 * HOUR, locked_until_ms: 0 },
  { id: "usr_alice", username: "alice", role: "user", disabled: false, totp_enabled: false, created_at_ms: now() - 21 * DAY, last_login_ms: now() - 26 * 60_000, locked_until_ms: 0 },
  { id: "usr_bao", username: "bao", role: "user", disabled: false, totp_enabled: true, created_at_ms: now() - 9 * DAY, last_login_ms: now() - 3 * DAY, locked_until_ms: now() + 14 * 60_000 },
  { id: "usr_chris", username: "chris", role: "user", disabled: true, totp_enabled: false, created_at_ms: now() - 30 * DAY, last_login_ms: now() - 12 * DAY, locked_until_ms: 0 },
];

function key(
  id: string,
  name: string,
  user: string | null,
  prefix: string,
  limits: Partial<HubKey>,
  today: KeyUsage,
  month: KeyUsage,
  extra: Partial<HubKey> = {},
): HubKey {
  const u = users.find((x) => x.id === user);
  return {
    id,
    name,
    user_id: user,
    username: u?.username ?? null,
    prefix,
    daily_tokens: null,
    monthly_tokens: null,
    daily_usd: null,
    monthly_usd: null,
    rpm: null,
    models: [],
    expires_at_ms: null,
    revoked_at_ms: null,
    created_at_ms: now() - 12 * DAY,
    last_used_ms: now() - 4 * 60_000,
    status: "active",
    usage: { today, month },
    live: { reserved_tokens: 0, in_flight: 0, requests_last_minute: 0 },
    resets: { day_ms: nextMidnight(), month_ms: nextMonth() },
    ...limits,
    ...extra,
  };
}

let keys: HubKey[] = [
  key(
    "key_alice_laptop",
    "alice · laptop",
    "usr_alice",
    "sk-hub-u-7Hq2",
    { daily_tokens: 500_000, monthly_tokens: 8_000_000, daily_usd: 5, rpm: 30, models: ["hub/*", "anthropic/claude-*"] },
    usage(184, 318_400, 61_200, 3.12),
    usage(2_960, 4_710_000, 902_000, 48.4),
    { live: { reserved_tokens: 4_096, in_flight: 1, requests_last_minute: 6 } },
  ),
  key(
    "key_alice_ci",
    "alice · CI",
    "usr_alice",
    "sk-hub-u-Zp0c",
    { daily_tokens: 200_000, rpm: 10, models: ["hub/cheap"] },
    usage(41, 176_000, 12_300, 0.21),
    usage(920, 2_480_000, 190_000, 3.7),
    { expires_at_ms: now() + 18 * DAY },
  ),
  key(
    "key_bao",
    "bao · cursor",
    "usr_bao",
    "sk-hub-u-mB4e",
    { monthly_tokens: 3_000_000, monthly_usd: 30, rpm: 20 },
    usage(66, 92_000, 31_000, 0.94),
    usage(1_402, 2_640_000, 330_000, 27.1),
  ),
  key(
    "key_owner_phone",
    "owner · phone",
    "usr_owner",
    "sk-hub-u-Qe9w",
    {},
    usage(12, 18_200, 6_100, 0.16),
    usage(380, 610_000, 142_000, 5.9),
  ),
  key(
    "key_chris",
    "chris · old laptop",
    "usr_chris",
    "sk-hub-u-k31R",
    { daily_tokens: 100_000 },
    usage(0, 0, 0, 0),
    usage(57, 84_000, 9_000, 0.6),
    { status: "revoked", revoked_at_ms: now() - 6 * DAY, last_used_ms: now() - 13 * DAY },
  ),
];

function audit(ago: number, actor: string, ip: string | null, action: string, target: string | null, detail: string | null, ok = true): AuditEntry {
  return { id: 0, ts_ms: now() - ago, actor, ip, action, target, detail, ok };
}

let auditLog: AuditEntry[] = [
  audit(2 * 60_000, "owner:owner", "203.0.113.24", "key.update", "key_alice_laptop", "PATCH /api/keys/key_alice_laptop"),
  audit(26 * 60_000, "user:alice", "198.51.100.7", "login", null, "public"),
  audit(41 * 60_000, "anonymous:admin", "192.0.2.180", "login.failed", null, "unknown user", false),
  audit(42 * 60_000, "anonymous:admin", "192.0.2.180", "login.failed", null, "unknown user", false),
  audit(43 * 60_000, "anonymous:root", "192.0.2.180", "login.failed", null, "unknown user", false),
  audit(2 * HOUR, "owner:owner", "203.0.113.24", "login", null, "public"),
  audit(3 * HOUR, "user:bao", "198.51.100.33", "login.failed", null, "wrong password (locked 15m)", false),
  audit(5 * HOUR, "owner:owner", "127.0.0.1", "key.create", "key_owner_phone", "POST /api/keys"),
  audit(6 * DAY, "owner:owner", "127.0.0.1", "key.revoke", "key_chris", "DELETE /api/keys/key_chris"),
  audit(6 * DAY + HOUR, "owner:owner", "127.0.0.1", "user.update", "usr_chris", "PATCH /api/users/usr_chris"),
  audit(9 * DAY, "owner:owner", "127.0.0.1", "user.create", "bao", "POST /api/users"),
  audit(10 * DAY, "owner:owner", "127.0.0.1", "public.setup", null, "POST /api/public/setup"),
  audit(10 * DAY + 60_000, "admin-token", "127.0.0.1", "public.token.set", null, "POST /api/public/token"),
].map((e, i) => ({ ...e, id: 100 - i }));

const ZONES: Zone[] = [
  { id: "zone_example", name: "example.com", account_id: "acc_cf1", account_name: "My account" },
  { id: "zone_lab", name: "my-lab.dev", account_id: "acc_cf1", account_name: "My account" },
];

let cfToken = true;
let pub: PublicState = {
  enabled: true,
  mode: "named",
  hostname: "hub.example.com",
  zone_name: "example.com",
  zone_id: "zone_example",
  tunnel_id: "c1744f8b-faa1-48a4-9e5c-02ac921467fa",
  quick_hosts: [],
  allow_owner_key: false,
  has_api_token: true,
  owner: "owner",
  cloudflared: "/usr/local/bin/cloudflared",
  tunnel: { state: "running", message: "4 connections to Cloudflare", url: "https://hub.example.com", pid: 48213, since_ms: now() - 10 * DAY },
  service: "http://127.0.0.1:31391",
};

function publicView(): PublicState {
  return clone({ ...pub, has_api_token: cfToken, owner: users.find((u) => u.role === "owner")?.username ?? null });
}

function sessionOf(u: HubUser): SessionState {
  return {
    user: { id: u.id, username: u.username, role: u.role, totp_enabled: u.totp_enabled },
    csrf: "mock-csrf",
    expires_at_ms: now() + 7 * DAY,
    public: true,
  };
}

export function mockSessionFor(username: string): SessionState {
  return sessionOf(users.find((u) => u.username === username) ?? users[1]);
}

let pendingTotp: string | null = null;

/** `/auth/login` and `/auth/login/totp` on the mock. */
export async function mockAuth(path: string, body: unknown): Promise<LoginResult> {
  await new Promise((r) => setTimeout(r, 350));
  if (path === "/auth/login") {
    const b = body as { username: string; password: string };
    const u = users.find((x) => x.username.toLowerCase() === b.username.toLowerCase());
    if (!u || !b.password || b.password === "wrong") throw new Error("Wrong username or password.");
    if (u.disabled) throw new Error("This account is disabled. Ask the hub owner.");
    if (u.locked_until_ms > now())
      throw new Error(`Too many failed sign-ins. Try again in ${Math.ceil((u.locked_until_ms - now()) / 60_000)} min.`);
    if (u.totp_enabled) {
      pendingTotp = u.id;
      return { totp_required: true, challenge: "mock-challenge" };
    }
    return sessionOf(u);
  }
  const b = body as { code: string };
  const u = users.find((x) => x.id === pendingTotp);
  if (!u) throw new Error("The sign-in expired. Start again.");
  if (!/^\d{6}$/.test(b.code)) throw new Error("That code is not right. Codes change every 30 seconds.");
  pendingTotp = null;
  return sessionOf(u);
}

/** Which mock key "made" a request log (stable per log id). */
export function mockKeyOf(logId: string): string | null {
  let h = 0;
  for (const c of logId) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  const active = ["key_alice_laptop", "key_alice_ci", "key_bao", "key_owner_phone"];
  return h % 3 === 0 ? null : active[h % active.length];
}

function viewKey(k: HubKey): HubKey {
  return { ...k, username: users.find((u) => u.id === k.user_id)?.username ?? null };
}

function me(): SessionState["user"] {
  const s = currentSession();
  if (!s) throw new ApiError(400, "sign in with an account to use /api/me (the admin token has no account)");
  return s.user;
}

function series(days: number, ids: string[]): MyUsage["series"] {
  const out: MyUsage["series"] = [];
  const scale = ids.length ? ids.length : 0;
  for (let i = days - 1; i >= 0; i--) {
    const d = new Date(now() - i * DAY);
    const day = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    const wave = 0.55 + 0.45 * Math.sin(i / 2.3) * Math.cos(i / 5.1);
    const weekend = d.getDay() === 0 || d.getDay() === 6 ? 0.35 : 1;
    const req = Math.round(60 * scale * wave * weekend);
    out.push({ day, usage: usage(req, req * 1650, req * 310, req * 0.017, Math.round(req * 0.02)) });
  }
  return out;
}

export const NO_ROUTE = Symbol("no-route");

interface Ctx {
  logs: RequestLog[];
  models: () => ModelEntry[];
  redact: (l: RequestLog) => RequestLog;
}

/** Handles the ADR-008 paths; returns NO_ROUTE for everything else. */
export function mockAccountsRequest(method: string, url: URL, body: unknown, ctx: Ctx): unknown {
  const p = url.pathname;
  const seg = p.split("/").filter(Boolean);

  // ---- users
  if (p === "/api/users" && method === "GET")
    return users.map((u) => ({
      ...u,
      keys: keys.filter((k) => k.user_id === u.id && k.status !== "revoked").length,
      sessions: u.disabled ? 0 : u.role === "owner" ? 2 : 1,
    }));
  if (p === "/api/users" && method === "POST") {
    const b = body as { username: string; password: string; role?: string };
    const name = b.username?.trim() ?? "";
    if (!/^[A-Za-z0-9._-]{2,32}$/.test(name)) throw new ApiError(400, "username must be 2-32 letters, digits, '.', '_' or '-'");
    if ((b.password ?? "").length < 10) throw new ApiError(400, "password must be at least 10 characters");
    if (users.some((u) => u.username.toLowerCase() === name.toLowerCase())) throw new ApiError(409, "that username is taken");
    const u: HubUser = { id: `usr_${name}`, username: name, role: "user", disabled: false, totp_enabled: false, created_at_ms: now(), last_login_ms: null, locked_until_ms: 0 };
    users = [...users, u];
    auditLog = [audit(0, "owner:owner", "127.0.0.1", "user.create", name, "POST /api/users"), ...auditLog];
    return u;
  }
  if (seg[1] === "users" && seg[2]) {
    const u = users.find((x) => x.id === seg[2] || x.username === seg[2]);
    if (!u) throw new ApiError(404, "no such user");
    if (seg[3] === "totp") return seg[4] === "setup" ? { secret: "JBSWY3DPEHPK3PXP", uri: "otpauth://totp/9AIHub:mock?secret=JBSWY3DPEHPK3PXP&issuer=9AIHub" } : { totp_enabled: true };
    if (method === "PATCH") {
      const b = body as UserPatch;
      if (b.disabled !== undefined) {
        if (u.role === "owner") throw new ApiError(400, "the owner account can't be disabled");
        u.disabled = b.disabled;
      }
      if (b.password !== undefined && b.password.length < 10) throw new ApiError(400, "password must be at least 10 characters");
      if (b.unlock) u.locked_until_ms = 0;
      if (b.reset_totp) u.totp_enabled = false;
      auditLog = [audit(0, "owner:owner", "127.0.0.1", "user.update", u.id, `PATCH /api/users/${u.id}`), ...auditLog];
      return u;
    }
    if (method === "DELETE") {
      if (u.role === "owner") throw new ApiError(400, "the owner account can't be deleted");
      users = users.filter((x) => x.id !== u.id);
      keys = keys.filter((k) => k.user_id !== u.id);
      auditLog = [audit(0, "owner:owner", "127.0.0.1", "user.delete", u.id, `DELETE /api/users/${u.id}`), ...auditLog];
      return undefined;
    }
  }

  // ---- keys
  if (p === "/api/keys" && method === "GET") {
    const uid = url.searchParams.get("user_id");
    return keys.filter((k) => !uid || k.user_id === uid).map(viewKey);
  }
  if (p === "/api/keys" && method === "POST") {
    const b = body as NewKey;
    const name = b.name?.trim() ?? "";
    if (!name || name.length > 80) throw new ApiError(400, "name must be 1-80 characters");
    const owner = b.user ? users.find((u) => u.id === b.user || u.username === b.user) : users.find((u) => u.role === "owner");
    if (b.user && !owner) throw new ApiError(404, "no such user");
    const token = `sk-hub-u-${Array.from({ length: 40 }, (_, i) => "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789"[(i * 17 + name.length * 7 + keys.length * 13) % 57]).join("")}`;
    const k = key(
      `key_${Math.random().toString(36).slice(2, 14)}`,
      name,
      owner?.id ?? null,
      token.slice(0, 13),
      {
        daily_tokens: b.daily_tokens || null,
        monthly_tokens: b.monthly_tokens || null,
        daily_usd: b.daily_usd || null,
        monthly_usd: b.monthly_usd || null,
        rpm: b.rpm || null,
        models: b.models ?? [],
        expires_at_ms: b.expires_in_days ? now() + b.expires_in_days * DAY : null,
      },
      usage(0, 0, 0, 0),
      usage(0, 0, 0, 0),
      { created_at_ms: now(), last_used_ms: null },
    );
    keys = [k, ...keys];
    auditLog = [audit(0, "owner:owner", "127.0.0.1", "key.create", k.id, "POST /api/keys"), ...auditLog];
    return { key: viewKey(k), token };
  }
  if (seg[1] === "keys" && seg[2]) {
    const k = keys.find((x) => x.id === seg[2]);
    if (!k) throw new ApiError(404, "no such key");
    if (method === "PATCH") {
      const b = body as Partial<NewKey>;
      if (b.name !== undefined) k.name = b.name.trim();
      for (const f of ["daily_tokens", "monthly_tokens", "daily_usd", "monthly_usd", "rpm"] as const)
        if (b[f] !== undefined) k[f] = b[f] || null;
      if (b.models !== undefined) k.models = b.models;
      if (b.expires_in_days !== undefined) k.expires_at_ms = b.expires_in_days ? now() + b.expires_in_days * DAY : null;
      auditLog = [audit(0, "owner:owner", "127.0.0.1", "key.update", k.id, `PATCH /api/keys/${k.id}`), ...auditLog];
      return viewKey(k);
    }
    if (method === "DELETE") {
      k.revoked_at_ms = k.revoked_at_ms ?? now();
      k.status = "revoked";
      auditLog = [audit(0, "owner:owner", "127.0.0.1", "key.revoke", k.id, `DELETE /api/keys/${k.id}`), ...auditLog];
      return viewKey(k);
    }
  }

  // ---- audit
  if (p === "/api/audit" && method === "GET") {
    const limit = Number(url.searchParams.get("limit") ?? 200);
    const before = url.searchParams.get("before");
    return auditLog.filter((e) => !before || e.id < Number(before)).slice(0, limit);
  }

  // ---- public access
  if (p === "/api/public" && method === "GET") return publicView();
  if (p === "/api/public" && method === "PATCH") {
    const b = body as { allow_owner_key?: boolean };
    if (b.allow_owner_key !== undefined) pub.allow_owner_key = b.allow_owner_key;
    return publicView();
  }
  if (p === "/api/public/token") {
    if (method === "DELETE") {
      cfToken = false;
      return publicView();
    }
    const b = body as { token: string };
    if (!b.token || b.token.trim().length < 20) throw new ApiError(400, "Cloudflare rejected the token (401): Invalid API Token");
    cfToken = true;
    return { zones: ZONES };
  }
  if (p === "/api/public/zones") {
    if (!cfToken) throw new ApiError(400, "paste a Cloudflare API token first");
    return { zones: ZONES };
  }
  if (p === "/api/public/setup") {
    const b = body as PublicSetup;
    const z = ZONES.find((x) => x.id === b.zone_id);
    if (!z) throw new ApiError(400, "that zone is not visible to this token");
    const sub = b.subdomain.trim().toLowerCase();
    if (sub && !/^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/.test(sub)) throw new ApiError(400, "subdomain must be letters, digits and '-'");
    const host = sub ? `${sub}.${z.name}` : z.name;
    pub = {
      ...pub,
      enabled: true,
      mode: "named",
      hostname: host,
      zone_name: z.name,
      zone_id: z.id,
      tunnel_id: "8d1f2b70-3a7e-4c55-9d0e-6f1b9a2c4e11",
      allow_owner_key: !!b.allow_owner_key,
      tunnel: { state: "running", message: "connected", url: `https://${host}`, pid: 51002, since_ms: now() },
    };
    return publicView();
  }
  if (p === "/api/public/quick") {
    pub = {
      ...pub,
      enabled: true,
      mode: "quick",
      quick_hosts: ["quiet-lamp-river.trycloudflare.com"],
      tunnel: { state: "running", message: "quick tunnel", url: "https://quiet-lamp-river.trycloudflare.com", pid: 51007, since_ms: now() },
    };
    return publicView();
  }
  if (p === "/api/public/start") {
    if (pub.mode === "named" && !pub.hostname) throw new ApiError(400, "set up a domain first (or use a quick tunnel)");
    pub = {
      ...pub,
      enabled: true,
      tunnel: { state: "running", message: "connected", url: pub.mode === "named" ? `https://${pub.hostname}` : pub.tunnel.url, pid: 51011, since_ms: now() },
    };
    return publicView();
  }
  if (p === "/api/public/stop") {
    const b = (body ?? {}) as { teardown?: boolean };
    pub = { ...pub, enabled: false, quick_hosts: [], tunnel: { state: "stopped", message: null, url: null, pid: null, since_ms: now() } };
    if (b.teardown) pub = { ...pub, hostname: null, tunnel_id: null, zone_id: null, zone_name: null, mode: "named" };
    return { ...publicView(), teardown_errors: [] };
  }

  // ---- usage by key
  if (p === "/api/usage/keys") {
    const range = url.searchParams.get("range") ?? "today";
    const month = !["today", "24h"].includes(range);
    return {
      range,
      rows: keys
        .map((k) => ({
          key_id: k.id,
          name: k.name,
          prefix: k.prefix,
          username: users.find((u) => u.id === k.user_id)?.username ?? null,
          revoked: k.status === "revoked",
          usage: month ? k.usage.month : k.usage.today,
        }))
        .sort((a, b) => b.usage.input_tokens + b.usage.output_tokens - (a.usage.input_tokens + a.usage.output_tokens)),
    };
  }

  // ---- me
  if (seg[1] === "me") {
    const u = me();
    const mine = keys.filter((k) => u.role === "owner" || k.user_id === u.id);
    if (p === "/api/me" && method === "GET") return users.find((x) => x.id === u.id);
    if (p === "/api/me/keys") return mine.map(viewKey);
    if (p === "/api/me/models") {
      const all = ctx.models();
      if (u.role === "owner") return all;
      const globs = mine.filter((k) => k.status === "active").map((k) => k.models ?? []);
      const ok = (id: string) => globs.some((g) => !g.length || g.some((x) => new RegExp(`^${x.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*").replace(/\?/g, ".")}$`, "i").test(id)));
      return all.filter((m) => ok(m.id));
    }
    if (p === "/api/me/usage") {
      const days = Number(url.searchParams.get("days") ?? 30);
      const ids = mine.map((k) => k.id);
      const s = series(days, ids);
      const total = s.reduce(
        (a, x) => usage(a.requests + x.usage.requests, a.input_tokens + x.usage.input_tokens, a.output_tokens + x.usage.output_tokens, a.cost_usd + x.usage.cost_usd, a.errors + x.usage.errors),
        usage(0, 0, 0, 0),
      );
      const recent = ctx.logs
        .filter((l) => {
          const k = mockKeyOf(l.id);
          return k !== null && ids.includes(k);
        })
        .slice(0, 50)
        .map((l) => ({ ...ctx.redact(l), key_id: mockKeyOf(l.id) }));
      return { days, total, series: s, recent } satisfies MyUsage;
    }
    if (p === "/api/me/password") {
      const b = body as { current: string; new?: string };
      if (!b.current || b.current === "wrong") throw new ApiError(403, "current password is wrong");
      if ((b.new ?? "").length < 10) throw new ApiError(400, "password must be at least 10 characters");
      return users.find((x) => x.id === u.id);
    }
    if (p === "/api/me/totp/setup") return { secret: "JBSWY3DPEHPK3PXP", uri: `otpauth://totp/9AIHub:${u.username}?secret=JBSWY3DPEHPK3PXP&issuer=9AIHub` };
    if (p === "/api/me/totp/enable") {
      const b = body as { code: string };
      if (!/^\d{6}$/.test(b.code ?? "")) throw new ApiError(400, "that code is not right");
      const x = users.find((y) => y.id === u.id);
      if (x) x.totp_enabled = true;
      return { totp_enabled: true };
    }
    if (p === "/api/me/totp/disable") {
      const x = users.find((y) => y.id === u.id);
      if (x) x.totp_enabled = false;
      return { totp_enabled: false };
    }
  }
  return NO_ROUTE;
}
