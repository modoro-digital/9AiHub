import type { Connection, LoginResult, Role, SessionState } from "./types";

export const IS_MOCK = import.meta.env.VITE_MOCK === "1" || import.meta.env.VITE_MOCK === "true";

/** Admin token in a browser on this computer (legacy `?token=`; localhost only). */
const ADMIN_KEY = "9aihub.token";
/** Viewer token for this tab only (never localStorage). */
const VIEW_KEY = "9aihub.view";

export const VIEWER_PREFIX = "sk-hub-view-";
export const ADMIN_PREFIX = "sk-hub-admin-";

const MOCK_CONN = {
  base_url: "http://127.0.0.1:31391",
  api_key: "sk-hub-mock7Qp2xV9kLm4Zr8TnB3wYc6Hd1Fs5Ga0",
  admin_token: "sk-hub-admin-mockAdm1nT0kenXyZ123456789ab",
};

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/** The page is served from this computer (admin sign-in is only allowed here). */
export function isLocalOrigin(): boolean {
  const h = window.location.hostname.replace(/^\[|\]$/g, "").toLowerCase();
  return h === "localhost" || h.endsWith(".localhost") || h === "::1" || /^127\./.test(h);
}

function storage(kind: "session" | "local"): Storage | null {
  try {
    return kind === "session" ? window.sessionStorage : window.localStorage;
  } catch {
    return null;
  }
}

/**
 * Move tokens out of the address bar once, at startup:
 *  - `#/…?view=<viewer token>` (the share link) → sessionStorage.
 *  - `?token=<admin token>` (legacy, localhost only) → localStorage.
 * The fragment never reaches the server or tunnel logs; stripping it keeps it
 * out of browser history and screenshots too.
 */
