import { ArrowUpRight, Gift, Plus } from "lucide-react";
import type { ProviderView } from "@/lib/types";
import { cn } from "@/lib/utils";
import { ProviderLogo } from "@/components/common";
import { Badge, Button, CopyButton } from "@/components/ui/primitives";

/** Does the provider offer an official free tier? */
export function hasFreeTier(p: ProviderView): boolean {
  return !!p.free_tier?.available;
}

/** Free-tier model ids (they feed `hub/free`); empty for trial-credit-only tiers. */
export function freeModels(p: ProviderView): string[] {
  return p.free_tier?.available ? (p.free_tier.models ?? []) : [];
}

/** Free-tier models that `hub/free` actually uses here (none when the server excludes the provider). */
export function usableFreeModels(p: ProviderView): string[] {
  return p.free_profile_excluded ? [] : freeModels(p);
}

/** Free tiers with models first (usable by hub/free), then trial credits; connected last. */
export function sortFree(ps: ProviderView[]): ProviderView[] {
  const rank = (p: ProviderView) => (freeModels(p).length > 0 ? 0 : 1) + (p.accounts.length > 0 ? 2 : 0);
  return [...ps].sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name));
}

/** Small "Free tier" badge shown on provider cards and in the drawer header. */
export function FreeTierBadge({ className }: { className?: string }) {
  return (
    <Badge tone="good" className={cn("h-[18px] px-1 text-[10.5px]", className)} title="Official free tier">
      <Gift className="size-3" aria-hidden /> Free tier
    </Badge>
  );
}

/** Card in the "Free tiers" section: limits, free models, sign-up and docs links. */
export function FreeTierCard({ provider: p, onConnect }: { provider: ProviderView; onConnect: () => void }) {
  const ft = p.free_tier;
  const models = freeModels(p);
  const connected = p.accounts.length > 0;
  const link = (href: string, label: string) => (
    <a
      href={href}
      target="_blank"
      rel="noreferrer"
      className="inline-flex items-center gap-1 text-[12px] text-accent hover:underline"
    >
      {label} <ArrowUpRight className="size-3" aria-hidden />
    </a>
  );
  return (
    <div className="flex min-w-0 flex-col rounded-xl border border-line bg-surface">
      <div className="pb-3">
        <div className="flex items-start gap-3 px-3.5 pt-3.5">
          <ProviderLogo id={p.id} name={p.name} size={32} />
          <div className="min-w-0 flex-1">
            <div className="flex min-w-0 items-center gap-1.5">
              <p className="truncate text-[13.5px] leading-5 font-medium text-fg">{p.name}</p>
              {p.free_profile_excluded ? (
                <Badge tone="warn" className="h-[18px] px-1 text-[10.5px]" title={p.free_profile_excluded}>
                  Not in hub/free on a server
                </Badge>
              ) : models.length > 0 ? (
                <Badge tone="good" className="h-[18px] px-1 text-[10.5px]">
                  hub/free
                </Badge>
              ) : (
                <Badge tone="outline" className="h-[18px] px-1 text-[10.5px]">
                  Free credit
                </Badge>
              )}
            </div>
            <p className="mt-1 text-[12px] leading-snug text-muted">{ft?.notes ?? "Free tier available"}</p>
            {p.free_profile_excluded && (
              <p className="mt-1 text-[11.5px] leading-snug text-warn">{p.free_profile_excluded}</p>
            )}
          </div>
        </div>
        {models.length > 0 && (
          <ul className="mt-2.5 flex flex-wrap gap-1 px-3.5" aria-label={`${p.name} free models`}>
            {models.map((m) => (
              <li
                key={m}
                className="max-w-full truncate rounded-md bg-surface-2 px-1.5 py-0.5 font-mono text-[10.5px] text-muted ring-1 ring-line ring-inset"
                title={`${p.id}/${m}`}
              >
                {m}
              </li>
            ))}
          </ul>
        )}
      </div>
      <div className="mt-auto flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-line/70 px-3.5 py-2">
        {p.signup_url && link(p.signup_url, "Sign up")}
        {ft?.docs_url && link(ft.docs_url, "Limits")}
        <Button size="sm" variant={connected ? "outline" : "primary"} className="ml-auto h-6 px-2 text-[11.5px]" onClick={onConnect}>
          {connected ? (
            "Manage"
          ) : (
            <>
              <Plus className="size-3" /> Add key
            </>
          )}
        </Button>
      </div>
    </div>
  );
}

/** Explains `hub/free` above the free-tier grid. */
export function FreeProfileCallout({ usable }: { usable: number }) {
  return (
    <div className="mb-3 flex flex-wrap items-center gap-x-4 gap-y-2 rounded-xl border border-good/25 bg-good/6 px-4 py-3">
      <Gift className="size-4 shrink-0 text-good" aria-hidden />
      <p className="min-w-[260px] flex-1 text-[12.5px] leading-relaxed text-muted">
        Add a free key from any of these, then point your coding tool at{" "}
        <code className="rounded bg-surface-2 px-1 font-mono text-[11.5px] text-fg">hub/free</code>. It only uses the{" "}
        <span className="font-medium text-fg tabular">{usable}</span> providers marked hub/free, strongest coding models
        first, then your local models, and records $0 for them.
      </p>
      <CopyButton value="hub/free" label="Copy model" />
    </div>
  );
}
