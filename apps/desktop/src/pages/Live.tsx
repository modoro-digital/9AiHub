import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { UseQueryResult } from "@tanstack/react-query";
import { Activity, ArrowRight, CircleAlert, Pause, Play, Route as RouteIcon, Search, Sparkles, Zap } from "lucide-react";
import type { RequestLog } from "@/lib/types";
import { clientLabel, fmtCompact, fmtInt, fmtMs, fmtTime, fmtUsd } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, EmptyState, ErrorState, Input, PageHeader, Segmented, Skeleton, StatusDot } from "@/components/ui/primitives";
import { Sheet } from "@/components/ui/overlay";
import { ProviderAvatar, StatusCode } from "@/components/common";
import { GuardPanel } from "@/components/overview/GuardPanel";
import { currentRole } from "@/lib/connection";

type Filter = "all" | "errors" | "fallback";

export function LivePage({ requests, live }: { requests: UseQueryResult<RequestLog[]>; live: boolean }) {
  const [q, setQ] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [paused, setPaused] = useState<RequestLog[] | null>(null);
  const [selected, setSelected] = useState<RequestLog | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const seen = useRef<Set<string> | null>(null);

  const source = useMemo(() => paused ?? requests.data ?? [], [paused, requests.data]);
  // Rows that arrived after first render get a brief highlight.
  const fresh = useMemo(() => {
    const ids = new Set<string>();
    if (!requests.data) return ids;
    if (!seen.current) {
      seen.current = new Set(requests.data.map((r) => r.id));
      return ids;
    }
    for (const r of requests.data) if (!seen.current.has(r.id)) ids.add(r.id);
    return ids;
  }, [requests.data]);
  useEffect(() => {
    if (!seen.current) return;
    for (const id of fresh) seen.current.add(id);
  }, [fresh]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "/" && document.activeElement?.tagName !== "INPUT") {
        e.preventDefault();
        searchRef.current?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const rows = useMemo(() => {
    const terms = q.toLowerCase().split(/\s+/).filter(Boolean);
    return source.filter((r) => {
      if (filter === "errors" && r.status < 400) return false;
      if (filter === "fallback" && r.attempts <= 1) return false;
      if (!terms.length) return true;
      const hay = `${r.client ?? ""} ${r.requested_model} ${r.provider ?? ""}/${r.model ?? ""} ${r.tier ?? ""} ${r.status} ${r.route_reason}`.toLowerCase();
      return terms.every((t) => hay.includes(t));
    });
  }, [source, q, filter]);

  const totals = useMemo(() => {
    const xs = source.slice(0, 50);
    return {
      n: xs.length,
      errors: xs.filter((r) => r.status >= 400).length,
      fallback: xs.filter((r) => r.attempts > 1).length,
      p50: median(xs.map((r) => r.latency_ms)),
      saved: xs.reduce((a, r) => a + r.squeeze_saved_tokens, 0),
    };
  }, [source]);

  return (
    <>
      <PageHeader
        title="Live"
        description="Every request, the route it took, and why."
        actions={
          <>
            <span
              className={cn(
                "flex h-7 items-center gap-2 rounded-lg border border-line px-2.5 text-[12px]",
                paused ? "text-warn" : live ? "text-good" : "text-faint",
              )}
              role="status"
            >
              <StatusDot state={paused ? "cooldown" : live ? "ok" : "idle"} pulse={!paused && live} />
              {paused ? "Paused" : live ? "Streaming" : "Polling every 3s"}
            </span>
            <Button
              size="sm"
              variant="outline"
              onClick={() => setPaused(paused ? null : (requests.data ?? []))}
              aria-pressed={!!paused}
            >
              {paused ? <Play /> : <Pause />}
              {paused ? "Resume" : "Pause"}
            </Button>
          </>
        }
      />

      <div className="mb-3 grid grid-cols-2 gap-3 md:grid-cols-4">
        <MiniStat icon={<Activity />} label="Last 50 requests" value={fmtInt(totals.n)} />
        <MiniStat icon={<Zap />} label="Median latency" value={totals.n ? fmtMs(totals.p50) : "–"} />
        <MiniStat icon={<RouteIcon />} label="Fell back" value={`${totals.fallback}`} sub={totals.errors ? `${totals.errors} failed` : "0 failed"} />
        <MiniStat icon={<Sparkles />} label="Tokens squeezed" value={fmtCompact(totals.saved)} />
      </div>

      {currentRole() === "admin" && <GuardPanel className="mb-3" />}

      <Card className="overflow-hidden">
        <div className="flex flex-wrap items-center gap-2 border-b border-line px-3 py-2.5">
          <div className="relative min-w-[220px] flex-1">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" aria-hidden />
            <Input
              ref={searchRef}
              value={q}
              onChange={(e) => setQ(e.target.value)}
              placeholder="Filter by client, model, provider, status…"
              aria-label="Filter requests"
              className="h-8 border-transparent bg-transparent pl-8 focus:bg-bg/60"
            />
            <kbd className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 rounded border border-line px-1 text-[10.5px] text-faint">
              /
            </kbd>
          </div>
          <Segmented
            label="Filter"
            value={filter}
            onChange={setFilter}
            options={[
              { value: "all", label: "All" },
              { value: "fallback", label: "Fallbacks" },
              { value: "errors", label: "Errors" },
            ]}
          />
        </div>

        {requests.isError && !requests.data ? (
          <ErrorState error={requests.error} onRetry={() => requests.refetch()} className="m-4" />
        ) : requests.isLoading ? (
          <div className="space-y-2 p-4">
            {Array.from({ length: 8 }).map((_, i) => (
              <Skeleton key={i} className="h-8" />
            ))}
          </div>
        ) : rows.length === 0 ? (
          source.length === 0 ? (
            <EmptyState
              icon={<Activity />}
              title="Waiting for the first request"
              description="Point a tool at 9AIHub and send a prompt. Requests stream in here as they happen."
            />
          ) : (
            <EmptyState icon={<Search />} title="No matching requests" description="Try a different filter." />
          )
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full min-w-[880px] text-left text-[12.5px]">
              <thead>
                <tr className="border-b border-line text-[11.5px] text-faint">
                  <Th className="pl-4">Time</Th>
                  <Th>Client</Th>
                  <Th>Requested → served</Th>
                  <Th>Tier</Th>
                  <Th>Status</Th>
                  <Th right>Latency</Th>
                  <Th right>Tokens in / out</Th>
                  <Th right>Saved</Th>
                  <Th right className="pr-4">
                    Cost
                  </Th>
                </tr>
              </thead>
              <tbody>
                {rows.map((r) => (
                  <tr
                    key={r.id}
                    tabIndex={0}
                    onClick={() => setSelected(r)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        setSelected(r);
                      }
                    }}
                    aria-label={`Request ${r.requested_model} at ${fmtTime(r.ts_ms)}, status ${r.status}`}
                    className={cn(
                      "group h-10 cursor-pointer border-b border-line/60 transition-colors last:border-0 hover:bg-surface-2/60 focus-visible:bg-surface-2 focus-visible:outline-none",
                      fresh.has(r.id) && "animate-flash",
                      selected?.id === r.id && "bg-surface-2",
                    )}
                  >
                    <td className="pl-4 font-mono text-[11.5px] text-faint tabular">{fmtTime(r.ts_ms)}</td>
                    <td className="text-muted">{clientLabel(r.client)}</td>
                    <td className="max-w-[300px]">
                      <div className="flex items-center gap-1.5 font-mono text-[11.5px]">
                        <span className="w-[104px] shrink-0 truncate text-faint" title={r.requested_model}>{r.requested_model}</span>
                        <ArrowRight className="size-3 shrink-0 text-faint" aria-hidden />
                        {r.provider && <ProviderAvatar id={r.provider} size="sm" />}
                        <span className="truncate text-fg">{r.model ?? "–"}</span>
                        {r.attempts > 1 && (
                          <Badge tone="warn" className="h-4.5 px-1 font-sans text-[10px]" title={`${r.attempts} attempts`}>
                            ↻{r.attempts}
                          </Badge>
                        )}
                      </div>
                    </td>
                    <td className="text-muted">{r.tier ?? <span className="text-faint">direct</span>}</td>
                    <td>
                      <StatusCode code={r.status} />
                    </td>
                    <td className="text-right text-muted tabular">{fmtMs(r.latency_ms)}</td>
                    <td className="text-right text-muted tabular">
                      {fmtCompact(r.input_tokens)} <span className="text-faint">/</span> {fmtCompact(r.output_tokens)}
                    </td>
                    <td className={cn("text-right tabular", r.squeeze_saved_tokens ? "text-good" : "text-faint")}>
                      {r.squeeze_saved_tokens ? `−${fmtCompact(r.squeeze_saved_tokens)}` : "–"}
                    </td>
                    <td className="pr-4 text-right text-fg tabular">
                      {r.billing === "subscription" ? (
                        <Badge tone="accent" title="Served by your subscription via its official CLI: $0 to the hub">
                          Subscription
                        </Badge>
                      ) : (
                        fmtUsd(r.cost_usd, { precise: true })
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>

      <RequestDrawer log={selected} onClose={() => setSelected(null)} />
    </>
  );
}

function median(xs: number[]): number {
  if (!xs.length) return 0;
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.floor(s.length / 2)];
}

function Th({ children, right, className }: { children: ReactNode; right?: boolean; className?: string }) {
  return (
    <th scope="col" className={cn("h-9 px-2 font-medium whitespace-nowrap", right && "text-right", className)}>
      {children}
    </th>
  );
}

function MiniStat({ icon, label, value, sub }: { icon: ReactNode; label: string; value: string; sub?: string }) {
  return (
    <Card className="flex items-center gap-3 px-4 py-3">
      <span className="grid size-8 place-items-center rounded-lg bg-surface-2 text-faint [&_svg]:size-4">{icon}</span>
      <div className="min-w-0">
        <p className="truncate text-[11.5px] text-faint">{label}</p>
        <p className="text-[16px] leading-tight font-semibold tabular">
          {value}
          {sub && <span className="ml-2 text-[11.5px] font-normal text-faint">{sub}</span>}
        </p>
      </div>
    </Card>
  );
}

/** Split "a → b → c" style reasons into steps for a readable timeline. */
function reasonSteps(reason: string): string[] {
  // ADR-017: a leading `decision: …` note is its own step.
  const m = reason.match(/^(decision: .*?); (combo '.*)$/);
  const rest = m ? m[2] : reason;
  return [
    ...(m ? [m[1]] : []),
    ...rest
      .split(/\s(?:→|->)\s|\s·\s/)
      .map((s) => s.trim())
      .filter(Boolean),
  ];
}

/** `easy` / `hard` from a decision-router route reason (ADR-017), if any. */
function decisionClass(reason: string): string | null {
  const m = reason.match(/^decision: (easy|hard)\b/);
  return m ? m[1] : null;
}

function RequestDrawer({ log, onClose }: { log: RequestLog | null; onClose: () => void }) {
  const r = log;
  return (
    <Sheet
      open={!!r}
      onClose={onClose}
      label="Request details"
      title={
        r && (
          <div className="flex min-w-0 items-center gap-2.5">
            <StatusCode code={r.status} />
            <div className="min-w-0">
              <p className="truncate font-mono text-[13px] text-fg">{r.requested_model}</p>
              <p className="text-[11.5px] text-faint">
                {new Date(r.ts_ms).toLocaleString("en-US")} · {clientLabel(r.client)}
              </p>
            </div>
          </div>
        )
      }
    >
      {r && (
        <div className="space-y-6">
          <section aria-labelledby="why">
            <h3 id="why" className="mb-2.5 flex items-center gap-2 text-[12px] font-medium text-faint">
              <RouteIcon className="size-3.5" /> Why this route
            </h3>
            <div className="rounded-xl border border-line bg-surface p-4">
              <ol className="space-y-2.5">
                {reasonSteps(r.route_reason).map((s, i, all) => (
                  <li key={i} className="flex gap-3 text-[12.5px]">
                    <span
                      className={cn(
                        "mt-1.5 size-1.5 shrink-0 rounded-full",
                        i === all.length - 1 ? (r.status < 400 ? "bg-good" : "bg-bad") : "bg-line-strong",
                      )}
                      aria-hidden
                    />
                    <span className={i === all.length - 1 ? "text-fg" : "text-muted"}>{s}</span>
                  </li>
                ))}
              </ol>
              <div className="mt-4 flex flex-wrap items-center gap-2 border-t border-line pt-3 text-[12px]">
                <span className="text-faint">Served by</span>
                {r.provider && <ProviderAvatar id={r.provider} size="sm" />}
                <span className="font-mono text-fg">
                  {r.provider ?? "–"}/{r.model ?? "–"}
                </span>
                {r.tier && <Badge tone="accent">{r.tier}</Badge>}
                {decisionClass(r.route_reason) && <Badge tone="outline">decision: {decisionClass(r.route_reason)}</Badge>}
                {r.profile && <Badge tone="outline">hub/{r.profile}</Badge>}
              </div>
            </div>
          </section>

          {r.error && (
            <section aria-labelledby="err">
              <h3 id="err" className="mb-2.5 flex items-center gap-2 text-[12px] font-medium text-bad">
                <CircleAlert className="size-3.5" /> Error
              </h3>
              <pre className="overflow-x-auto rounded-xl border border-bad/30 bg-bad/6 p-3 font-mono text-[11.5px] whitespace-pre-wrap text-fg">
                {r.error}
              </pre>
            </section>
          )}

          <section aria-labelledby="metrics">
            <h3 id="metrics" className="mb-2.5 text-[12px] font-medium text-faint">
              Metrics
            </h3>
            <dl className="grid grid-cols-2 gap-px overflow-hidden rounded-xl border border-line bg-line">
              <Metric label="Latency" value={fmtMs(r.latency_ms)} />
              <Metric label="Time to first token" value={r.ttft_ms != null ? fmtMs(r.ttft_ms) : "–"} />
              <Metric label="Attempts" value={String(r.attempts)} />
              <Metric label="Streaming" value={r.stream ? "Yes" : "No"} />
              <Metric label="Input tokens" value={fmtInt(r.input_tokens)} />
              <Metric label="Output tokens" value={fmtInt(r.output_tokens)} />
              <Metric label="Cache read / write" value={`${fmtCompact(r.cache_read_tokens)} / ${fmtCompact(r.cache_write_tokens)}`} />
              <Metric label="Squeeze saved" value={r.squeeze_saved_tokens ? `${fmtInt(r.squeeze_saved_tokens)} tok` : "–"} good={!!r.squeeze_saved_tokens} />
              <Metric
                label="Cost"
                value={r.billing === "subscription" ? "$0 · subscription" : fmtUsd(r.cost_usd, { precise: true })}
              />
              <Metric label="Saved vs. baseline" value={fmtUsd(r.saved_usd, { precise: true })} good={r.saved_usd > 0} />
            </dl>
          </section>

          <section aria-labelledby="meta">
            <h3 id="meta" className="mb-2.5 text-[12px] font-medium text-faint">
              Details
            </h3>
            <dl className="space-y-1.5 text-[12px]">
              <Row k="Request ID" v={r.id} />
              <Row k="Client format" v={r.client_format} />
              <Row k="Account" v={r.account_id ?? "–"} />
            </dl>
          </section>
        </div>
      )}
    </Sheet>
  );
}

function Metric({ label, value, good }: { label: string; value: string; good?: boolean }) {
  return (
    <div className="bg-surface px-3.5 py-2.5">
      <dt className="text-[11.5px] text-faint">{label}</dt>
      <dd className={cn("mt-0.5 text-[13px] font-medium tabular", good ? "text-good" : "text-fg")}>{value}</dd>
    </div>
  );
}
function Row({ k, v }: { k: string; v: string }) {
  return (
    <div className="flex justify-between gap-4">
      <dt className="text-faint">{k}</dt>
      <dd className="truncate font-mono text-muted">{v}</dd>
    </div>
  );
}
