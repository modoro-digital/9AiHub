import type { ClientInfo } from "@/lib/types";

export type ClientStatus = "connected" | "detected" | "manual" | "missing";

/** Card/detail status: connected wins; then installed (auto vs manual setup); else not installed. */
export function clientStatus(c: ClientInfo): ClientStatus {
  if (c.connected) return "connected";
  if (!c.detected) return "missing";
  return c.mode === "auto" ? "detected" : "manual";
}

export const STATUS_LABEL: Record<ClientStatus, string> = {
  connected: "Connected",
  detected: "Detected",
  manual: "Manual",
  missing: "Not installed",
};

const RANK: Record<ClientStatus, number> = { connected: 0, detected: 1, manual: 2, missing: 3 };

/** Connected first, then installed tools, keeping the server's order inside each group. */
export function sortClients<T extends ClientInfo>(list: T[]): T[] {
  return list
    .map((c, i) => ({ c, i }))
    .sort((a, b) => RANK[clientStatus(a.c)] - RANK[clientStatus(b.c)] || a.i - b.i)
    .map((x) => x.c);
}

export type Filter = "all" | "detected" | "connected";

export function matchesFilter(c: ClientInfo, f: Filter): boolean {
  if (f === "connected") return c.connected;
  if (f === "detected") return c.detected || c.connected;
  return true;
}

export function matchesQuery(c: ClientInfo, q: string): boolean {
  const terms = q.toLowerCase().split(/\s+/).filter(Boolean);
  const hay = `${c.id} ${c.name} ${c.description ?? ""} ${c.mode}`.toLowerCase();
  return terms.every((t) => hay.includes(t));
}
