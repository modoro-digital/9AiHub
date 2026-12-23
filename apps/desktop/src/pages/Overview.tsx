import { useMemo, useState } from "react";
import type { UseQueryResult } from "@tanstack/react-query";
import {
  Activity,
  ArrowRight,
  Cable,
  Check,
  CircleDollarSign,
  DatabaseZap,
  KeyRound,
  Send,
  Sparkles,
  Wallet,
} from "lucide-react";
import { navigate } from "@/lib/router";
import { dispatchAction } from "@/lib/actions";
import { useClients, useProfiles, useProviders, useStats, useStatus } from "@/lib/queries";
import type { Range, RequestLog, SeriesPoint } from "@/lib/types";
import { clientLabel, fmtCompact, fmtInt, fmtMs, fmtRelative, fmtUsd } from "@/lib/format";
import { cn } from "@/lib/utils";
import { useIsViewer } from "@/lib/session";
import { Badge, Button, Card, CardHeader, ErrorState, PageHeader, Segmented, Skeleton, StatusDot } from "@/components/ui/primitives";
import { ProviderAvatar, StatusCode } from "@/components/common";
import { KpiCard } from "@/components/overview/KpiCard";
import { LiveFlow } from "@/components/overview/LiveFlow";
import { InsightsPanel } from "@/components/overview/InsightsPanel";
import { GuardPanel } from "@/components/overview/GuardPanel";
import { currentRole } from "@/lib/connection";
import { SavingsTimeline } from "@/components/overview/SavingsTimeline";
import { CACHE_COLOR, pctText, RANGE_OPTIONS, rangeLong } from "@/components/overview/shared";

