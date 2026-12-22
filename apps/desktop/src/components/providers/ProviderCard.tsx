import type { ReactNode } from "react";
import { ArrowUpRight, Check, Loader2, Plus, X } from "lucide-react";
import type { ProviderView } from "@/lib/types";
import { fmtCountdown, fmtMs } from "@/lib/format";
import { cn } from "@/lib/utils";
import { ProviderLogo } from "@/components/common";
import { FreeTierBadge, hasFreeTier } from "./FreeTier";
import { QuotaBadge } from "@/components/quota/QuotaBar";
import { cardStatus, primaryModel, priceLabel, TIER_LABEL, WIRE_LABEL, type CardStatus, type TestMap } from "./status";

function StatusPill({ s }: { s: CardStatus }) {
  const base = "inline-flex h-5 items-center gap-1.5 rounded-full px-2 text-[11.5px] font-medium whitespace-nowrap tabular";
  const dot = (c: string) => <span className={cn("size-1.5 rounded-full", c)} aria-hidden />;
  switch (s.kind) {
    case "none":
      return <span className="text-[12px] text-faint">No connections</span>;
    case "paused":
      return (
        <span className={cn(base, "bg-surface-2 text-faint ring-1 ring-line ring-inset")}>
          {dot("bg-faint/70")} Paused · {s.total}
        </span>
      );
    case "testing":
      return (
        <span className={cn(base, "bg-accent-soft text-accent")}>
          <Loader2 className="size-3 animate-spin" aria-hidden /> Testing {s.done}/{s.total}
        </span>
      );
    case "ok":
      return (
        <span className={cn(base, "bg-good/12 text-good")}>
          {dot("bg-good")} {s.ready === s.total ? `${s.total} connected` : `${s.ready} of ${s.total} ready`}
        </span>
      );
    case "cooldown":
      return (
        <span className={cn(base, "bg-warn/12 text-warn")}>
          {dot("bg-warn")} Cooling · {fmtCountdown(s.soonestMs)}
        </span>
      );
    case "error":
      return (
        <span className={cn(base, "bg-bad/12 text-bad")} title={s.message}>
          {dot("bg-bad")} {s.total > 1 ? `${s.total} keys failing` : "Key error"}
        </span>
      );
  }
}

/** Last test-all result for this provider's enabled accounts, if any finished. */
function testSummary(p: ProviderView, tests: TestMap) {
  const done = p.accounts
    .filter((a) => a.enabled)
    .map((a) => tests[a.id])
    .filter((t) => t?.status === "ok" || t?.status === "fail");
  if (done.length === 0) return null;
  const fails = done.filter((t) => t?.status === "fail");
  const oks = done.filter((t) => t?.status === "ok");
  const fastest = oks.reduce((m, t) => (t?.status === "ok" ? Math.min(m, t.latency_ms) : m), Infinity);
  return {
    ok: oks.length,
    failed: fails.length,
    latency: Number.isFinite(fastest) ? fastest : null,
    error: fails[0]?.status === "fail" ? fails[0].error : undefined,
  };
}

