// Typed client for the 9AIHub admin API (docs/admin-api.md).
import { getConnection, IS_MOCK } from "./connection";
import type {
  Account,
  AccountHealth,
  AccountPatch,
  BreakdownResponse,
  Dimension,
  FlowEvent,
  ClientDetails,
  ClientInfo,
  ConnectOptions,
  ConnectReport,
  CreatedCustomProvider,
  ModelEntry,
  NewAccount,
  NewCustomProvider,
  ProfilesDoc,
  ProviderView,
  Range,
  RequestLog,
  Settings,
  StatsResponse,
  Status,
  TestResult,
  Topology,
} from "./types";

export * from "./types";

export class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
    this.name = "ApiError";
  }
}

type Method = "GET" | "POST" | "PUT" | "PATCH" | "DELETE";

async function request<T>(method: Method, path: string, body?: unknown): Promise<T> {
  if (IS_MOCK) {
    const { mockRequest } = await import("./mock");
    return mockRequest<T>(method, path, body);
  }
  const conn = await getConnection();
  let res: Response;
  try {
    res = await fetch(`${conn.base_url}${path}`, {
      method,
      headers: {
        Authorization: `Bearer ${conn.admin_token}`,
        ...(body !== undefined ? { "Content-Type": "application/json" } : {}),
      },
      body: body !== undefined ? JSON.stringify(body) : undefined,
    });
  } catch {
    throw new ApiError(0, `Cannot reach 9AIHub at ${conn.base_url}`);
  }
  if (!res.ok) {
    let msg = `${res.status} ${res.statusText}`;
    try {
      const j = (await res.json()) as { error?: string };
      if (j?.error) msg = j.error;
    } catch {
      /* not JSON */
    }
    if (res.status === 401) msg = "Unauthorized: the admin token is missing or wrong (`9aihub key --show` prints it).";
    throw new ApiError(res.status, msg);
  }
  if (res.status === 204) return undefined as T;
  const text = await res.text();
  return (text ? JSON.parse(text) : undefined) as T;
}

const enc = encodeURIComponent;

export const api = {
  status: () => request<Status>("GET", "/api/status"),
  stats: (range: Range) => request<StatsResponse>("GET", `/api/stats?range=${range}`),
  requests: (limit = 100) => request<RequestLog[]>("GET", `/api/requests?limit=${limit}`),
  providers: () => request<ProviderView[]>("GET", "/api/providers"),
  addAccount: (provider: string, body: NewAccount) =>
    request<Account>("POST", `/api/providers/${enc(provider)}/accounts`, body),
  createCustomProvider: (body: NewCustomProvider) =>
    request<CreatedCustomProvider>("POST", "/api/custom-providers", body),
  deleteCustomProvider: (id: string) => request<void>("DELETE", `/api/custom-providers/${enc(id)}`),
  patchAccount: (id: string, body: AccountPatch) => request<Account>("PATCH", `/api/accounts/${enc(id)}`, body),
  deleteAccount: (id: string) => request<void>("DELETE", `/api/accounts/${enc(id)}`),
  testAccount: (id: string, model?: string) =>
    request<TestResult>("POST", `/api/accounts/${enc(id)}/test`, model ? { model } : {}),
  profiles: () => request<ProfilesDoc>("GET", "/api/profiles"),
  saveProfiles: (doc: ProfilesDoc) => request<ProfilesDoc>("PUT", "/api/profiles", doc),
  settings: () => request<Settings>("GET", "/api/settings"),
  saveSettings: (s: Settings) => request<Settings>("PUT", "/api/settings", s),
  clients: () => request<ClientInfo[]>("GET", "/api/clients"),
  connectClient: (id: string, opts?: ConnectOptions) =>
    request<ConnectReport>("POST", `/api/clients/${enc(id)}/connect`, opts ?? {}),
  clientDetails: (id: string) => request<ClientDetails>("GET", `/api/clients/${enc(id)}`),
  previewClient: (id: string, opts: ConnectOptions) =>
    request<{ instructions: string }>("POST", `/api/clients/${enc(id)}/preview`, opts),
  disconnectClient: (id: string) => request<ConnectReport>("POST", `/api/clients/${enc(id)}/disconnect`),
  models: () => request<ModelEntry[]>("GET", "/api/models"),
  breakdown: (range: Range, by: Dimension) =>
    request<BreakdownResponse>("GET", `/api/usage/breakdown?range=${range}&by=${by}`),
  topology: (window = "15m") => request<Topology>("GET", `/api/topology?window=${enc(window)}`),
};

export type HubEvent =
  | { type: "request"; data: RequestLog }
  | { type: "health"; data: AccountHealth[] }
  | { type: "flow"; data: FlowEvent };

/**
 * Subscribe to `/api/events`. Uses fetch streaming (EventSource can't send the
 * Authorization header). Calls `onState(false)` on failure so callers can fall
 * back to polling; reconnects with backoff. Returns an unsubscribe function.
 */
export function subscribeEvents(onEvent: (e: HubEvent) => void, onState: (live: boolean) => void): () => void {
  let stopped = false;
  const ctrl = new AbortController();

  if (IS_MOCK) {
    let unsub: (() => void) | null = null;
    void import("./mock").then(({ mockSubscribe }) => {
      if (stopped) return;
      onState(true);
      unsub = mockSubscribe(onEvent);
    });
    return () => {
      stopped = true;
      unsub?.();
    };
  }

  const run = async (attempt: number): Promise<void> => {
    if (stopped) return;
    try {
      const conn = await getConnection();
      const res = await fetch(`${conn.base_url}/api/events`, {
        headers: { Authorization: `Bearer ${conn.admin_token}`, Accept: "text/event-stream" },
        signal: ctrl.signal,
      });
      if (!res.ok || !res.body) throw new Error(`events: ${res.status}`);
      onState(true);
      attempt = 0;
      const reader = res.body.pipeThrough(new TextDecoderStream()).getReader();
      let buf = "";
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        buf += value;
        let idx: number;
        while ((idx = buf.search(/\r?\n\r?\n/)) >= 0) {
          const chunk = buf.slice(0, idx);
          buf = buf.slice(idx).replace(/^\r?\n\r?\n/, "");
          let event = "message";
          const data: string[] = [];
          for (const line of chunk.split(/\r?\n/)) {
            if (line.startsWith("event:")) event = line.slice(6).trim();
            else if (line.startsWith("data:")) data.push(line.slice(5).replace(/^ /, ""));
          }
          if (!data.length) continue;
          try {
            const parsed: unknown = JSON.parse(data.join("\n"));
            if (event === "request") onEvent({ type: "request", data: parsed as RequestLog });
            else if (event === "health") onEvent({ type: "health", data: parsed as AccountHealth[] });
            else if (event === "flow") onEvent({ type: "flow", data: parsed as FlowEvent });
          } catch {
            /* ignore malformed frame */
          }
        }
      }
      throw new Error("events stream closed");
    } catch {
      if (stopped) return;
      onState(false);
      const delay = Math.min(30_000, 1000 * 2 ** Math.min(attempt, 5));
      setTimeout(() => void run(attempt + 1), delay);
    }
  };
  void run(0);

  return () => {
    stopped = true;
    ctrl.abort();
  };
}

/** The proxy key for AI tools: from the shell, else from `/api/status` (browser mode). */
export async function getProxyKey(): Promise<string> {
  const conn = await getConnection();
  if (conn.api_key) return conn.api_key;
  return (await api.status()).api_key;
}
