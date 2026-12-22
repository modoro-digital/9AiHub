import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ArrowUpRight, CircleCheck, FlaskConical, Gift, Plus, Search, SearchX, Server, ShieldCheck, Terminal, X } from "lucide-react";
import { onAction, takePending } from "@/lib/actions";
import { useNow, useProviders } from "@/lib/queries";
import type { CustomWire, ProviderView } from "@/lib/types";
import { CLI_ICONS } from "@/lib/providerIcons";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, EmptyState, ErrorState, Kbd, PageHeader, Skeleton } from "@/components/ui/primitives";
import { ProviderCard, AddTile } from "@/components/providers/ProviderCard";
import { ProviderDrawer } from "@/components/providers/ProviderDrawer";
import { AddCompatibleDialog } from "@/components/providers/AddCompatibleDialog";
import { AddKeyDialog } from "@/components/providers/AddKeyDialog";
import { cardStatus, matches, TIER_LABEL } from "@/components/providers/status";
import { FreeProfileCallout, FreeTierCard, freeModels, hasFreeTier, sortFree } from "@/components/providers/FreeTier";
import { TestRunnerProvider, useTestRunner, type SectionRun } from "@/components/providers/testRunner";

const TIER_GROUPS = ["paid", "cheap", "free", "local", "subscription"] as const;
const DOCS_CLI_BRIDGE = "https://github.com/modoro-digital/9AiHub#subscriptions--terms-of-service";

const GRID = "grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4";

