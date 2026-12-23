// Mock data for the Runaway Guard and Secret Shield (ADR-015), `VITE_MOCK=1`.
import { ApiError } from "./api";
import { NO_ROUTE } from "./mockAccounts";
import type { GuardDoc, GuardSession } from "./types";

const EMPTY = typeof window !== "undefined" && new URLSearchParams(window.location.search).has("empty");
const T0 = Date.now();
const MIN = 60_000;

const session = (s: Partial<GuardSession> & Pick<GuardSession, "id" | "state" | "reason">): GuardSession => ({
  since_ms: T0 - 4 * MIN,
  blocked_until_ms: null,
  key_id: null,
  key_name: null,
  client: "claude-code",
  model: "hub/balanced",
  first_seen_ms: T0 - 42 * MIN,
  last_seen_ms: T0 - 20_000,
  requests: 212,
  tokens: 4_180_000,
  cost_usd: 6.12,
  requests_last_minute: 9,
  blocked_requests: 0,
  saved_tokens: 0,
  saved_usd: 0,
  ...s,
});

let sessions: GuardSession[] = EMPTY
  ? []
  : [
      session({
        id: "3f2a9c1e8b7d",
        state: "blocked",
        reason: "the same tool call with the same result repeated 8 times",
        blocked_until_ms: T0 + 7 * MIN,
        key_id: "key_mock_dev1",
        key_name: "minh-laptop",
        blocked_requests: 14,
        saved_tokens: 1_260_000,
        saved_usd: 1.84,
      }),
      session({
        id: "a71c04d95e22",
        state: "warned",
        reason: "more than 120 requests in one minute in this session",
        client: "codex",
        model: "hub/cheap",
        requests: 640,
        tokens: 9_400_000,
        cost_usd: 2.35,
        requests_last_minute: 131,
      }),
    ];

const doc = (): GuardDoc => ({
  config: {
    mode: "block",
    repeat_turns: 6,
    max_rpm: 120,
    session_tokens: 50_000_000,
    session_usd: 20,
    block_after: 3,
    cooldown_secs: 600,
    idle_secs: 3600,
    max_sessions: 10_000,
    block_status: "auto",
  },
  sessions,
  totals: EMPTY
    ? { warnings: 0, blocks: 0, blocked_requests: 0, saved_tokens: 0, saved_usd: 0, resumed: 0 }
    : { warnings: 5, blocks: 2, blocked_requests: 23, saved_tokens: 2_310_000, saved_usd: 3.41, resumed: 1 },
  tracked_sessions: EMPTY ? 0 : 37,
  shield: {
    config: { mode: "mask_restore" },
    stats: EMPTY
      ? { requests_scanned: 0, requests_masked: 0, secrets_masked: 0, by_type: {}, restored: 0 }
      : {
          requests_scanned: 1_904,
          requests_masked: 41,
          secrets_masked: 58,
          by_type: { env_secret: 21, openai_key: 12, github_token: 9, aws_access_key_id: 6, stored_secret: 5, private_key: 3, jwt: 2 },
          restored: 17,
        },
  },
});

export function mockGuardRequest(method: string, p: string): GuardDoc | { resumed: number } | typeof NO_ROUTE {
  if (method === "GET" && p === "/api/guard") return doc();
  const m = /^\/api\/guard\/([^/]+)\/resume$/.exec(p);
  if (method === "POST" && m) {
    const id = decodeURIComponent(m[1]);
    const before = sessions.length;
    sessions = sessions.filter((s) => !s.id.startsWith(id));
    if (sessions.length === before) throw new ApiError(404, `no warned or blocked session with id ${id}`);
    return { resumed: before - sessions.length };
  }
  return NO_ROUTE;
}