function captureUrlTokens() {
  if (typeof window === "undefined" || isTauri()) return;
  const url = new URL(window.location.href);
  let changed = false;
  const [route, query = ""] = url.hash.replace(/^#/, "").split("?");
  const hp = new URLSearchParams(query);
  const view = hp.get("view");
  if (view) {
    storage("session")?.setItem(VIEW_KEY, view.trim());
    hp.delete("view");
    const rest = hp.toString();
    url.hash = `${route || "/"}${rest ? `?${rest}` : ""}`;
    changed = true;
  }
  const admin = url.searchParams.get("token");
  if (admin) {
    if (isLocalOrigin()) storage("local")?.setItem(ADMIN_KEY, admin.trim());
    url.searchParams.delete("token");
    changed = true;
  }
  if (changed) window.history.replaceState(null, "", url.toString());
}
captureUrlTokens();

/** Mock dev server: `?login` shows the sign-in screen instead of auto-admin. */
function mockWantsLogin(): boolean {
  return IS_MOCK && new URLSearchParams(window.location.search).has("login");
}

let cached: Promise<Connection> | null = null;

/** The signed-in account (ADR-008), once `restoreSession()` or a login found one. */
let session: SessionState | null = null;

export const currentSession = () => session;

/** Mock dev server: the fake account session lives in this tab only. */
const MOCK_SESSION = "9aihub.mock.session";

/**
 * Who this UI acts as, or `null` when a browser must sign in first.
 *  - Tauri: always admin (the shell hands over the admin token).
 *  - Browser: a viewer token from the share link wins; then an account session
 *    (the owner gets the full dashboard, a basic user their own keys and usage);
 *    an admin token works only on this computer (the admin API refuses anything else anyway).
 */
export function currentRole(): Role | null {
  if (isTauri()) return "admin";
  if (storage("session")?.getItem(VIEW_KEY)) return "viewer";
  if (session) return session.user.role === "owner" ? "admin" : "user";
  if (IS_MOCK) return mockWantsLogin() && !storage("local")?.getItem(ADMIN_KEY) ? null : "admin";
  if (storage("local")?.getItem(ADMIN_KEY) && isLocalOrigin()) return "admin";
  return null;
}

/**
 * Look for an existing account session (`GET /auth/session`, the cookie is
 * HttpOnly so only the hub can tell). Resolves to the role, or null.
 */
export async function restoreSession(): Promise<Role | null> {
  if (isTauri() || storage("session")?.getItem(VIEW_KEY)) return currentRole();
  if (IS_MOCK) {
    const as = new URLSearchParams(window.location.search).get("as");
    if (as === "user" || as === "owner") {
      const { mockSessionFor } = await import("./mockAccounts");
      storage("session")?.setItem(MOCK_SESSION, JSON.stringify(mockSessionFor(as === "owner" ? "owner" : "alice")));
    }
    const raw = storage("session")?.getItem(MOCK_SESSION);
    session = raw ? (JSON.parse(raw) as SessionState) : null;
    cached = null;
    return currentRole();
  }
  try {
    const res = await fetch(`${browserBase()}/auth/session`, { credentials: "same-origin" });
    session = res.ok ? ((await res.json()) as SessionState) : null;
  } catch {
    session = null;
  }
  cached = null;
  return currentRole();
}

/**
 * Resolve where the hub lives and which token to present.
 *  - Tauri: ask the shell (`get_connection`), which started (or attached to) the server
 *    and returns `{ base_url, api_key, admin_token }`.
 *  - Browser served by the hub: same origin (or VITE_HUB_URL in dev); the token comes
 *    from the share link / sign-in screen.
 */
export function getConnection(): Promise<Connection> {
  if (!cached) {
    cached = resolve().catch((e) => {
      cached = null;
      throw e;
    });
  }
  return cached;
}

function browserBase(): string {
  const envUrl = import.meta.env.VITE_HUB_URL as string | undefined;
  return (envUrl && envUrl.length > 0 ? envUrl : window.location.origin).replace(/\/$/, "");
}

async function resolve(): Promise<Connection> {
  const role = currentRole();
  if (session && role && role !== "viewer") {
    const base_url = IS_MOCK ? MOCK_CONN.base_url : browserBase();
    return { base_url, api_key: "", admin_token: "", token: "", role, auth: "session", csrf: session.csrf, user: session.user };
  }
  if (IS_MOCK) {
    const view = storage("session")?.getItem(VIEW_KEY) ?? "";
    return role === "viewer"
      ? { base_url: MOCK_CONN.base_url, api_key: "", admin_token: "", token: view, role }
      : { ...MOCK_CONN, token: MOCK_CONN.admin_token, role: "admin" };
  }
  if (isTauri()) {
    const { invoke } = await import("@tauri-apps/api/core");
    // The server may still be booting; retry briefly.
    let lastErr: unknown;
    for (let i = 0; i < 20; i++) {
      try {
        const c = await invoke<Omit<Connection, "token" | "role">>("get_connection");
        return { ...c, token: c.admin_token, role: "admin" };
      } catch (e) {
        lastErr = e;
        await new Promise((r) => setTimeout(r, 250));
      }
    }
    throw new Error(`Hub server did not start: ${String(lastErr)}`);
  }
  const base_url = browserBase();
  if (role === "viewer") {
    const token = storage("session")?.getItem(VIEW_KEY) ?? "";
    return { base_url, api_key: "", admin_token: "", token, role };
  }
  const admin_token = storage("local")?.getItem(ADMIN_KEY) ?? "";
  return { base_url, api_key: "", admin_token, token: admin_token, role: "admin" };
}

export class SignInError extends Error {}

/**
 * Validate a pasted token against the hub and remember it. Viewer tokens are
 * kept for this tab only; admin tokens only on this computer.
 */
export async function signIn(raw: string): Promise<Role> {
  const token = raw.trim().replace(/^Bearer\s+/i, "");
  // A whole share link pasted: take the fragment's `view=`.
  const fromLink = /[#?&]view=([^&\s]+)/.exec(token)?.[1];
  const t = fromLink ? decodeURIComponent(fromLink) : token;
  const role: Role | null = t.startsWith(VIEWER_PREFIX) ? "viewer" : t.startsWith(ADMIN_PREFIX) ? "admin" : null;
  if (!role)
    throw new SignInError(
      t.startsWith("sk-hub-")
        ? "That is the proxy key for AI tools; it can’t open the dashboard."
        : "That doesn’t look like a 9AIHub token (sk-hub-view-… or sk-hub-admin-…).",
    );
  if (role === "admin" && !isLocalOrigin() && !IS_MOCK)
    throw new SignInError("Admin tokens only work on the hub’s own computer. Ask for a view-only link instead.");
  if (!IS_MOCK) {
    const path = role === "viewer" ? "/view/api/status" : "/api/status";
    let res: Response;
    try {
      res = await fetch(`${browserBase()}${path}`, { headers: { Authorization: `Bearer ${t}` } });
    } catch {
      throw new SignInError("Can’t reach the hub. Check the link and that the tunnel is still running.");
    }
    if (res.status === 401) throw new SignInError("This token is not valid (it may have been rotated or revoked).");
    if (res.status === 403) {
      const j = (await res.json().catch(() => ({}))) as { error?: string };
      throw new SignInError(j.error ?? "Access refused.");
    }
    if (res.status === 429) throw new SignInError("Too many attempts. Wait a minute and try again.");
    if (!res.ok) throw new SignInError(`The hub answered ${res.status}.`);
  }
  if (role === "viewer") storage("session")?.setItem(VIEW_KEY, t);
  else storage("local")?.setItem(ADMIN_KEY, t);
  cached = null;
  return role;
}

/** Result of the first sign-in step: signed in, or a TOTP code is needed. */
export type PasswordStep = { role: Role } | { challenge: string };

async function authPost(path: string, body: unknown): Promise<LoginResult> {
  if (IS_MOCK) {
    const { mockAuth } = await import("./mockAccounts");
    try {
      return await mockAuth(path, body);
    } catch (e) {
      throw new SignInError(e instanceof Error ? e.message : String(e));
    }
  }
  let res: Response;
  try {
    res = await fetch(`${browserBase()}${path}`, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
  } catch {
    throw new SignInError("Can’t reach the hub. Check the address and that it is running.");
  }
  const j = (await res.json().catch(() => ({}))) as { error?: string };
  if (res.ok) return j as LoginResult;
  if (res.status === 429) throw new SignInError(j.error ?? "Too many attempts. Wait a minute and try again.");
  if (res.status === 401) throw new SignInError(j.error ?? "Wrong username or password.");
  throw new SignInError(j.error ?? `The hub answered ${res.status}.`);
}

function adopt(r: LoginResult): PasswordStep {
  if ("totp_required" in r) return { challenge: r.challenge };
  session = r;
  if (IS_MOCK) storage("session")?.setItem(MOCK_SESSION, JSON.stringify(r));
  cached = null;
  return { role: currentRole() ?? "user" };
}

/** Sign in with an account (username + password). May ask for a TOTP code next. */
export async function signInPassword(username: string, password: string): Promise<PasswordStep> {
  return adopt(await authPost("/auth/login", { username: username.trim(), password }));
}

/** Second step: the 6-digit code from the authenticator app. */
export async function signInTotp(challenge: string, code: string): Promise<Role> {
  const step = adopt(await authPost("/auth/login/totp", { challenge, code: code.replace(/\s+/g, "") }));
  if ("challenge" in step) throw new SignInError("Unexpected answer from the hub.");
  return step.role;
}

/** Forget browser tokens and end an account session (no-op in the desktop app). */
export function signOut() {
  const s = session;
  if (s && !IS_MOCK) {
    void fetch(`${browserBase()}/auth/logout`, {
      method: "POST",
      credentials: "same-origin",
      headers: { "X-CSRF-Token": s.csrf },
    }).catch(() => {});
  }
  session = null;
  storage("session")?.removeItem(MOCK_SESSION);
  storage("session")?.removeItem(VIEW_KEY);
  storage("local")?.removeItem(ADMIN_KEY);
  cached = null;
}

/** Fired when the hub rejects the browser session (revoked link, wrong token). */
export const UNAUTHORIZED_EVENT = "9aihub:unauthorized";
