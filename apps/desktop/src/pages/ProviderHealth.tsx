import type { ReactNode } from "react";
import { Activity, Gauge, ShieldCheck, Server } from "lucide-react";
import { useNow, useProviders, useStats } from "@/lib/queries";
import { fmtCompact, fmtMs, fmtUsd } from "@/lib/format";
import type { AccountView } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Card, EmptyState, ErrorState, PageHeader, Skeleton } from "@/components/ui/primitives";
import { HealthPill, ProviderAvatar, TierBadge } from "@/components/common";
import { QuotaBadge } from "@/components/quota/QuotaBar";
import { ViewOnlyBadge } from "@/components/Sidebar";

/**
 * Read-only provider health for viewers (`/view/api/providers`): accounts,
 * their state and today's traffic. No keys, base URLs or error text.
 */
export function ProviderHealthPage() {
  const providers = useProviders();
  const today = useStats("today");
  const list = (providers.data ?? []).filter((p) => p.accounts.length > 0);
  const anyCooling = list.some((p) => p.accounts.some((a) => a.health.state === "cooldown"));
  const now = useNow(anyCooling ? 1000 : 30_000);
  const elapsed = Math.max(0, now - providers.dataUpdatedAt);
  const all = list.flatMap((p) => p.accounts);
  const healthy = all.filter((a) => a.health.state === "ok").length;
  const cooling = all.filter((a) => a.health.state === "cooldown").length;

  return (
    <>
      <PageHeader
        title="Provider health"
        description="Which upstream accounts are serving traffic right now."
        actions={<ViewOnlyBadge className="hidden md:inline-flex" />}
      />

      <div className="mb-3 grid grid-cols-1 gap-3 min-[420px]:grid-cols-3">
        <Summary icon={<ShieldCheck />} label="Healthy" value={`${healthy}/${all.length || 0}`} tone="good" />
        <Summary icon={<Gauge />} label="Cooling down" value={String(cooling)} tone={cooling ? "warn" : undefined} />
        <Summary icon={<Activity />} label="Requests today" value={fmtCompact(today.data?.stats.requests ?? 0)} />
      </div>

      {providers.isLoading ? (
        <div className="space-y-3">
          {[0, 1, 2].map((i) => (
            <Skeleton key={i} className="h-32 rounded-xl" />
          ))}
        </div>
      ) : providers.isError ? (
        <ErrorState error={providers.error} onRetry={() => providers.refetch()} />
      ) : list.length === 0 ? (
        <Card>
          <EmptyState icon={<Server />} title="No providers yet" description="Accounts appear here once the hub's owner adds a key." />
        </Card>
      ) : (
        <div className="grid grid-cols-1 gap-3 lg:grid-cols-2">
          {list.map((p) => {
            const stat = today.data?.stats.by_provider.find((b) => b.provider === p.id);
            return (
              <Card key={p.id} className="overflow-hidden">
                <div className="flex items-center gap-3 px-4 pt-4 pb-3">
                  <ProviderAvatar id={p.id} name={p.name} />
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-[13.5px] font-medium text-fg">{p.name}</p>
                    <p className="text-[12px] text-faint tabular">
                      {stat
                        ? `${fmtCompact(stat.requests)} req today · ${stat.errors} err · ${fmtUsd(stat.cost_usd)}`
                        : "No traffic today"}
                    </p>
                  </div>
                  <TierBadge tier={p.tier} />
                </div>
                <ul className="border-t border-line">
                  {p.accounts.map((a) => (
                    <AccountRow key={a.id} a={a} remainingMs={Math.max(0, a.health.cooldown_ms - elapsed)} />
                  ))}
                </ul>
              </Card>
            );
          })}
        </div>
      )}
    </>
  );
}

function AccountRow({ a, remainingMs }: { a: AccountView; remainingMs: number }) {
  const h = a.health;
  const total = h.successes + h.failures;
  return (
    <li className="flex items-center gap-3 border-b border-line/70 px-4 py-2.5 text-[12.5px] last:border-0">
      <span className="min-w-0 flex-1 truncate text-fg">{a.label}</span>
      <QuotaBadge health={h} className="hidden sm:inline-flex" />
      <span className="hidden text-faint tabular sm:inline" title="Latency (moving average)">
        {h.latency_ms_ewma != null ? fmtMs(h.latency_ms_ewma) : "–"}
      </span>
      <span className={cn("w-[64px] text-right text-faint tabular", total > 0 && h.successes / total < 0.95 && "text-warn")} title="Success rate since start">
        {total ? `${Math.round((h.successes / total) * 100)}% ok` : "idle"}
      </span>
      <span className="w-[156px] text-right">
        <HealthPill health={h} remainingMs={remainingMs} />
      </span>
    </li>
  );
}

function Summary({ icon, label, value, tone }: { icon: ReactNode; label: string; value: string; tone?: "good" | "warn" }) {
  return (
    <Card className="flex items-center gap-3 px-4 py-3">
      <span
        className={cn(
          "grid size-8 place-items-center rounded-lg bg-surface-2 text-muted [&_svg]:size-4",
          tone === "good" && "bg-good/12 text-good",
          tone === "warn" && "bg-warn/12 text-warn",
        )}
      >
        {icon}
      </span>
      <div>
        <p className="text-[11.5px] text-faint">{label}</p>
        <p className="text-[17px] font-semibold text-fg tabular">{value}</p>
      </div>
    </Card>
  );
}