export function OverviewPage({ requests }: { requests: UseQueryResult<RequestLog[]> }) {
  const [range, setRange] = useState<Range>("today");
  const stats = useStats(range);
  const today = useStats("today");
  const providers = useProviders();
  const clients = useClients();
  const status = useStatus();
  const viewer = useIsViewer();

  const hasAccounts = (providers.data ?? []).some((p) => p.accounts.length > 0);
  const hasClient = (clients.data ?? []).some((c) => c.connected);
  const hasRequest = (requests.data?.length ?? 0) > 0 || (today.data?.stats.requests ?? 0) > 0;
  const onboardingReady = providers.isSuccess && clients.isSuccess && requests.isSuccess;
  const showOnboarding = !viewer && onboardingReady && !(hasAccounts && hasClient && hasRequest);

  const s = stats.data?.stats;
  const timeline: SeriesPoint[] = useMemo(
    () =>
      stats.data?.timeline ??
      (stats.data?.series ?? []).map((p) => ({
        ts_ms: new Date(`${p.date}T00:00:00`).getTime(),
        requests: p.requests,
        errors: 0,
        input_tokens: 0,
        output_tokens: 0,
        cached_tokens: 0,
        cost_usd: p.cost_usd,
        saved_tokens: p.saved_tokens,
        saved_usd: p.saved_usd,
      })),
    [stats.data],
  );
  const col = (k: keyof SeriesPoint) => timeline.map((p) => p[k] as number);
  const loading = stats.isLoading;
  const cached = s?.cached_tokens ?? 0;
  const inputAll = (s?.input_tokens ?? 0) + cached;

  return (
    <>
      <PageHeader
        title="Overview"
        description={
          viewer ? "A live, read-only view of this hub's traffic." : "Everything flowing through your local router, at a glance."
        }
        actions={
          <>
            {status.data && (
              <Badge tone="outline" className="h-7 gap-1.5 rounded-lg px-2.5 text-[12px]">
                <span className="text-faint">Profile</span>
                <span className="font-mono text-fg">hub/{status.data.default_profile}</span>
              </Badge>
            )}
            <Segmented
              label="Overview range"
              value={range}
              onChange={setRange}
              options={RANGE_OPTIONS.filter((o) => o.value !== "90d" && o.value !== "all")}
            />
          </>
        }
      />

      {showOnboarding && (
        <Onboarding hasAccounts={hasAccounts} hasClient={hasClient} hasRequest={hasRequest} />
      )}

      {stats.isError ? (
        <ErrorState error={stats.error} onRetry={() => stats.refetch()} className="mb-3" />
      ) : (
        <div className="grid grid-cols-1 gap-3 min-[420px]:grid-cols-2 md:grid-cols-3 xl:grid-cols-5">
          <KpiCard
            label="Requests"
            icon={<Activity />}
            loading={loading}
            value={s ? fmtInt(s.requests) : ""}
            sub={
              s && s.requests
                ? `${fmtMs(s.p50_latency_ms ?? s.avg_latency_ms)} p50 · ${pctText(s.error_rate ?? s.errors / s.requests)} errors`
                : "No traffic yet"
            }
            spark={col("requests")}
            color="var(--c-accent)"
            highlight
          />
          <KpiCard
            label="Tokens saved"
            icon={<Sparkles />}
            loading={loading}
            value={s ? fmtCompact(s.saved_tokens) : ""}
            unit="tok"
            sub={s && s.input_tokens ? `Squeeze · ${pctText(s.saved_tokens / (s.input_tokens + s.saved_tokens))} of input` : "Compresses tool output"}
            spark={col("saved_tokens")}
            color="var(--c-series-2)"
          />
          <KpiCard
            label="Saved"
            icon={<CircleDollarSign />}
            loading={loading}
            value={s ? fmtUsd(s.saved_usd) : ""}
            tone={s && s.saved_usd > 0 ? "good" : undefined}
            sub={s && s.cost_usd + s.saved_usd > 0 ? `${pctText(s.saved_usd / (s.cost_usd + s.saved_usd), 0)} below direct pricing` : "vs. a direct baseline"}
            spark={col("saved_usd")}
            color="var(--c-good)"
          />
          <KpiCard
            label="Spent"
            icon={<Wallet />}
            loading={loading}
            value={s ? fmtUsd(s.cost_usd) : ""}
            sub={s ? `${fmtCompact(s.input_tokens)} in · ${fmtCompact(s.output_tokens)} out` : ""}
            spark={col("cost_usd")}
            color="var(--c-series-1)"
          />
          <KpiCard
            label="Cached tokens"
            icon={<DatabaseZap />}
            loading={loading}
            value={s ? fmtCompact(cached) : ""}
            unit="tok"
            sub={inputAll ? `${pctText(cached / inputAll, 0)} of prompt served from cache` : "Prompt-cache reads + writes"}
            spark={col("cached_tokens")}
            color={CACHE_COLOR}
          />
        </div>
      )}

      <div className="mt-3 grid grid-cols-1 gap-3 lg:grid-cols-3">
        <Card className="flex flex-col overflow-hidden lg:col-span-2">
          <CardHeader
            title={
              <span className="flex items-center gap-2">
                Live flow
                <span className="flex items-center gap-1.5 text-[11.5px] font-normal text-faint">
                  <StatusDot state="ok" pulse /> last 15 min
                </span>
              </span>
            }
            description="Your tools on the left, providers on the right. Every request travels through the hub."
            actions={
              <div className="hidden items-center gap-3 text-[11.5px] text-faint sm:flex" aria-label="Legend">
                <LegendDot color="var(--c-accent)" label="OK" />
                <LegendDot color="var(--c-warn)" label="Fallback" />
                <LegendDot color="var(--c-bad)" label="Error" />
              </div>
            }
          />
          <div className="flex flex-1 items-center px-5 pt-5 pb-5">
            <LiveFlow />
          </div>
        </Card>

        <Card className="flex flex-col overflow-hidden">
          <CardHeader
            title="Insights"
            description={`For ${rangeLong(range)}`}
            actions={
              <Button size="sm" variant="ghost" onClick={() => navigate("usage")}>
                Usage <ArrowRight />
              </Button>
            }
          />
          <div className="mt-2 flex-1">
            {stats.isError ? null : <InsightsPanel insights={stats.data?.insights} stats={s} loading={loading} />}
          </div>
        </Card>
      </div>

      {currentRole() === "admin" && <GuardPanel className="mt-3" />}

      <div className="mt-3 grid grid-cols-1 gap-3 lg:grid-cols-3">
        <Card className="lg:col-span-2">
          <CardHeader
            title="Savings ledger"
            description="Squeeze + cheaper fallbacks vs. paying the requested model directly."
          />
          <div className="flex items-center gap-4 px-5 pt-3 text-[12px] text-muted">
            <Legend color="var(--c-good)" label="Saved" value={s ? fmtUsd(s.saved_usd) : "–"} />
            <Legend color="var(--c-series-1)" label="Spent" value={s ? fmtUsd(s.cost_usd) : "–"} />
          </div>
          <div className="px-3 pt-2 pb-3">
            {loading ? (
              <Skeleton className="m-2 h-[210px]" />
            ) : (
              <SavingsTimeline data={timeline} bucket={stats.data?.bucket ?? "day"} height={220} />
            )}
          </div>
        </Card>

        <Card className="flex flex-col">
          <CardHeader
            title="Provider health"
            actions={
              <Button size="sm" variant="ghost" onClick={() => navigate("providers")}>
                {viewer ? "Details" : "Manage"} <ArrowRight />
              </Button>
            }
          />
          <div className="flex-1 px-2 pt-2 pb-2">
            {providers.isLoading ? (
              <div className="space-y-2 p-3">
                {[0, 1, 2, 3].map((i) => (
                  <Skeleton key={i} className="h-9" />
                ))}
              </div>
            ) : providers.isError ? (
              <ErrorState error={providers.error} onRetry={() => providers.refetch()} className="m-3" />
            ) : (
              <ul>
                {[...providers.data!]
                  .filter((p) => p.accounts.length > 0)
                  .sort(
                    (a, b) =>
                      (s?.by_provider.find((x) => x.provider === b.id)?.requests ?? 0) -
                      (s?.by_provider.find((x) => x.provider === a.id)?.requests ?? 0),
                  )
                  .slice(0, 7)
                  .map((p) => {
                    const total = p.accounts.length;
                    const ok = p.accounts.filter((a) => a.health.state === "ok").length;
                    const cd = p.accounts.filter((a) => a.health.state === "cooldown").length;
                    const stat = s?.by_provider.find((b) => b.provider === p.id);
                    return (
                      <li key={p.id} className="flex items-center gap-3 rounded-lg px-3 py-2 hover:bg-surface-2/50">
                        <ProviderAvatar id={p.id} name={p.name} size="sm" />
                        <div className="min-w-0 flex-1">
                          <p className="truncate text-[13px] text-fg">{p.name}</p>
                        </div>
                        <span className="text-[11.5px] text-faint tabular">{stat ? `${fmtCompact(stat.requests)} req` : ""}</span>
                        <span className="flex w-[64px] items-center justify-end gap-1" aria-label={`${ok} of ${total} accounts healthy`}>
                          {p.accounts.map((a) => (
                            <span key={a.id} title={`${a.label}: ${a.health.state}`}>
                              <StatusDot
                                state={a.health.state === "ok" ? "ok" : a.health.state === "cooldown" ? "cooldown" : "disabled"}
                              />
                            </span>
                          ))}
                        </span>
                        {cd > 0 && <span className="sr-only">{cd} cooling down</span>}
                      </li>
                    );
                  })}
                {providers.data!.every((p) => p.accounts.length === 0) && (
                  <li className="px-3 py-8 text-center text-[12.5px] text-faint">No provider keys yet.</li>
                )}
              </ul>
            )}
          </div>
          {providers.data && <HealthSummary accounts={providers.data.flatMap((p) => p.accounts.map((a) => a.health.state))} />}
        </Card>
      </div>

      <div className="mt-3 grid grid-cols-1 gap-3 lg:grid-cols-3">
        {!viewer && <ActiveProfile />}
        <Card className={viewer ? "lg:col-span-3" : "lg:col-span-2"}>
          <CardHeader
            title="Recent requests"
            actions={
              <Button size="sm" variant="ghost" onClick={() => navigate("live")}>
                Open Live <ArrowRight />
              </Button>
            }
          />
          <div className="px-2 pt-2 pb-2">
            {requests.isLoading ? (
              <div className="space-y-2 p-3">
                {[0, 1, 2].map((i) => (
                  <Skeleton key={i} className="h-8" />
                ))}
              </div>
            ) : (requests.data?.length ?? 0) === 0 ? (
              <p className="px-3 py-8 text-center text-[12.5px] text-faint">
                Requests show up here in real time once a tool sends traffic.
              </p>
            ) : (
              <ul>
                {requests.data!.slice(0, 5).map((r) => (
                  <li
                    key={r.id}
                    className="grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-4 rounded-lg px-3 py-2 text-[12.5px] hover:bg-surface-2/50"
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      <span className="w-[88px] shrink-0 truncate text-muted">{clientLabel(r.client)}</span>
                      <span className="truncate font-mono text-[12px] text-faint">{r.requested_model}</span>
                      <ArrowRight className="size-3 shrink-0 text-faint" aria-label="served by" />
                      <span className="truncate font-mono text-[12px] text-fg">
                        {r.provider}/{r.model}
                      </span>
                    </div>
                    <StatusCode code={r.status} />
                    <span className="w-[64px] text-right text-faint tabular">{fmtRelative(r.ts_ms)}</span>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </Card>
      </div>
    </>
  );
}

function LegendDot({ color, label }: { color: string; label: string }) {
  return (
    <span className="flex items-center gap-1.5">
      <span className="size-1.5 rounded-full" style={{ background: color, boxShadow: `0 0 0 3px color-mix(in oklab, ${color} 18%, transparent)` }} />
      {label}
    </span>
  );
}

function HealthSummary({ accounts }: { accounts: string[] }) {
  if (!accounts.length) return null;
  const ok = accounts.filter((s) => s === "ok").length;
  const cd = accounts.filter((s) => s === "cooldown").length;
  const off = accounts.length - ok - cd;
  return (
    <div className="mt-auto flex items-center gap-4 border-t border-line px-5 py-2.5 text-[12px] text-faint">
      <span className="flex items-center gap-1.5">
        <StatusDot state="ok" /> {ok} healthy
      </span>
      <span className="flex items-center gap-1.5">
        <StatusDot state="cooldown" /> {cd} cooling down
      </span>
      <span className="flex items-center gap-1.5">
        <StatusDot state="disabled" /> {off} off
      </span>
    </div>
  );
}

function Legend({ color, label, value }: { color: string; label: string; value: string }) {
  return (
    <span className="flex items-center gap-2">
      <span className="h-2 w-2 rounded-[3px]" style={{ background: color }} />
      {label}
      <span className="font-medium text-fg tabular">{value}</span>
    </span>
  );
}

function ActiveProfile() {
  const profiles = useProfiles();
  const doc = profiles.data;
  const p = doc?.profiles.find((x) => x.id === doc.default_profile);
  return (
    <Card>
      <CardHeader
        title="Active profile"
        actions={
          <Button size="sm" variant="ghost" onClick={() => navigate("profiles")}>
            Edit <ArrowRight />
          </Button>
        }
      />
      <div className="px-5 pt-3 pb-4">
        {profiles.isLoading ? (
          <Skeleton className="h-28" />
        ) : !p ? (
          <p className="text-[12.5px] text-faint">No default profile configured.</p>
        ) : (
          <>
            <p className="font-mono text-[13px] text-fg">hub/{p.id}</p>
            <p className="mt-0.5 text-[12px] text-faint">{p.description}</p>
            <ol className="mt-3 space-y-0">
              {p.tiers.map((t, i) => (
                <li key={i} className="relative flex gap-3 pb-3 last:pb-0">
                  {i < p.tiers.length - 1 && (
                    <span className="absolute top-5 bottom-0 left-[9px] w-px bg-line" aria-hidden />
                  )}
                  <span className="z-10 grid size-[19px] shrink-0 place-items-center rounded-full border border-line-strong bg-surface text-[10px] font-semibold text-muted">
                    {i + 1}
                  </span>
                  <div className="min-w-0">
                    <p className="text-[12.5px] font-medium text-fg">
                      {t.name}
                      {t.daily_budget_usd != null && (
                        <span className="ml-2 font-normal text-faint">≤ {fmtUsd(t.daily_budget_usd)}/day</span>
                      )}
                    </p>
                    <p className="truncate font-mono text-[11.5px] text-faint">{t.targets.join(" → ")}</p>
                  </div>
                </li>
              ))}
            </ol>
          </>
        )}
      </div>
    </Card>
  );
}

function Onboarding({
  hasAccounts,
  hasClient,
  hasRequest,
}: {
  hasAccounts: boolean;
  hasClient: boolean;
  hasRequest: boolean;
}) {
  const steps = [
    {
      done: hasAccounts,
      icon: KeyRound,
      title: "Add a provider key",
      body: "Paste an Anthropic, OpenAI, Gemini or OpenRouter key — or point at local Ollama.",
      cta: "Add key",
      run: () => {
        navigate("providers");
        dispatchAction({ type: "add-key" });
      },
    },
    {
      done: hasClient,
      icon: Cable,
      title: "Connect a tool",
      body: "One click for Claude Code, Codex or OpenCode. Copy-paste setup for Cline.",
      cta: "Connect",
      run: () => navigate("connect"),
    },
    {
      done: hasRequest,
      icon: Send,
      title: "Send a request",
      body: "Ask your tool anything. It appears in Live with the route it took and what it saved.",
      cta: "Open Live",
      run: () => navigate("live"),
    },
  ];
  const doneCount = steps.filter((s) => s.done).length;
  const next = steps.findIndex((s) => !s.done);
  return (
    <Card className="mb-3 overflow-hidden bg-[radial-gradient(80%_140%_at_0%_0%,var(--c-accent-soft),transparent_60%)]">
      <div className="flex items-center justify-between px-5 pt-4">
        <div>
          <h2 className="text-[15px] font-semibold">Connect your first tool</h2>
          <p className="mt-0.5 text-[12.5px] text-muted">Three steps, about two minutes. Your keys stay on this machine.</p>
        </div>
        <span className="text-[12px] text-faint tabular">
          {doneCount}/3 done
        </span>
      </div>
      <ol className="grid grid-cols-1 gap-3 p-5 md:grid-cols-3">
        {steps.map((s, i) => {
          const Icon = s.icon;
          const isNext = i === next;
          return (
            <li
              key={s.title}
              className={cn(
                "flex flex-col rounded-xl border bg-surface/80 p-4",
                isNext ? "border-accent/50 shadow-[0_0_0_3px_var(--c-accent-soft)]" : "border-line",
              )}
            >
              <div className="flex items-center gap-2.5">
                <span
                  className={cn(
                    "grid size-7 place-items-center rounded-lg [&_svg]:size-3.5",
                    s.done ? "bg-good/15 text-good" : isNext ? "bg-accent text-accent-fg" : "bg-surface-2 text-faint",
                  )}
                >
                  {s.done ? <Check /> : <Icon />}
                </span>
                <span className="text-[11.5px] font-medium text-faint">Step {i + 1}</span>
              </div>
              <p className={cn("mt-3 text-[13.5px] font-medium", s.done ? "text-muted line-through decoration-faint" : "text-fg")}>
                {s.title}
              </p>
              <p className="mt-1 flex-1 text-[12.5px] text-faint">{s.body}</p>
              {!s.done && (
                <Button
                  size="sm"
                  variant={isNext ? "primary" : "outline"}
                  className="mt-4 self-start"
                  onClick={s.run}
                >
                  {s.cta} <ArrowRight />
                </Button>
              )}
            </li>
          );
        })}
      </ol>
    </Card>
  );
}
