// Usage analytics for the mock hub (`VITE_MOCK=1`): stats with timeline and
// insights, breakdowns, topology and flow events. Deterministic per range so
// screenshots are stable; derived from the live mock request log where it
// matters (topology, flow).
import type {
  BreakdownResponse,
  BreakdownRow,
  DailyPoint,
  Dimension,
  FlowEvent,
  Insight,
  Insights,
  ProviderStat,
  RequestLog,
  SeriesPoint,
  Stats,
  StatsResponse,
  TopoEdge,
  TopoNode,
  Topology,
} from "./types";

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
/** Mock history length for `range=all`. */
const HISTORY_DAYS = 84;

function hash(n: number): number {
  // Small integer hash → [0, 1).
  let x = (n ^ 0x5bd1e995) >>> 0;
  x = Math.imul(x ^ (x >>> 15), 0x2c1b3c6d) >>> 0;
  x = Math.imul(x ^ (x >>> 12), 0x297a2d39) >>> 0;
  return ((x ^ (x >>> 15)) >>> 0) / 4294967296;
}

function midnight(ts: number): number {
  const d = new Date(ts);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** Requests in one local hour bucket starting at `ts`. */
function hourlyRequests(ts: number): number {
  const d = new Date(ts);
  const h = d.getHours();
  const dayIdx = Math.floor((midnight(ts) - midnight(Date.now())) / DAY) + HISTORY_DAYS;
  if (dayIdx < 0) return 0;
  const weekend = d.getDay() === 0 || d.getDay() === 6 ? 0.42 : 1;
  const growth = 0.55 + (dayIdx / HISTORY_DAYS) * 0.55;
  // Two working peaks (late morning, afternoon), quiet nights.
  const curve =
    0.05 + Math.exp(-((h - 11) ** 2) / 6) * 0.95 + Math.exp(-((h - 15.5) ** 2) / 5) * 0.85 + Math.exp(-((h - 21) ** 2) / 3) * 0.25;
  const noise = 0.75 + hash(Math.floor(ts / HOUR)) * 0.5;
  return Math.round(curve * weekend * growth * noise * 92);
}

function point(ts: number, requests: number, seed: number): SeriesPoint {
  const n = hash(seed);
  const input = Math.round(requests * (17_500 + n * 7_000));
  const cached = Math.round(input * (0.46 + n * 0.18));
  const output = Math.round(requests * (780 + n * 260));
  const cost = (input - cached) * 2.6e-6 + cached * 0.3e-6 + output * 12e-6;
  const saved = Math.round(requests * (2_400 + n * 1_900));
  return {
    ts_ms: ts,
    requests,
    errors: Math.round(requests * (0.012 + n * 0.014)),
    input_tokens: input,
    output_tokens: output,
    cached_tokens: cached,
    cost_usd: +cost.toFixed(4),
    saved_tokens: saved,
    saved_usd: +(saved * 3.1e-6 + cost * 0.31).toFixed(4),
  };
}

function hourPoint(ts: number): SeriesPoint {
  return point(ts, hourlyRequests(ts), Math.floor(ts / HOUR));
}

function dayPoint(dayStart: number): SeriesPoint {
  let req = 0;
  for (let h = 0; h < 24; h++) req += hourlyRequests(dayStart + h * HOUR);
  return point(dayStart, req, Math.floor(dayStart / DAY));
}

function sum(points: SeriesPoint[]): SeriesPoint {
  const z: SeriesPoint = {
    ts_ms: 0,
    requests: 0,
    errors: 0,
    input_tokens: 0,
    output_tokens: 0,
    cached_tokens: 0,
    cost_usd: 0,
    saved_tokens: 0,
    saved_usd: 0,
  };
  for (const p of points) {
    z.requests += p.requests;
    z.errors += p.errors;
    z.input_tokens += p.input_tokens;
    z.output_tokens += p.output_tokens;
    z.cached_tokens += p.cached_tokens;
    z.cost_usd += p.cost_usd;
    z.saved_tokens += p.saved_tokens;
    z.saved_usd += p.saved_usd;
  }
  return z;
}

function daysBack(n: number, now: number): number[] {
  const today = midnight(now);
  const out: number[] = [];
  for (let i = n - 1; i >= 0; i--) {
    const d = new Date(today);
    d.setDate(d.getDate() - i);
    out.push(d.getTime());
  }
  return out;
}

const iso = (ts: number) => {
  const d = new Date(ts);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

/** Timeline for a range (hourly for today/24h, daily otherwise) and its window start. */
function timelineOf(range: string, now: number): { bucket: "hour" | "day"; timeline: SeriesPoint[]; since: number } {
  const hourNow = Math.floor(now / HOUR) * HOUR;
  if (range === "today") {
    const start = midnight(now);
    const pts: SeriesPoint[] = [];
    for (let t = start; t <= hourNow; t += HOUR) pts.push(hourPoint(t));
    // The current hour is still filling up.
    const last = pts[pts.length - 1];
    if (last) Object.assign(last, scale(last, (now - hourNow) / HOUR));
    return { bucket: "hour", timeline: pts, since: start };
  }
  if (range === "24h") {
    const pts: SeriesPoint[] = [];
    for (let t = hourNow - 23 * HOUR; t <= hourNow; t += HOUR) pts.push(hourPoint(t));
    const last = pts[pts.length - 1];
    Object.assign(last, scale(last, (now - hourNow) / HOUR));
    return { bucket: "hour", timeline: pts, since: now - DAY };
  }
  const n = range === "7d" ? 7 : range === "30d" ? 30 : range === "90d" ? 90 : HISTORY_DAYS;
  const days = daysBack(n, now);
  const pts = days.map(dayPoint);
  // Today is partial: only the hours so far.
  const today = timelineOf("today", now).timeline;
  pts[pts.length - 1] = { ...sum(today), ts_ms: days[days.length - 1] };
  return { bucket: "day", timeline: pts, since: range === "all" ? 0 : days[0] };
}

function scale(p: SeriesPoint, f: number): SeriesPoint {
  const k = Math.max(0.05, Math.min(1, f));
  const r = (x: number) => Math.round(x * k);
  return {
    ...p,
    requests: r(p.requests),
    errors: r(p.errors),
    input_tokens: r(p.input_tokens),
    output_tokens: r(p.output_tokens),
    cached_tokens: r(p.cached_tokens),
    cost_usd: p.cost_usd * k,
    saved_tokens: r(p.saved_tokens),
    saved_usd: p.saved_usd * k,
  };
}

// Traffic mix used for breakdowns and insights.
const PROVIDER_MIX: [string, number, number][] = [
  // id, share, p50 ms
  ["anthropic", 0.52, 1840],
  ["openrouter", 0.17, 1320],
  ["openai", 0.13, 1510],
  ["groq", 0.07, 410],
  ["gemini", 0.06, 1180],
  ["ollama", 0.05, 3900],
];
const MODEL_MIX: [string, string, number, number][] = [
  ["claude-sonnet-4-5", "anthropic", 0.41, 1790],
  ["claude-opus-4-5", "anthropic", 0.11, 2650],
  ["deepseek/deepseek-chat-v3.1", "openrouter", 0.1, 1420],
  ["gpt-5", "openai", 0.09, 1620],
  ["qwen/qwen3-coder", "openrouter", 0.07, 1180],
  ["moonshotai/kimi-k2-instruct", "groq", 0.07, 410],
  ["gemini-2.5-pro", "gemini", 0.06, 1180],
  ["gpt-5-mini", "openai", 0.04, 880],
  ["qwen2.5-coder:14b", "ollama", 0.05, 3900],
];
const CLIENT_MIX: [string, number, number][] = [
  // id, share, savings weight
  ["claude-code", 0.58, 1.25],
  ["codex", 0.17, 0.8],
  ["cline", 0.11, 0.7],
  ["opencode", 0.09, 0.6],
  ["unknown", 0.05, 0.2],
];
const PROFILE_MIX: [string, number, number][] = [
  ["balanced", 0.55, 1580],
  ["best", 0.14, 2480],
  ["cheap", 0.12, 960],
  ["direct", 0.19, 1700],
];

function rowsFor(total: SeriesPoint, mix: [string, number, number, string?][], seed: number, savingsWeight?: number[]): BreakdownRow[] {
  return mix.map(([key, share, p50, provider], i) => {
    const j = 0.9 + hash(seed * 31 + i) * 0.2;
    const f = share * j;
    const w = savingsWeight?.[i] ?? 1;
    const costW = key.startsWith("claude-opus") ? 2.6 : provider === "ollama" || key === "ollama" || key.includes(":") ? 0 : key === "groq" || provider === "groq" ? 0.25 : 1;
    return {
      key,
      ...(provider ? { provider } : {}),
      requests: Math.round(total.requests * f),
      errors: Math.round(total.errors * f * (0.6 + hash(seed + i) * 0.9)),
      fallbacks: Math.round(total.requests * f * (0.03 + hash(seed * 7 + i) * 0.06)),
      input: Math.round(total.input_tokens * f),
      output: Math.round(total.output_tokens * f),
      cached: Math.round(total.cached_tokens * f * (key.includes("claude") || key === "anthropic" ? 1.5 : 0.6)),
      cost_usd: total.cost_usd * f * costW,
      saved_tokens: Math.round(total.saved_tokens * f * w),
      saved_usd: total.saved_usd * f * w,
      p50_ms: total.requests ? Math.round(p50 * (0.94 + hash(seed * 13 + i) * 0.12)) : null,
    };
  });
}

function breakdownRows(range: string, by: Dimension, now: number, empty: boolean): BreakdownRow[] {
  if (empty) return [];
  const total = sum(timelineOf(range, now).timeline);
  const seed = range.length * 17 + by.length;
  let rows: BreakdownRow[];
  if (by === "provider") rows = rowsFor(total, PROVIDER_MIX, seed);
  else if (by === "model") rows = rowsFor(total, MODEL_MIX.map(([m, p, s, l]) => [m, s, l, p] as [string, number, number, string]), seed);
  else if (by === "client")
    rows = rowsFor(
      total,
      CLIENT_MIX.map(([c, s]) => [c, s, 1600] as [string, number, number]),
      seed,
      CLIENT_MIX.map(([, , w]) => w),
    );
  else rows = rowsFor(total, PROFILE_MIX, seed);
  return rows.filter((r) => r.requests > 0).sort((a, b) => b.requests - a.requests || a.key.localeCompare(b.key));
}

export function mockBreakdown(range: string, by: Dimension, empty: boolean, now = Date.now()): BreakdownResponse {
  return { range: range as BreakdownResponse["range"], by, rows: breakdownRows(range, by, now, empty) };
}

export function mockStats(range: string, empty: boolean, now = Date.now()): StatsResponse {
  const { bucket, timeline, since } = timelineOf(range, now);
  const tl = empty ? timeline.map((p) => ({ ...sum([]), ts_ms: p.ts_ms })) : timeline;
  const t = sum(tl);
  const providers = breakdownRows(range, "provider", now, empty);
  const models = breakdownRows(range, "model", now, empty);
  const clients = breakdownRows(range, "client", now, empty).filter((c) => c.key !== "unknown");
  const fallbacks = providers.reduce((a, r) => a + r.fallbacks, 0);
  const stats: Stats = {
    requests: t.requests,
    errors: t.errors,
    input_tokens: t.input_tokens,
    output_tokens: t.output_tokens,
    cost_usd: t.cost_usd,
    saved_tokens: t.saved_tokens,
    saved_usd: t.saved_usd,
    avg_latency_ms: t.requests ? 1960 : 0,
    by_provider: providers.map(
      (r): ProviderStat => ({
        provider: r.key,
        requests: r.requests,
        errors: r.errors,
        input_tokens: r.input,
        output_tokens: r.output,
        cost_usd: r.cost_usd,
      }),
    ),
    cache_read_tokens: Math.round(t.cached_tokens * 0.86),
    cache_write_tokens: t.cached_tokens - Math.round(t.cached_tokens * 0.86),
    cached_tokens: t.cached_tokens,
    p50_latency_ms: t.requests ? 1640 : 0,
    p95_latency_ms: t.requests ? 7420 : 0,
    error_rate: t.requests ? t.errors / t.requests : 0,
    fallbacks,
    fallback_rate: t.requests ? fallbacks / t.requests : 0,
  };
  const share = (n: number) => (t.requests ? n / t.requests : 0);
  const ins = (r: BreakdownRow | undefined, extra: Partial<Insight> = {}) =>
    r
      ? {
          key: r.key,
          ...(r.provider ? { provider: r.provider } : {}),
          requests: r.requests,
          share: share(r.requests),
          saved_tokens: r.saved_tokens,
          saved_usd: r.saved_usd,
          ...extra,
        }
      : null;
  const fastest = [...providers].filter((p) => p.p50_ms != null && p.requests >= 5).sort((a, b) => a.p50_ms! - b.p50_ms!)[0];
  const saver = [...clients].sort((a, b) => b.saved_usd - a.saved_usd)[0];
  const insights: Insights = {
    fastest_provider: ins(fastest, fastest ? { p50_ms: fastest.p50_ms! } : {}),
    most_used_provider: ins(providers[0]),
    most_used_model: ins(models[0]),
    most_used_client: ins(clients[0]),
    biggest_saver: saver && saver.saved_usd > 0 ? ins(saver) : null,
  };
  // Legacy daily series.
  const legacyDays = range === "today" ? 1 : range === "24h" ? 2 : range === "7d" ? 7 : range === "30d" ? 30 : range === "90d" ? 90 : HISTORY_DAYS;
  const series: DailyPoint[] = daysBack(legacyDays, now).map((d) => {
    const p = empty ? sum([]) : d === midnight(now) ? sum(timelineOf("today", now).timeline) : dayPoint(d);
    return { date: iso(d), requests: p.requests, cost_usd: p.cost_usd, saved_tokens: p.saved_tokens, saved_usd: p.saved_usd };
  });
  return { range: range as StatsResponse["range"], since_ms: since, stats, series, bucket, timeline: tl, insights };
}

/** Topology over the mock request log (same rules as the server). */
export function mockTopology(logs: RequestLog[], window: string, now = Date.now()): Topology {
  const m = /^(\d+)([smh])$/.exec(window);
  const secs = m ? Number(m[1]) * (m[2] === "s" ? 1 : m[2] === "m" ? 60 : 3600) : 900;
  const since = now - secs * 1000;
  const hub: TopoNode = { id: "hub", kind: "hub", key: "hub", requests: 0, errors: 0, fallbacks: 0, tokens: 0, last_seen_ms: 0 };
  const clients = new Map<string, TopoNode>();
  const providers = new Map<string, TopoNode>();
  const models = new Map<string, Map<string, number>>();
  const bump = (n: TopoNode, l: RequestLog) => {
    n.requests += 1;
    if (l.status >= 400 || l.error) n.errors += 1;
    if (l.attempts > 1) n.fallbacks += 1;
    n.tokens += l.input_tokens + l.output_tokens;
    n.last_seen_ms = Math.max(n.last_seen_ms, l.ts_ms);
  };
  for (const l of logs) {
    if (l.ts_ms < since) continue;
    bump(hub, l);
    const c = l.client ?? "unknown";
    if (!clients.has(c)) clients.set(c, { id: `client:${c}`, kind: "client", key: c, requests: 0, errors: 0, fallbacks: 0, tokens: 0, last_seen_ms: 0 });
    bump(clients.get(c)!, l);
    if (l.provider) {
      if (!providers.has(l.provider))
        providers.set(l.provider, { id: `provider:${l.provider}`, kind: "provider", key: l.provider, requests: 0, errors: 0, fallbacks: 0, tokens: 0, last_seen_ms: 0 });
      bump(providers.get(l.provider)!, l);
      if (l.model) {
        const mm = models.get(l.provider) ?? new Map<string, number>();
        mm.set(l.model, (mm.get(l.model) ?? 0) + 1);
        models.set(l.provider, mm);
      }
    }
  }
  const busiest = (a: TopoNode, b: TopoNode) => b.requests - a.requests || a.key.localeCompare(b.key);
  const cl = [...clients.values()].sort(busiest);
  const pr = [...providers.values()].sort(busiest);
  for (const p of pr)
    p.models = [...(models.get(p.key) ?? new Map<string, number>()).entries()]
      .map(([model, requests]) => ({ model, requests }))
      .sort((a, b) => b.requests - a.requests || a.model.localeCompare(b.model));
  const edge = (source: string, target: string, n: TopoNode): TopoEdge => ({
    source,
    target,
    requests: n.requests,
    errors: n.errors,
    fallbacks: n.fallbacks,
    tokens: n.tokens,
    last_seen_ms: n.last_seen_ms,
  });
  return {
    window,
    window_s: secs,
    since_ms: since,
    generated_ms: now,
    nodes: [...cl, hub, ...pr],
    edges: [...cl.map((c) => edge(c.id, "hub", c)), ...pr.map((p) => edge("hub", p.id, p))],
  };
}

export function flowOf(l: RequestLog): FlowEvent {
  return {
    id: l.id,
    ts_ms: l.ts_ms,
    client: l.client ?? "unknown",
    requested_model: l.requested_model,
    provider: l.provider,
    model: l.model,
    status: l.status,
    ok: l.status < 400 && !l.error,
    fallback: l.attempts > 1,
    attempts: l.attempts,
    latency_ms: l.latency_ms,
    tokens: l.input_tokens + l.output_tokens,
    cost_usd: l.cost_usd,
  };
}