export function ProvidersPage() {
  const providers = useProviders();
  const runner = useTestRunner();
  const fetchedAt = providers.dataUpdatedAt;
  const list = useMemo(() => providers.data ?? [], [providers.data]);
  const anyCooling = list.some((p) => p.accounts.some((a) => a.health.state === "cooldown"));
  const now = useNow(anyCooling ? 1000 : 30_000);

  const [query, setQuery] = useState("");
  // `#/providers?filter=free` opens the free-tier view (used by docs links).
  const [filter, setFilter] = useState<"all" | "free">(() =>
    new URLSearchParams(window.location.hash.split("?")[1] ?? "").get("filter") === "free" ? "free" : "all",
  );
  const searchRef = useRef<HTMLInputElement>(null);
  const [drawer, setDrawer] = useState<{ id: string; add: boolean } | null>(null);
  const [addKey, setAddKey] = useState<{ open: boolean; provider: string | null }>({ open: false, provider: null });
  const [compat, setCompat] = useState<{ open: boolean; wire: CustomWire }>({ open: false, wire: "openai-chat" });

  useEffect(() => {
    const p = takePending("add-key");
    if (p?.type === "add-key") setAddKey({ open: true, provider: p.provider ?? null });
    return onAction((a) => {
      if (a.type === "add-key") setAddKey({ open: true, provider: a.provider ?? null });
      if (a.type === "focus-search") searchRef.current?.focus();
    });
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (e.key === "/" && !e.metaKey && !e.ctrlKey && !(t && /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))) {
        e.preventDefault();
        searchRef.current?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const visible = list.filter((p) => matches(p, query) && (filter === "all" || hasFreeTier(p)));
  const freeCount = list.filter(hasFreeTier).length;
  const freeList = sortFree(visible.filter(hasFreeTier));
  const freeUsable = list.filter((p) => freeModels(p).length > 0).length;
  const custom = visible.filter((p) => p.custom);
  const yours = visible.filter((p) => !p.custom && p.accounts.length > 0);
  const catalog = visible.filter((p) => !p.custom && p.accounts.length === 0);
  const byTier = TIER_GROUPS.map((t) => [t, catalog.filter((p) => p.tier === t)] as const).filter(([, ps]) => ps.length);
  const otherTier = catalog.filter((p) => !(TIER_GROUPS as readonly string[]).includes(p.tier));

  // Header summary.
  const summary = useMemo(() => {
    let ok = 0;
    let cooling = 0;
    let errors = 0;
    for (const p of list) {
      const s = cardStatus(p, now, fetchedAt, runner.tests);
      if (s.kind === "ok") ok++;
      else if (s.kind === "cooldown") cooling++;
      else if (s.kind === "error") errors++;
    }
    return { ok, cooling, errors, total: list.length };
  }, [list, now, fetchedAt, runner.tests]);

  const drawerProvider = drawer ? (list.find((p) => p.id === drawer.id) ?? null) : null;
  const open = (p: ProviderView) => setDrawer({ id: p.id, add: p.accounts.length === 0 });
  const card = (p: ProviderView) => (
    <ProviderCard key={p.id} provider={p} now={now} fetchedAt={fetchedAt} tests={runner.tests} onOpen={() => open(p)} />
  );
  const testIds = (ps: ProviderView[]) => ps.flatMap((p) => p.accounts.filter((a) => a.enabled).map((a) => a.id));
  const searching = query.trim().length > 0;

  return (
    <TestRunnerProvider value={runner}>
      <PageHeader
        title="Providers"
        description={
          providers.data ? (
            <span className="flex flex-wrap items-center gap-x-3 gap-y-1">
              <span>
                <span className="font-medium text-fg tabular">{summary.ok}</span> connected
              </span>
              {summary.cooling > 0 && (
                <span className="flex items-center gap-1.5 text-warn">
                  <span className="size-1.5 rounded-full bg-warn" /> {summary.cooling} cooling down
                </span>
              )}
              {summary.errors > 0 && (
                <span className="flex items-center gap-1.5 text-bad">
                  <span className="size-1.5 rounded-full bg-bad" /> {summary.errors} need attention
                </span>
              )}
              <span className="text-faint">{summary.total} providers available · keys stay in your OS keychain</span>
            </span>
          ) : (
            "API keys live in your OS keychain. Accounts rotate automatically and cool down on rate limits."
          )
        }
        actions={
          <>
            <div role="tablist" aria-label="Filter providers" className="flex h-8.5 items-center rounded-lg border border-line bg-surface p-0.5">
              {(
                [
                  ["all", "All", list.length],
                  ["free", "Free tier", freeCount],
                ] as const
              ).map(([key, label, n]) => (
                <button
                  key={key}
                  type="button"
                  role="tab"
                  aria-selected={filter === key}
                  onClick={() => setFilter(key)}
                  className={cn(
                    "flex h-full items-center gap-1.5 rounded-md px-2.5 text-[12.5px] transition-colors",
                    filter === key ? "bg-surface-2 font-medium text-fg shadow-sm ring-1 ring-line" : "text-muted hover:text-fg",
                  )}
                >
                  {key === "free" && <Gift className="size-3.5 text-good" aria-hidden />}
                  {label}
                  <span className="text-[11px] text-faint tabular">{n}</span>
                </button>
              ))}
            </div>
            <div className="relative">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" aria-hidden />
              <input
                ref={searchRef}
                type="search"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => e.key === "Escape" && setQuery("")}
                placeholder="Search providers or models"
                aria-label="Search providers or models"
                className="h-8.5 w-64 rounded-lg border border-line bg-surface pr-8 pl-8 text-[13px] text-fg outline-none placeholder:text-faint focus:border-accent focus:ring-3 focus:ring-accent/20 [&::-webkit-search-cancel-button]:hidden"
              />
              {query ? (
                <button
                  type="button"
                  aria-label="Clear search"
                  onClick={() => setQuery("")}
                  className="absolute top-1/2 right-2 grid size-5 -translate-y-1/2 place-items-center rounded text-faint hover:text-fg"
                >
                  <X className="size-3.5" />
                </button>
              ) : (
                <Kbd className="absolute top-1/2 right-2 -translate-y-1/2">/</Kbd>
              )}
            </div>
            <Button variant="primary" onClick={() => setAddKey({ open: true, provider: null })}>
              <Plus /> Add key
            </Button>
          </>
        }
      />

      {providers.isLoading ? (
        <div className={GRID}>
          {Array.from({ length: 12 }, (_, i) => (
            <Skeleton key={i} className="h-[94px] rounded-xl" />
          ))}
        </div>
      ) : providers.isError ? (
        <ErrorState error={providers.error} onRetry={() => providers.refetch()} />
      ) : list.length === 0 ? (
        <Card>
          <EmptyState icon={<Server />} title="No providers in the registry" description="Provider definitions ship with 9AIHub; check your installation." />
        </Card>
      ) : (
        <div className="space-y-9">
          {(searching || filter === "free") && visible.length === 0 && (
            <Card>
              <EmptyState
                icon={<SearchX />}
                title={filter === "free" && !searching ? "No free tiers listed" : `Nothing matches “${query.trim()}”`}
                description="Try a provider name or a model id. You can also add any OpenAI- or Anthropic-compatible server as a custom endpoint."
                action={
                  <Button size="sm" variant="outline" onClick={() => { setQuery(""); setFilter("all"); }}>
                    Clear search
                  </Button>
                }
              />
            </Card>
          )}

          {filter === "free" && freeList.length > 0 && (
            <Section
              title="Free tiers"
              count={freeList.length}
              description="Official free tiers and trial credits. Keys are free to create; limits are set by each provider and change often."
            >
              <FreeProfileCallout usable={freeUsable} />
              <div className={GRID}>
                {freeList.map((p) => (
                  <FreeTierCard key={p.id} provider={p} onConnect={() => open(p)} />
                ))}
              </div>
            </Section>
          )}

          {filter === "all" && yours.length > 0 && (
            <Section
              title="Your providers"
              count={yours.length}
              description="Connected accounts, live health and the cheapest model each one offers."
              run={runner.runs.yours}
              onTestAll={() => void runner.runAll("yours", testIds(yours))}
              canTest={testIds(yours).length > 0}
            >
              <div className={GRID}>{yours.map(card)}</div>
            </Section>
          )}

          {filter === "all" && (byTier.length > 0 || otherTier.length > 0) && (
            <Section
              title={yours.length ? "API key providers" : "Pick a provider to get started"}
              count={catalog.length}
              description="Official APIs with your own key. Click a card to add a key and see its models and prices."
            >
              <div className="space-y-5">
                {byTier.map(([tier, ps]) => (
                  <TierGroup key={tier} label={TIER_LABEL[tier] ?? tier} count={ps.length} hint={TIER_HINT[tier]}>
                    <div className={GRID}>{ps.map(card)}</div>
                  </TierGroup>
                ))}
                {otherTier.length > 0 && (
                  <TierGroup label="Other" count={otherTier.length}>
                    <div className={GRID}>{otherTier.map(card)}</div>
                  </TierGroup>
                )}
              </div>
            </Section>
          )}

          {filter === "all" && (!searching || custom.length > 0) && (
            <Section
              title="Custom endpoints"
              count={custom.length}
              description="Self-hosted or private servers that speak the OpenAI or Anthropic API."
              run={runner.runs.custom}
              onTestAll={custom.length ? () => void runner.runAll("custom", testIds(custom)) : undefined}
              canTest={testIds(custom).length > 0}
            >
              <div className={GRID}>
                {custom.map(card)}
                {!searching && (
                  <>
                    <AddTile
                      title="Add OpenAI-compatible"
                      subtitle="LM Studio, vLLM, LiteLLM, llama.cpp…"
                      icon={<Plus />}
                      onClick={() => setCompat({ open: true, wire: "openai-chat" })}
                    />
                    <AddTile
                      title="Add Anthropic-compatible"
                      subtitle="Gateways that expose /v1/messages"
                      icon={<Plus />}
                      onClick={() => setCompat({ open: true, wire: "anthropic-messages" })}
                    />
                  </>
                )}
              </div>
            </Section>
          )}

          {filter === "all" && !searching && (
            <Section title="Subscriptions" description="Use the plans you already pay for, the way their vendors allow.">
              <CliBridgeCard />
            </Section>
          )}
        </div>
      )}

      <ProviderDrawer
        provider={drawerProvider}
        open={!!drawer}
        onClose={() => setDrawer(null)}
        fetchedAt={fetchedAt}
        startAdding={drawer?.add ?? false}
      />
      <AddKeyDialog
        open={addKey.open}
        onClose={() => setAddKey((s) => ({ ...s, open: false }))}
        providers={list}
        initialProvider={addKey.provider}
      />
      <AddCompatibleDialog
        open={compat.open}
        initialWire={compat.wire}
        existing={list}
        onClose={() => setCompat((s) => ({ ...s, open: false }))}
        onCreated={(id) => setDrawer({ id, add: false })}
      />
    </TestRunnerProvider>
  );
}

const TIER_HINT: Record<string, string> = {
  paid: "Frontier labs, pay per token",
  cheap: "Open-weight models and fast inference clouds",
  free: "Free or trial APIs",
  local: "Runs on your machine, no key",
  subscription: "",
};

function Section({
  title,
  count,
  description,
  actions,
  run,
  onTestAll,
  canTest,
  children,
}: {
  title: string;
  count?: number;
  description?: string;
  actions?: ReactNode;
  run?: SectionRun;
  onTestAll?: () => void;
  canTest?: boolean;
  children: ReactNode;
}) {
  const pct = run ? Math.round((run.done / Math.max(1, run.total)) * 100) : 0;
  return (
    <section aria-label={title}>
      <div className="mb-3 flex flex-wrap items-end justify-between gap-x-4 gap-y-2">
        <div className="min-w-0">
          <h2 className="flex items-center gap-2 text-[14px] font-semibold tracking-[-0.005em] text-fg">
            {title}
            {count !== undefined && (
              <span className="rounded-md bg-surface-2 px-1.5 py-px text-[11px] font-medium text-faint tabular ring-1 ring-line ring-inset">
                {count}
              </span>
            )}
          </h2>
          {description && <p className="mt-0.5 text-[12.5px] text-faint">{description}</p>}
        </div>
        <div className="flex items-center gap-2">
          {run && !run.running && (
            <span className="flex items-center gap-1.5 text-[12px] tabular" role="status">
              {run.failed === 0 ? (
                <span className="flex items-center gap-1 text-good">
                  <CircleCheck className="size-3.5" /> All {run.ok} passed
                </span>
              ) : (
                <>
                  <span className="text-good">{run.ok} passed</span>
                  <span className="text-faint">·</span>
                  <span className="text-bad">{run.failed} failed</span>
                </>
              )}
            </span>
          )}
          {actions}
          {onTestAll && (
            <Button size="sm" variant="outline" onClick={onTestAll} disabled={!canTest || run?.running} className="min-w-[96px]">
              {run?.running ? (
                <span className="tabular">
                  Testing {run.done}/{run.total}
                </span>
              ) : (
                <>
                  <FlaskConical /> Test all
                </>
              )}
            </Button>
          )}
        </div>
      </div>
      {run?.running && (
        <div className="mb-3 h-0.5 overflow-hidden rounded-full bg-surface-2" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100} aria-label={`Testing ${title}`}>
          <div className="h-full rounded-full bg-accent transition-[width] duration-300" style={{ width: `${Math.max(4, pct)}%` }} />
        </div>
      )}
      {children}
    </section>
  );
}