export function ProviderCard({
  provider: p,
  now,
  fetchedAt,
  tests,
  onOpen,
}: {
  provider: ProviderView;
  now: number;
  fetchedAt: number;
  tests: TestMap;
  onOpen: () => void;
}) {
  const s = cardStatus(p, now, fetchedAt, tests);
  const model = primaryModel(p);
  const tr = s.kind === "testing" ? null : testSummary(p, tests);
  const connected = p.accounts.length > 0;
  const hint =
    s.kind === "ok" && (s.cooling > 0 || s.errors > 0)
      ? [s.cooling > 0 && `${s.cooling} cooling · ${fmtCountdown(s.soonestMs)}`, s.errors > 0 && `${s.errors} failing`]
          .filter(Boolean)
          .join(" · ")
      : null;

  return (
    <button
      type="button"
      onClick={onOpen}
      aria-label={`${p.name}: open details`}
      className={cn(
        "group relative flex min-w-0 flex-col rounded-xl border border-line bg-surface text-left",
        "transition-[border-color,background-color,box-shadow,transform] duration-150",
        "hover:-translate-y-px hover:border-line-strong hover:shadow-[0_6px_20px_-10px_rgb(0_0_0/0.35)]",
        "focus-visible:border-accent focus-visible:ring-3 focus-visible:ring-accent/20 focus-visible:outline-none",
        s.kind === "error" && "border-bad/35",
      )}
    >
      <div className="flex items-center gap-3 px-3.5 pt-3.5 pb-3">
        <ProviderLogo id={p.id} name={p.name} size={32} />
        <div className="min-w-0 flex-1">
          <div className="flex min-w-0 items-center gap-1.5">
            <p className="truncate text-[13.5px] leading-5 font-medium text-fg">{p.name}</p>
            {hasFreeTier(p) && <FreeTierBadge className="shrink-0" />}
          </div>
          <div className="mt-0.5 flex h-5 items-center gap-1.5">
            <StatusPill s={s} />
            <QuotaBadge
              compact
              health={
                p.accounts
                  .filter((a) => a.enabled && a.health.quota_used_pct != null)
                  .sort((a, b) => (b.health.quota_used_pct ?? 0) - (a.health.quota_used_pct ?? 0))[0]?.health
              }
              className="shrink-0"
            />
          </div>
        </div>
        <span
          className={cn(
            "absolute top-3 right-3 flex items-center gap-1 rounded-md border border-line bg-surface-2/80 px-1.5 py-0.5 text-[10.5px] text-faint backdrop-blur",
            "opacity-0 transition-opacity duration-150 group-hover:opacity-100 group-focus-visible:opacity-100",
          )}
          aria-hidden
        >
          {TIER_LABEL[p.tier] ?? p.tier} · {WIRE_LABEL[p.wire] ?? p.wire}
        </span>
      </div>
      <div
        className={cn(
          "mt-auto flex h-8 items-center gap-2 border-t border-line/70 px-3.5 text-[11.5px]",
          connected ? "bg-surface-2/35" : "",
        )}
      >
        {tr ? (
          tr.failed > 0 && tr.ok > 0 ? (
            <span className="flex min-w-0 items-center gap-1.5 text-warn tabular" title={tr.error}>
              <X className="size-3.5 shrink-0" aria-hidden />
              <span className="truncate">
                {tr.ok}/{tr.ok + tr.failed} passed · {tr.error ?? "some failed"}
              </span>
            </span>
          ) : tr.failed > 0 ? (
            <span className="flex min-w-0 items-center gap-1.5 text-bad" title={tr.error}>
              <X className="size-3.5 shrink-0" aria-hidden />
              <span className="truncate">{tr.error ?? `${tr.failed} failed`}</span>
            </span>
          ) : (
            <span className="flex items-center gap-1.5 text-good tabular">
              <Check className="size-3.5" aria-hidden /> Test passed{tr.latency != null && ` · ${fmtMs(tr.latency)}`}
            </span>
          )
        ) : hint ? (
          <span className="truncate text-warn tabular">{hint}</span>
        ) : model ? (
          <>
            <span className="min-w-0 truncate font-mono text-[11px] text-muted" title={model.id}>
              {model.name ?? model.id}
            </span>
            <span className="ml-auto shrink-0 text-faint tabular">{priceLabel(model)}</span>
          </>
        ) : (
          <span className="text-faint">{p.open_catalog ? "Open catalog" : "No models listed"}</span>
        )}
        {!connected && (
          <span
            className={cn(
              "absolute right-3 bottom-1.5 flex h-5 items-center gap-1 rounded-md bg-accent px-1.5 text-[11px] font-medium text-accent-fg",
              "opacity-0 transition-opacity duration-150 group-hover:opacity-100",
            )}
            aria-hidden
          >
            <Plus className="size-3" /> {p.auth_kind === "none" ? "Connect" : "Add key"}
          </span>
        )}
        {connected && !tr && !hint && (
          <ArrowUpRight
            className="size-3.5 shrink-0 text-faint opacity-0 transition-opacity group-hover:opacity-100"
            aria-hidden
          />
        )}
      </div>
    </button>
  );
}

/** Dashed "add" tile used in the Custom endpoints grid. */
export function AddTile({ title, subtitle, icon, onClick }: { title: string; subtitle: string; icon: ReactNode; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn(
        "group flex min-h-[94px] items-center gap-3 rounded-xl border border-dashed border-line-strong px-3.5 text-left",
        "transition-colors hover:border-accent/60 hover:bg-accent-soft/40 focus-visible:border-accent focus-visible:outline-none",
      )}
    >
      <span className="grid size-8 shrink-0 place-items-center rounded-[9px] border border-line bg-surface-2 text-muted transition-colors group-hover:border-accent/40 group-hover:text-accent [&>svg]:size-4">
        {icon}
      </span>
      <span className="min-w-0">
        <span className="block text-[13px] font-medium text-fg">{title}</span>
        <span className="block truncate text-[11.5px] text-faint">{subtitle}</span>
      </span>
    </button>
  );
}
