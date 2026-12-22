// Quota (ADR-011): how much of each provider account and hub key is left, and when it
// resets. Owner: everything + manual limits; viewer: accounts without labels; basic
// account: its own keys.
import { useId, useMemo, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { ChevronDown, Gauge, KeyRound, RefreshCw, SlidersHorizontal } from "lucide-react";
import { api } from "@/lib/api";
import { qk, useQuota } from "@/lib/queries";
import { useRole } from "@/lib/session";
import type { AccountQuota, KeyQuota, ManualLimits, QuotaConfig, QuotaDoc } from "@/lib/types";
import { fmtCompact, fmtUsd } from "@/lib/format";
import { cn } from "@/lib/utils";
import {
  Badge,
  Button,
  Card,
  CardHeader,
  EmptyState,
  ErrorState,
  Field,
  Input,
  PageHeader,
  Segmented,
  Skeleton,
  Switch,
} from "@/components/ui/primitives";
import { Dialog, useToast } from "@/components/ui/overlay";
import { ProviderLogo } from "@/components/common";
import { fmtAmount, QuotaBar, QuotaStatusBadge } from "@/components/quota/QuotaBar";

const SOURCE_LABEL: Record<AccountQuota["source"], string> = {
  headers: "Provider headers",
  manual: "Manual limit",
  key_info: "Key info",
  none: "No data yet",
};

const ORDER = { exhausted: 0, warning: 1, ok: 2, unknown: 3 } as const;

export function QuotaPage() {
  const role = useRole();
  const owner = role === "admin";
  const quota = useQuota();
  const qc = useQueryClient();
  const toast = useToast();
  const [editing, setEditing] = useState<AccountQuota | null>(null);

  const onSaved = (doc: QuotaDoc) => {
    qc.setQueryData(qk.quota, doc);
    void qc.invalidateQueries({ queryKey: qk.providers });
  };
  const refresh = useMutation({
    mutationFn: api.refreshQuota,
    onSuccess: onSaved,
    onError: (e) => toast({ tone: "error", title: "Couldn’t refresh", description: e instanceof Error ? e.message : String(e) }),
  });
  const saveCfg = useMutation({
    mutationFn: api.saveQuotaConfig,
    onSuccess: (doc) => {
      onSaved(doc);
      toast({ tone: "success", title: "Quota settings saved" });
    },
    onError: (e) => toast({ tone: "error", title: "Couldn’t save", description: e instanceof Error ? e.message : String(e) }),
  });

  const accounts = useMemo(
    () =>
      [...(quota.data?.accounts ?? [])].sort(
        (a, b) =>
          Number(b.enabled) - Number(a.enabled) ||
          ORDER[a.status] - ORDER[b.status] ||
          (b.used_pct ?? -1) - (a.used_pct ?? -1) ||
          a.provider_name.localeCompare(b.provider_name),
      ),
    [quota.data],
  );
  const keys = quota.data?.keys ?? [];
  const exhausted = accounts.filter((a) => a.status === "exhausted").length + keys.filter((k) => k.status === "exhausted").length;
  const warning = accounts.filter((a) => a.status === "warning").length + keys.filter((k) => k.status === "warning").length;
  const cfg = quota.data?.config;

  return (
    <>
      <PageHeader
        title={role === "user" ? "My quota" : "Quota"}
        description={
          role === "user"
            ? "How much of each of your keys’ limits is left, and when it resets."
            : "How much quota each provider account and hub key has left, and when it resets. Read passively from provider rate-limit headers, or counted by the hub against limits you set."
        }
        actions={
          owner && (
            <>
              {cfg && (
                <label className="mr-2 flex items-center gap-2 text-[12.5px] text-muted" title="Calls OpenRouter GET /api/v1/key and DeepSeek GET /user/balance (free, documented) when this page loads">
                  <Switch
                    size="sm"
                    label="Check key info"
                    checked={cfg.probe_key_info}
                    disabled={saveCfg.isPending}
                    onChange={(v) => saveCfg.mutate({ ...cfg, probe_key_info: v })}
                  />
                  Check key info
                </label>
              )}
              <Button variant="outline" size="sm" loading={refresh.isPending} onClick={() => refresh.mutate()}>
                <RefreshCw /> Refresh
              </Button>
            </>
          )
        }
      />

      {quota.isLoading ? (
        <div className="space-y-3">
          <Skeleton className="h-24 rounded-xl" />
          <Skeleton className="h-64 rounded-xl" />
        </div>
      ) : quota.isError ? (
        <ErrorState error={quota.error} onRetry={() => quota.refetch()} />
      ) : (
        <div className="space-y-4">
          {(exhausted > 0 || warning > 0) && (
            <div
              role="status"
              className={cn(
                "rounded-xl border px-4 py-3 text-[13px]",
                exhausted > 0 ? "border-bad/30 bg-bad/6 text-bad" : "border-warn/30 bg-warn/6 text-warn",
              )}
            >
              {exhausted > 0 && `${exhausted} exhausted (skipped by the router until reset)`}
              {exhausted > 0 && warning > 0 && " · "}
              {warning > 0 && `${warning} at or above 80%`}
            </div>
          )}

          {role !== "user" && (
            <Card>
              <CardHeader
                title="Provider accounts"
                description="Exhausted accounts are skipped until their reset; accounts above 90% go to the back of the rotation."
              />
              {accounts.length === 0 ? (
                <EmptyState icon={<Gauge />} title="No provider accounts" description="Add a provider key on the Providers page." />
              ) : (
                <ul className="mt-3 divide-y divide-line/70">
                  {accounts.map((a, i) => (
                    <AccountRow key={a.account_id ?? `${a.provider}-${i}`} a={a} owner={owner} onEdit={() => setEditing(a)} />
                  ))}
                </ul>
              )}
            </Card>
          )}

          {role !== "viewer" && (
            <Card>
              <CardHeader
                title={role === "user" ? "Your keys" : "Hub keys"}
                description="Limits set on hub-issued keys (Keys page). Requests over a limit get HTTP 429 until it resets."
              />
              {keys.length === 0 ? (
                <EmptyState icon={<KeyRound />} title="No hub keys" description={role === "user" ? "Ask the hub owner for a key." : "Create one on the Keys page."} />
              ) : (
                <ul className="mt-3 divide-y divide-line/70">
                  {keys.map((k) => (
                    <KeyRow key={k.key_id} k={k} />
                  ))}
                </ul>
              )}
            </Card>
          )}
        </div>
      )}

      {owner && cfg && editing && (
        <LimitsDialog
          account={editing}
          config={cfg}
          saving={saveCfg.isPending}
          onClose={() => setEditing(null)}
          onSave={(next) => saveCfg.mutate(next, { onSuccess: () => setEditing(null) })}
        />
      )}
    </>
  );
}

function AccountRow({ a, owner, onEdit }: { a: AccountQuota; owner: boolean; onEdit: () => void }) {
  const [open, setOpen] = useState(false);
  const top = a.windows.reduce<AccountQuota["windows"][number] | null>(
    (best, w) => (w.used_pct != null && (best?.used_pct == null || w.used_pct > best.used_pct) ? w : best),
    null,
  );
  const hasDetail = a.windows.length > 0 || !!a.manual || !!a.key_info;
  const detail =
    a.source === "headers" && top
      ? `${top.model} · ${top.name}${top.limit != null && top.remaining != null ? ` ${fmtCompact(top.remaining)} / ${fmtCompact(top.limit)} left` : ""}`
      : a.source === "manual" && a.manual?.lines.length
        ? a.manual.lines
            .slice()
            .sort((x, y) => y.used_pct - x.used_pct)
            .map((l) => `${l.name} ${fmtAmount(l.used, l.unit)} / ${fmtAmount(l.limit, l.unit)}`)[0]
        : undefined;
  return (
    <li className={cn("px-5 py-3", !a.enabled && "opacity-60")}>
      <div className="flex flex-wrap items-center gap-3">
        <ProviderLogo id={a.provider} name={a.provider_name} size={28} />
        <div className="min-w-0 flex-1">
          <p className="truncate text-[13px] font-medium">
            {a.provider_name}
            {a.label && <span className="ml-1.5 font-normal text-muted">· {a.label}</span>}
          </p>
          <p className="text-[11.5px] text-faint">
            {SOURCE_LABEL[a.source]}
            {a.bridge && " · CLI Bridge: hub-counted usage only"}
            {!a.enabled && " · disabled"}
          </p>
        </div>
        <QuotaStatusBadge status={a.status} />
        {owner && (
          <Button size="sm" variant="ghost" onClick={onEdit}>
            <SlidersHorizontal /> {a.manual ? "Edit limits" : "Set limits"}
          </Button>
        )}
        {hasDetail && (
          <Button size="icon-sm" variant="ghost" aria-label={open ? "Hide details" : "Show details"} aria-expanded={open} onClick={() => setOpen((o) => !o)}>
            <ChevronDown className={cn("transition-transform", open && "rotate-180")} />
          </Button>
        )}
      </div>
      {a.used_pct != null && (
        <QuotaBar
          className="mt-2.5"
          label="Most used window"
          detail={detail}
          usedPct={a.used_pct}
          resetAtMs={a.reset_at_ms}
          exhausted={a.status === "exhausted"}
        />
      )}
      {open && (
        <div className="mt-3 space-y-3 rounded-lg border border-line bg-surface-2/40 p-3">
          {a.windows.length > 0 && (
            <div className="space-y-2">
              <p className="text-[11.5px] font-medium tracking-wide text-faint uppercase">Provider rate-limit headers</p>
              {a.windows.map((w) => (
                <QuotaBar
                  key={`${w.model}-${w.name}`}
                  label={`${w.model} · ${w.name}`}
                  detail={w.limit != null && w.remaining != null ? `${fmtCompact(w.remaining)} / ${fmtCompact(w.limit)} left` : undefined}
                  usedPct={w.used_pct}
                  resetAtMs={w.reset_at_ms}
                />
              ))}
            </div>
          )}
          {a.manual && (
            <div className="space-y-2">
              <p className="text-[11.5px] font-medium tracking-wide text-faint uppercase">
                Manual limits{a.manual.inherited ? " (provider-wide)" : ""}
              </p>
              {a.manual.lines.map((l) => (
                <QuotaBar
                  key={l.name}
                  label={l.name}
                  detail={`${fmtAmount(l.used, l.unit)} / ${fmtAmount(l.limit, l.unit)}`}
                  usedPct={l.used_pct}
                  resetAtMs={l.reset_at_ms}
                />
              ))}
            </div>
          )}
          {a.key_info && (
            <div className="space-y-1 text-[12.5px]">
              <p className="text-[11.5px] font-medium tracking-wide text-faint uppercase">Key info</p>
              {a.key_info.error ? (
                <p className="text-bad">{a.key_info.error}</p>
              ) : (
                <>
                  {a.key_info.credit_limit_usd != null && (
                    <p>
                      Credit: {fmtUsd(a.key_info.credit_remaining_usd ?? 0)} left of {fmtUsd(a.key_info.credit_limit_usd)}
                      {a.key_info.credit_reset && ` (resets ${a.key_info.credit_reset})`}
                    </p>
                  )}
                  {a.key_info.usage_daily_usd != null && (
                    <p className="text-muted">
                      Spent today {fmtUsd(a.key_info.usage_daily_usd)} · this month {fmtUsd(a.key_info.usage_monthly_usd ?? 0)}
                    </p>
                  )}
                  {a.key_info.free_requests_limit != null && (
                    <p className="text-muted">
                      Free-model requests today: {a.key_info.free_requests_remaining ?? "?"} of {a.key_info.free_requests_limit} left
                    </p>
                  )}
                  {a.key_info.balances?.map((b) => (
                    <p key={b.currency}>
                      Balance: {b.total.toFixed(2)} {b.currency}
                      {a.key_info?.available === false && <span className="ml-1.5 text-bad">(not enough for API calls)</span>}
                    </p>
                  ))}
                </>
              )}
            </div>
          )}
        </div>
      )}
    </li>
  );
}

function KeyRow({ k }: { k: KeyQuota }) {
  return (
    <li className="px-5 py-3">
      <div className="flex flex-wrap items-center gap-3">
        <span className="grid size-7 place-items-center rounded-md bg-surface-2 text-muted [&_svg]:size-3.5">
          <KeyRound />
        </span>
        <div className="min-w-0 flex-1">
          <p className="truncate text-[13px] font-medium">{k.name}</p>
          <p className="truncate font-mono text-[11.5px] text-faint">
            {k.prefix}…{k.username && <span className="ml-1.5 font-sans">· {k.username}</span>}
          </p>
        </div>
        <QuotaStatusBadge status={k.lines.length === 0 && k.status === "unknown" ? "unknown" : k.status} />
      </div>
      {k.lines.length === 0 ? (
        <p className="mt-1.5 text-[12px] text-faint">No token or cost limits on this key.</p>
      ) : (
        <div className="mt-2.5 space-y-2">
          {k.lines.map((l) => (
            <QuotaBar
              key={l.name}
              label={l.name}
              detail={`${fmtAmount(l.used, l.unit)} / ${fmtAmount(l.limit, l.unit)}`}
              usedPct={l.used_pct}
              resetAtMs={l.reset_at_ms}
            />
          ))}
        </div>
      )}
    </li>
  );
}

const NUM_FIELDS: { key: keyof ManualLimits; label: string; hint: string; step?: string }[] = [
  { key: "daily_requests", label: "Requests per day", hint: "Counted by the hub" },
  { key: "monthly_requests", label: "Requests per month", hint: "" },
  { key: "daily_tokens", label: "Tokens per day", hint: "Input + output" },
  { key: "monthly_tokens", label: "Tokens per month", hint: "" },
  { key: "monthly_usd", label: "Monthly budget (USD)", hint: "Hub-estimated cost", step: "0.5" },
];

function timezones(): string[] {
  try {
    return (Intl as unknown as { supportedValuesOf?: (k: string) => string[] }).supportedValuesOf?.("timeZone") ?? [];
  } catch {
    return [];
  }
}

function LimitsDialog({
  account,
  config,
  saving,
  onClose,
  onSave,
}: {
  account: AccountQuota;
  config: QuotaConfig;
  saving: boolean;
  onClose: () => void;
  onSave: (cfg: QuotaConfig) => void;
}) {
  const id = useId();
  const accId = account.account_id ?? "";
  const ownAcc = config.accounts?.[accId];
  const ownProv = config.providers?.[account.provider];
  const [scope, setScope] = useState<"account" | "provider">(ownAcc || !ownProv ? "account" : "provider");
  const start = (scope === "account" ? ownAcc : ownProv) ?? ownAcc ?? ownProv;
  const [draft, setDraft] = useState<ManualLimits>(() => ({ reset_hour: 0, reset_day: 1, ...(start ?? {}) }));
  const tz = useMemo(timezones, []);

  const set = (k: keyof ManualLimits, v: string) =>
    setDraft((d) => {
      const next = { ...d } as Record<string, unknown>;
      const n = Number(v);
      if (v.trim() === "" || !Number.isFinite(n)) delete next[k];
      else next[k] = k === "timezone" ? v : n;
      return next as unknown as ManualLimits;
    });

  const build = (limits: ManualLimits | null): QuotaConfig => {
    const accounts = { ...(config.accounts ?? {}) };
    const providers = { ...(config.providers ?? {}) };
    if (scope === "account") {
      if (limits) accounts[accId] = limits;
      else delete accounts[accId];
    } else {
      if (limits) providers[account.provider] = limits;
      else delete providers[account.provider];
    }
    return { ...config, accounts, providers };
  };
  const existing = scope === "account" ? ownAcc : ownProv;
  const any = NUM_FIELDS.some((f) => draft[f.key] != null);

  return (
    <Dialog
      open
      onClose={onClose}
      title={`Quota limits · ${account.provider_name}${account.label ? ` · ${account.label}` : ""}`}
      description="For providers that report nothing. The hub counts its own requests to this account and skips it once a limit is reached, until the window resets."
      className="w-[min(560px,calc(100vw-32px))]"
      footer={
        <>
          {existing && (
            <Button variant="ghost" className="mr-auto hover:text-bad" disabled={saving} onClick={() => onSave(build(null))}>
              Remove limits
            </Button>
          )}
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" loading={saving} disabled={!any} onClick={() => onSave(build(draft))}>
            Save
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <Segmented
          label="Applies to"
          value={scope}
          onChange={setScope}
          options={[
            { value: "account", label: "This account" },
            { value: "provider", label: `Every ${account.provider_name} account` },
          ]}
        />
        {account.suggested && (account.suggested.daily_requests || account.suggested.daily_tokens || account.suggested.notes) && (
          <div className="rounded-lg border border-line bg-surface-2/50 px-3 py-2 text-[12px] text-muted">
            <p>Free tier: {account.suggested.notes ?? "documented limits"}</p>
            {(account.suggested.daily_requests || account.suggested.daily_tokens) && (
              <Button
                size="sm"
                variant="outline"
                className="mt-1.5"
                onClick={() =>
                  setDraft((d) => ({
                    ...d,
                    ...(account.suggested?.daily_requests ? { daily_requests: account.suggested.daily_requests } : {}),
                    ...(account.suggested?.daily_tokens ? { daily_tokens: account.suggested.daily_tokens } : {}),
                  }))
                }
              >
                Use free-tier defaults
              </Button>
            )}
          </div>
        )}
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          {NUM_FIELDS.map((f) => (
            <Field key={f.key} label={f.label} hint={f.hint || undefined} htmlFor={`${id}-${f.key}`}>
              <Input
                id={`${id}-${f.key}`}
                type="number"
                min={0}
                step={f.step ?? "1"}
                inputMode="decimal"
                placeholder="No limit"
                value={(draft[f.key] as number | undefined) ?? ""}
                onChange={(e) => set(f.key, e.target.value)}
              />
            </Field>
          ))}
        </div>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
          <Field label="Daily reset hour" hint="0–23, local" htmlFor={`${id}-hour`}>
            <Input
              id={`${id}-hour`}
              type="number"
              min={0}
              max={23}
              value={draft.reset_hour}
              onChange={(e) => setDraft((d) => ({ ...d, reset_hour: Math.min(23, Math.max(0, Number(e.target.value) || 0)) }))}
            />
          </Field>
          <Field label="Monthly reset day" hint="1–28" htmlFor={`${id}-day`}>
            <Input
              id={`${id}-day`}
              type="number"
              min={1}
              max={28}
              value={draft.reset_day}
              onChange={(e) => setDraft((d) => ({ ...d, reset_day: Math.min(28, Math.max(1, Number(e.target.value) || 1)) }))}
            />
          </Field>
          <Field label="Timezone" hint="Empty = the hub’s" htmlFor={`${id}-tz`}>
            <Input
              id={`${id}-tz`}
              list={`${id}-tzs`}
              placeholder="e.g. UTC"
              value={draft.timezone ?? ""}
              onChange={(e) =>
                setDraft((d) => {
                  const v = e.target.value;
                  const next = { ...d };
                  if (v.trim()) next.timezone = v;
                  else delete next.timezone;
                  return next;
                })
              }
            />
            <datalist id={`${id}-tzs`}>
              {tz.map((z) => (
                <option key={z} value={z} />
              ))}
            </datalist>
          </Field>
        </div>
        {account.bridge && (
          <Badge tone="neutral">CLI Bridge: only requests made through this hub are counted.</Badge>
        )}
      </div>
    </Dialog>
  );
}
