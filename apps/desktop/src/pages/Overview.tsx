import { useState, type ReactNode } from "react";
import type { UseQueryResult } from "@tanstack/react-query";
import {
  Activity,
  ArrowRight,
  ArrowUpRight,
  Cable,
  Check,
  CircleDollarSign,
  KeyRound,
  Send,
  Sparkles,
  Wallet,
} from "lucide-react";
import { navigate } from "@/lib/router";
import { dispatchAction } from "@/lib/actions";
import { useClients, useProfiles, useProviders, useStats, useStatus } from "@/lib/queries";
import type { RequestLog } from "@/lib/types";
import { clientLabel, fmtCompact, fmtInt, fmtMs, fmtRelative, fmtUsd } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, CardHeader, ErrorState, PageHeader, Segmented, Skeleton, StatusDot } from "@/components/ui/primitives";
import { SavingsChart, Sparkline } from "@/components/SavingsChart";
import { ProviderAvatar, StatusCode } from "@/components/common";

export function OverviewPage({ requests }: { requests: UseQueryResult<RequestLog[]> }) {
  const [range, setRange] = useState<"7d" | "30d">("7d");
  const today = useStats("today");
  const series = useStats(range);
  const week = useStats("7d");
  const providers = useProviders();
  const clients = useClients();
  const status = useStatus();

  const hasAccounts = (providers.data ?? []).some((p) => p.accounts.length > 0);
  const hasClient = (clients.data ?? []).some((c) => c.connected);
  const hasRequest = (requests.data?.length ?? 0) > 0 || (today.data?.stats.requests ?? 0) > 0;
  const onboardingReady = providers.isSuccess && clients.isSuccess && requests.isSuccess;
  const showOnboarding = onboardingReady && !(hasAccounts && hasClient && hasRequest);

  const s = today.data?.stats;
  const spark = week.data?.series ?? [];
  const prev = spark.length >= 2 ? spark[spark.length - 2] : undefined;

  return (
    <>
      <PageHeader
        title="Overview"
        description="Everything flowing through your local router, at a glance."
        actions={
          status.data && (
            <Badge tone="outline" className="h-7 gap-1.5 rounded-lg px-2.5 text-[12px]">
              <span className="text-faint">Profile</span>
              <span className="font-mono text-fg">hub/{status.data.default_profile}</span>
            </Badge>
          )
        }
      />

      {showOnboarding && (
        <Onboarding hasAccounts={hasAccounts} hasClient={hasClient} hasRequest={hasRequest} />
      )}

      {today.isError ? (
        <ErrorState error={today.error} onRetry={() => today.refetch()} className="mb-5" />
      ) : (
        <div className="grid grid-cols-2 gap-3 xl:grid-cols-4">
          <Kpi
            label="Requests today"
            icon={<Activity />}
            loading={today.isLoading}
            value={s ? fmtInt(s.requests) : ""}
            sub={s && s.requests ? `${fmtMs(s.avg_latency_ms)} avg · ${s.errors} errors` : "No traffic yet"}
            delta={prev && s ? pct(s.requests, prev.requests) : undefined}
            spark={spark.map((p) => p.requests)}
          />
          <Kpi
            label="Tokens saved by Squeeze"
            icon={<Sparkles />}
            loading={today.isLoading}
            value={s ? fmtCompact(s.saved_tokens) : ""}
            sub={s && s.input_tokens ? `${((s.saved_tokens / (s.input_tokens + s.saved_tokens)) * 100).toFixed(1)}% of input` : "Compresses tool output"}
            spark={spark.map((p) => p.saved_tokens)}
            sparkColor="var(--c-series-2)"
            accent
          />
          <Kpi
            label="Saved today"
            icon={<CircleDollarSign />}
            loading={today.isLoading}
            value={s ? fmtUsd(s.saved_usd) : ""}
            sub={series.data ? `${fmtUsd(series.data.stats.saved_usd)} last ${range === "7d" ? "7" : "30"} days` : "vs. direct baseline"}
            spark={spark.map((p) => p.saved_usd)}
            sparkColor="var(--c-series-2)"
            valueClass={s && s.saved_usd > 0 ? "text-good" : undefined}
          />
          <Kpi
            label="Spent today"
            icon={<Wallet />}
            loading={today.isLoading}
            value={s ? fmtUsd(s.cost_usd) : ""}
            sub={s ? `${fmtCompact(s.input_tokens)} in · ${fmtCompact(s.output_tokens)} out` : ""}
            spark={spark.map((p) => p.cost_usd)}
            sparkColor="var(--c-series-1)"
          />
        </div>
      )}

      <div className="mt-3 grid grid-cols-1 gap-3 lg:grid-cols-3">
        <Card className="lg:col-span-2">
          <CardHeader
            title="Savings vs. spend"
            description="USD per day. Savings = Squeeze + cheaper fallbacks vs. a direct baseline."
            actions={
              <Segmented
                label="Chart range"
                value={range}
                onChange={setRange}
                options={[
                  { value: "7d", label: "7D" },
                  { value: "30d", label: "30D" },
                ]}
              />
            }
          />
          <div className="flex items-center gap-4 px-5 pt-3 text-[12px] text-muted">
            <Legend color="var(--c-series-2)" label="Saved" value={series.data ? fmtUsd(series.data.stats.saved_usd) : "–"} />
            <Legend color="var(--c-series-1)" label="Spent" value={series.data ? fmtUsd(series.data.stats.cost_usd) : "–"} />
          </div>
          <div className="px-3 pt-2 pb-3">
            {series.isLoading ? (
              <Skeleton className="m-2 h-[230px]" />
            ) : series.isError ? (
              <ErrorState error={series.error} onRetry={() => series.refetch()} className="m-2" />
            ) : (
              <SavingsChart data={series.data?.series ?? []} />
            )}
          </div>
        </Card>

        <Card className="flex flex-col">
          <CardHeader
            title="Provider health"
            actions={
              <Button size="sm" variant="ghost" onClick={() => navigate("providers")}>
                Manage <ArrowRight />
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
                {providers.data!.map((p) => {
                  const total = p.accounts.length;
                  const ok = p.accounts.filter((a) => a.health.state === "ok").length;
                  const cd = p.accounts.filter((a) => a.health.state === "cooldown").length;
                  const stat = today.data?.stats.by_provider.find((b) => b.provider === p.id);
                  return (
                    <li key={p.id} className="flex items-center gap-3 rounded-lg px-3 py-2 hover:bg-surface-2/50">
                      <ProviderAvatar id={p.id} name={p.name} size="sm" />
                      <div className="min-w-0 flex-1">
                        <p className="truncate text-[13px] text-fg">{p.name}</p>
                      </div>
                      <span className="text-[11.5px] text-faint tabular">
                        {stat ? `${fmtCompact(stat.requests)} req` : ""}
                      </span>
                      <span className="flex w-[64px] items-center justify-end gap-1" aria-label={`${ok} of ${total} accounts healthy`}>
                        {total === 0 ? (
                          <span className="text-[11.5px] text-faint">No key</span>
                        ) : (
                          p.accounts.map((a) => (
                            <span key={a.id} title={`${a.label}: ${a.health.state}`}>
                              <StatusDot
                                state={a.health.state === "ok" ? "ok" : a.health.state === "cooldown" ? "cooldown" : "disabled"}
                              />
                            </span>
                          ))
                        )}
                      </span>
                      {cd > 0 && <span className="sr-only">{cd} cooling down</span>}
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
          {providers.data && <HealthSummary accounts={providers.data.flatMap((p) => p.accounts.map((a) => a.health.state))} />}
        </Card>
      </div>

      <div className="mt-3 grid grid-cols-1 gap-3 lg:grid-cols-3">
        <ActiveProfile />
        <Card className="lg:col-span-2">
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

function pct(a: number, b: number): number | undefined {
  if (!b) return undefined;
  return ((a - b) / b) * 100;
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

function Kpi({
  label,
  icon,
  value,
  sub,
  delta,
  spark,
  sparkColor,
  loading,
  accent,
  valueClass,
}: {
  label: string;
  icon: ReactNode;
  value: string;
  sub?: string;
  delta?: number;
  spark?: number[];
  sparkColor?: string;
  loading?: boolean;
  accent?: boolean;
  valueClass?: string;
}) {
  return (
    <Card
      className={cn(
        "relative overflow-hidden px-4 pt-3.5 pb-4",
        accent && "bg-[radial-gradient(120%_120%_at_100%_0%,var(--c-accent-soft),transparent_55%)]",
      )}
    >
      <div className="flex items-center gap-2 text-[12.5px] text-muted [&_svg]:size-3.5 [&_svg]:text-faint">
        {icon}
        <span className="truncate">{label}</span>
      </div>
      {loading ? (
        <>
          <Skeleton className="mt-3 h-7 w-24" />
          <Skeleton className="mt-2 h-3.5 w-32" />
        </>
      ) : (
        <>
          <div className="mt-2 flex items-end justify-between gap-2">
            <div className="flex items-baseline gap-2">
              <span className={cn("text-[26px] leading-none font-semibold tracking-[-0.02em] text-fg tabular", valueClass)}>
                {value}
              </span>
              {delta !== undefined && Number.isFinite(delta) && (
                <span
                  className={cn(
                    "inline-flex items-center text-[11.5px] font-medium tabular",
                    delta >= 0 ? "text-good" : "text-faint",
                  )}
                >
                  <ArrowUpRight className={cn("size-3", delta < 0 && "rotate-90")} aria-hidden />
                  {Math.abs(delta).toFixed(0)}%
                </span>
              )}
            </div>
            {spark && spark.some((v) => v > 0) && <Sparkline values={spark} color={sparkColor} />}
          </div>
          {sub && <p className="mt-2 truncate text-[12px] text-faint">{sub}</p>}
        </>
      )}
    </Card>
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
      body: "One click for Claude Code, Codex or OpenCode. Copy-paste setup for Cursor and Cline.",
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