function TierGroup({ label, count, hint, children }: { label: string; count: number; hint?: string; children: ReactNode }) {
  return (
    <div>
      <div className="mb-2 flex items-center gap-2">
        <span className="text-[11px] font-semibold tracking-[0.06em] text-muted uppercase">{label}</span>
        <span className="text-[11px] text-faint tabular">{count}</span>
        {hint && <span className="text-[11.5px] text-faint">· {hint}</span>}
        <span className="h-px flex-1 bg-line" aria-hidden />
      </div>
      {children}
    </div>
  );
}

function CliBridgeCard() {
  const logos: [string, string][] = [
    [CLI_ICONS.claudeCode, "Claude Code"],
    [CLI_ICONS.codex, "Codex"],
    [CLI_ICONS.geminiCli, "Gemini CLI"],
  ];
  return (
    <div className="relative overflow-hidden rounded-xl border border-line bg-surface">
      <div
        className="pointer-events-none absolute inset-0 opacity-70"
        style={{ background: "radial-gradient(600px 160px at 0% 0%, var(--c-accent-soft), transparent 70%)" }}
        aria-hidden
      />
      <div className="relative flex flex-wrap items-center gap-x-6 gap-y-4 px-5 py-4">
        <div className="flex shrink-0 -space-x-2">
          {logos.map(([svg, name]) => (
            <span
              key={name}
              title={name}
              className="grid size-10 place-items-center rounded-[11px] border border-line bg-elevated shadow-sm ring-2 ring-surface [&>svg]:size-5"
              dangerouslySetInnerHTML={{ __html: svg }}
            />
          ))}
        </div>
        <div className="min-w-[280px] flex-1">
          <div className="flex items-center gap-2">
            <Terminal className="size-3.5 text-accent" aria-hidden />
            <h3 className="text-[13.5px] font-semibold">CLI Bridge</h3>
            <Badge tone="accent">Coming in v0.2</Badge>
          </div>
          <p className="mt-1 max-w-[640px] text-[12.5px] leading-relaxed text-muted">
            Route requests through the official CLIs you’re already signed in to: Claude Code, Codex and Gemini CLI. 9AIHub runs
            your installed tool as-is and never reads, copies or proxies its subscription tokens.
          </p>
          <ul className="mt-2.5 flex flex-wrap gap-x-4 gap-y-1 text-[11.5px] text-faint">
            {["Official, unmodified CLIs", "Tokens never leave the CLI", "Opt-in per tool"].map((t) => (
              <li key={t} className="flex items-center gap-1.5">
                <ShieldCheck className="size-3.5 text-good" aria-hidden /> {t}
              </li>
            ))}
          </ul>
        </div>
        <a
          href={DOCS_CLI_BRIDGE}
          target="_blank"
          rel="noreferrer"
          className={cn(
            "inline-flex h-7 shrink-0 items-center gap-1.5 rounded-md border border-line px-2.5 text-[12.5px] text-fg",
            "hover:border-line-strong hover:bg-surface-2",
          )}
        >
          Why not OAuth tokens? <ArrowUpRight className="size-3.5" />
        </a>
      </div>
    </div>
  );
}
