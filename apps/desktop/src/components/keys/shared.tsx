// Hub-issued API keys (ADR-008): usage bars, key cards, create/edit form and
// the show-once dialog. Used by the owner's Keys page and a basic account's
// own usage page (read-only cards there).
import { useMemo, useState, type FormEvent, type ReactNode } from "react";
import { AlertTriangle, CalendarClock, Clock, KeyRound, ListFilter, Pencil, Trash2, UserRound } from "lucide-react";
import type { HubKey, HubUser, NewKey } from "@/lib/types";
import { fmtCompact, fmtInt, fmtRelative, fmtUsd } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, CopyButton, Field, Input } from "@/components/ui/primitives";
import { Dialog } from "@/components/ui/overlay";

/** "resets in 3h 12m" / "resets Jun 1". */
export function fmtReset(ms: number, now = Date.now()): string {
  const d = ms - now;
  if (d <= 0) return "resets now";
  if (d < 36 * 3_600_000) {
    const h = Math.floor(d / 3_600_000);
    const m = Math.floor((d % 3_600_000) / 60_000);
    return `resets in ${h ? `${h}h ` : ""}${m}m`;
  }
  return `resets ${new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric" })}`;
}

/** One limit: used vs. cap, coloured as it fills. */
export function UsageBar({
  label,
  used,
  limit,
  format,
  hint,
}: {
  label: string;
  used: number;
  limit: number;
  format: (n: number) => string;
  hint?: string;
}) {
  const pct = limit > 0 ? Math.min(100, (used / limit) * 100) : 0;
  const tone = pct >= 100 ? "bg-bad" : pct >= 80 ? "bg-warn" : "bg-accent";
  return (
    <div className="min-w-0">
      <div className="flex items-baseline justify-between gap-2 text-[11.5px]">
        <span className="text-muted">{label}</span>
        <span className="truncate text-faint tabular">
          <span className={cn("font-medium", pct >= 100 ? "text-bad" : "text-fg")}>{format(used)}</span> / {format(limit)}
        </span>
      </div>
      <div
        className="mt-1 h-1.5 overflow-hidden rounded-full bg-surface-2"
        role="meter"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={limit}
        aria-valuenow={Math.min(used, limit)}
      >
        <div className={cn("h-full rounded-full transition-[width] duration-500", tone)} style={{ width: `${Math.max(pct, used > 0 ? 2 : 0)}%` }} />
      </div>
      {hint && <p className="mt-0.5 text-[10.5px] text-faint">{hint}</p>}
    </div>
  );
}

const tokens = (u: { input_tokens: number; output_tokens: number }) => u.input_tokens + u.output_tokens;

export function hasLimits(k: HubKey): boolean {
  return !!(k.daily_tokens || k.monthly_tokens || k.daily_usd || k.monthly_usd || k.rpm || k.models?.length);
}

export function StatusBadge({ k }: { k: HubKey }) {
  if (k.status === "revoked") return <Badge tone="bad">Revoked</Badge>;
  if (k.status === "expired") return <Badge tone="warn">Expired</Badge>;
  return <Badge tone="good">Active</Badge>;
}

/** A key with its limits as usage bars. Actions only for the owner. */
export function KeyCard({
  k,
  onEdit,
  onRevoke,
  onRequests,
  showOwner = true,
}: {
  k: HubKey;
  onEdit?: () => void;
  onRevoke?: () => void;
  onRequests?: () => void;
  showOwner?: boolean;
}) {
  const t = k.usage.today;
  const mo = k.usage.month;
  const bars: ReactNode[] = [];
  if (k.daily_tokens)
    bars.push(<UsageBar key="dt" label="Tokens today" used={tokens(t) + k.live.reserved_tokens} limit={k.daily_tokens} format={fmtCompact} hint={fmtReset(k.resets.day_ms)} />);
  if (k.monthly_tokens)
    bars.push(<UsageBar key="mt" label="Tokens this month" used={tokens(mo) + k.live.reserved_tokens} limit={k.monthly_tokens} format={fmtCompact} hint={fmtReset(k.resets.month_ms)} />);
  if (k.daily_usd) bars.push(<UsageBar key="du" label="Spend today" used={t.cost_usd} limit={k.daily_usd} format={(n) => fmtUsd(n)} hint={fmtReset(k.resets.day_ms)} />);
  if (k.monthly_usd)
    bars.push(<UsageBar key="mu" label="Spend this month" used={mo.cost_usd} limit={k.monthly_usd} format={(n) => fmtUsd(n)} hint={fmtReset(k.resets.month_ms)} />);
  if (k.rpm) bars.push(<UsageBar key="rpm" label="Requests / minute" used={k.live.requests_last_minute} limit={k.rpm} format={fmtInt} />);
  const inactive = k.status !== "active";

  return (
    <Card className={cn("flex flex-col", inactive && "opacity-70")}>
      <div className="flex items-start justify-between gap-3 px-4 pt-3.5">
        <div className="min-w-0">
          <p className="flex items-center gap-2 text-[13.5px] font-semibold">
            <KeyRound className="size-3.5 shrink-0 text-accent" aria-hidden />
            <span className="truncate">{k.name}</span>
            <StatusBadge k={k} />
          </p>
          <p className="mt-1 flex flex-wrap items-center gap-x-2.5 gap-y-0.5 text-[11.5px] text-faint">
            <code className="font-mono text-muted">{k.prefix}…</code>
            {showOwner && (
              <span className="flex items-center gap-1">
                <UserRound className="size-3" aria-hidden />
                {k.username ?? "owner"}
              </span>
            )}
            <span className="flex items-center gap-1">
              <Clock className="size-3" aria-hidden />
              {k.last_used_ms ? `used ${fmtRelative(k.last_used_ms)}` : "never used"}
            </span>
            {k.expires_at_ms && !k.revoked_at_ms && (
              <span className={cn("flex items-center gap-1", k.status === "expired" && "text-warn")}>
                <CalendarClock className="size-3" aria-hidden />
                {k.status === "expired" ? "expired" : "expires"} {new Date(k.expires_at_ms).toLocaleDateString()}
              </span>
            )}
          </p>
        </div>
        {(onEdit || onRevoke) && !inactive && (
          <div className="-mr-1.5 flex shrink-0 items-center">
            {onEdit && (
              <Button size="icon-sm" variant="ghost" onClick={onEdit} aria-label={`Edit limits of ${k.name}`} title="Edit limits">
                <Pencil />
              </Button>
            )}
            {onRevoke && (
              <Button size="icon-sm" variant="ghost" onClick={onRevoke} aria-label={`Revoke ${k.name}`} title="Revoke" className="hover:text-bad">
                <Trash2 />
              </Button>
            )}
          </div>
        )}
      </div>

      <div className="grid flex-1 gap-2.5 px-4 py-3 sm:grid-cols-2">
        {bars.length ? (
          bars
        ) : (
          <p className="col-span-full text-[12px] text-faint">
            No token, spend or rate limits. Today: {fmtInt(t.requests)} requests · {fmtCompact(tokens(t))} tokens · {fmtUsd(t.cost_usd)}
          </p>
        )}
      </div>

      <div className="flex flex-wrap items-center gap-1.5 border-t border-line px-4 py-2.5 text-[11.5px]">
        <span className="text-faint">Models</span>
        {k.models?.length ? (
          k.models.map((m) => (
            <code key={m} className="rounded bg-surface-2 px-1.5 py-0.5 font-mono text-[11px] text-muted">
              {m}
            </code>
          ))
        ) : (
          <span className="text-muted">any</span>
        )}
        <span className="ml-auto flex items-center gap-2 text-faint tabular">
          {fmtInt(mo.requests)} req this month · {fmtUsd(mo.cost_usd)}
          {onRequests && (
            <Button size="sm" variant="ghost" onClick={onRequests} className="h-6 px-1.5" aria-label={`Recent requests of ${k.name}`}>
              <ListFilter className="size-3.5" /> Requests
            </Button>
          )}
        </span>
      </div>
    </Card>
  );
}

const EXPIRY = [
  { v: 0, label: "Never" },
  { v: 7, label: "7 days" },
  { v: 30, label: "30 days" },
  { v: 90, label: "90 days" },
  { v: 365, label: "1 year" },
];

const num = (s: string) => {
  const n = Number(s.replace(/[,_\s]/g, ""));
  return Number.isFinite(n) && n > 0 ? n : undefined;
};
const str = (n: number | null | undefined) => (n ? String(n) : "");

/** Create a key, or edit an existing key's name, limits and expiry. */
export function KeyFormDialog({
  open,
  onClose,
  users,
  initial,
  busy,
  error,
  onSubmit,
}: {
  open: boolean;
  onClose: () => void;
  users: HubUser[];
  initial?: HubKey | null;
  busy?: boolean;
  error?: string | null;
  onSubmit: (b: NewKey) => void;
}) {
  const edit = !!initial;
  const basic = useMemo(() => users.filter((u) => u.role === "user" && !u.disabled), [users]);
  const [name, setName] = useState(initial?.name ?? "");
  const [user, setUser] = useState(initial?.user_id ?? "");
  const [dt, setDt] = useState(str(initial?.daily_tokens));
  const [mt, setMt] = useState(str(initial?.monthly_tokens));
  const [du, setDu] = useState(str(initial?.daily_usd));
  const [mu, setMu] = useState(str(initial?.monthly_usd));
  const [rpm, setRpm] = useState(str(initial?.rpm));
  const [models, setModels] = useState((initial?.models ?? []).join(", "));
  const [st, setSt] = useState(str(initial?.session_tokens));
  const [su, setSu] = useState(str(initial?.session_usd));
  const [exp, setExp] = useState(0);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!name.trim()) return;
    // On edit, an empty field clears the limit (0).
    const z = edit ? 0 : undefined;
    onSubmit({
      name: name.trim(),
      ...(edit ? {} : { user: user || undefined }),
      daily_tokens: num(dt) ?? z,
      monthly_tokens: num(mt) ?? z,
      daily_usd: num(du) ?? z,
      monthly_usd: num(mu) ?? z,
      rpm: num(rpm) ?? z,
      session_tokens: num(st) ?? z,
      session_usd: num(su) ?? z,
      models: models
        .split(/[,\n]/)
        .map((m) => m.trim())
        .filter(Boolean),
      ...(edit && exp === 0 ? {} : { expires_in_days: exp || undefined }),
    });
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={edit ? `Edit ${initial?.name}` : "Create a hub key"}
      description={
        edit
          ? "Changes apply to the next request. Leave a limit empty to remove it."
          : "An API key for one person or tool. Limits are enforced before a request reaches any provider."
      }
      className="w-[min(560px,calc(100vw-32px))]"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" form="key-form" loading={busy} disabled={!name.trim()}>
            {edit ? "Save limits" : "Create key"}
          </Button>
        </>
      }
    >
      <form id="key-form" onSubmit={submit} className="space-y-4">
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="Name" htmlFor="k-name" hint="e.g. “alice · laptop”">
            <Input id="k-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={80} autoFocus />
          </Field>
          {!edit && (
            <Field label="For" htmlFor="k-user" hint="Basic accounts see this key’s usage.">
              <select
                id="k-user"
                value={user}
                onChange={(e) => setUser(e.target.value)}
                className="h-8.5 w-full rounded-lg border border-line bg-bg/60 px-2.5 text-[13px] text-fg outline-none focus:border-accent"
              >
                <option value="">Me (owner)</option>
                {basic.map((u) => (
                  <option key={u.id} value={u.id}>
                    {u.username}
                  </option>
                ))}
              </select>
            </Field>
          )}
        </div>

        <fieldset>
          <legend className="mb-2 text-[12px] font-medium text-muted">Limits (empty = no limit)</legend>
          <div className="grid gap-3 sm:grid-cols-3">
            <Field label="Tokens / day" htmlFor="k-dt">
              <Input id="k-dt" inputMode="numeric" placeholder="500000" value={dt} onChange={(e) => setDt(e.target.value)} />
            </Field>
            <Field label="Tokens / month" htmlFor="k-mt">
              <Input id="k-mt" inputMode="numeric" placeholder="10000000" value={mt} onChange={(e) => setMt(e.target.value)} />
            </Field>
            <Field label="Requests / min" htmlFor="k-rpm">
              <Input id="k-rpm" inputMode="numeric" placeholder="30" value={rpm} onChange={(e) => setRpm(e.target.value)} />
            </Field>
            <Field label="USD / day" htmlFor="k-du">
              <Input id="k-du" inputMode="decimal" placeholder="5.00" value={du} onChange={(e) => setDu(e.target.value)} />
            </Field>
            <Field label="USD / month" htmlFor="k-mu">
              <Input id="k-mu" inputMode="decimal" placeholder="50.00" value={mu} onChange={(e) => setMu(e.target.value)} />
            </Field>
            <Field label={edit ? "Expiry from now" : "Expires"} htmlFor="k-exp">
              <select
                id="k-exp"
                value={exp}
                onChange={(e) => setExp(Number(e.target.value))}
                className="h-8.5 w-full rounded-lg border border-line bg-bg/60 px-2.5 text-[13px] text-fg outline-none focus:border-accent"
              >
                {EXPIRY.map((x) => (
                  <option key={x.v} value={x.v}>
                    {edit && x.v === 0 ? "Keep" : x.label}
                  </option>
                ))}
              </select>
            </Field>
          </div>
        </fieldset>

        <fieldset>
          <legend className="mb-2 text-[12px] font-medium text-muted">
            Runaway Guard per agent session (empty = hub default)
          </legend>
          <div className="grid gap-3 sm:grid-cols-3">
            <Field label="Tokens / session" htmlFor="k-st">
              <Input id="k-st" inputMode="numeric" placeholder="50000000" value={st} onChange={(e) => setSt(e.target.value)} />
            </Field>
            <Field label="USD / session" htmlFor="k-su">
              <Input id="k-su" inputMode="decimal" placeholder="20.00" value={su} onChange={(e) => setSu(e.target.value)} />
            </Field>
          </div>
        </fieldset>

        <Field
          label="Allowed models"
          htmlFor="k-models"
          hint="Comma-separated globs, e.g. hub/*, anthropic/claude-*. Empty = any model."
        >
          <Input
            id="k-models"
            className="font-mono text-[12.5px]"
            placeholder="hub/*, anthropic/claude-*"
            value={models}
            onChange={(e) => setModels(e.target.value)}
          />
        </Field>
        {error && (
          <p role="alert" className="text-[12.5px] text-bad">
            {error}
          </p>
        )}
      </form>
    </Dialog>
  );
}

/** The new key's secret, shown exactly once. */
export function ShowOnceDialog({ token, name, baseUrl, onClose }: { token: string | null; name: string; baseUrl: string; onClose: () => void }) {
  return (
    <Dialog
      open={!!token}
      onClose={onClose}
      title={`Key created: ${name}`}
      className="w-[min(560px,calc(100vw-32px))]"
      footer={
        <Button variant="primary" onClick={onClose}>
          I’ve saved it
        </Button>
      }
    >
      <p className="flex items-start gap-2 rounded-lg border border-warn/30 bg-warn/8 px-3 py-2 text-[12.5px] text-fg">
        <AlertTriangle className="mt-0.5 size-4 shrink-0 text-warn" aria-hidden />
        Copy it now. The hub stores only a hash, so this is the only time the key can be shown.
      </p>
      <div className="mt-3 flex items-center gap-2 rounded-lg border border-line bg-bg/60 py-1.5 pr-1.5 pl-3">
        <code className="min-w-0 flex-1 font-mono text-[12.5px] break-all text-fg" data-testid="new-key">
          {token}
        </code>
        <CopyButton value={token ?? ""} />
      </div>
      <p className="mt-4 text-[12px] font-medium text-muted">Use it like any OpenAI or Anthropic key</p>
      <pre className="mt-1.5 overflow-x-auto rounded-lg border border-line bg-surface-2/60 px-3 py-2 font-mono text-[11.5px] text-muted">
        {`OPENAI_BASE_URL=${baseUrl}/v1\nOPENAI_API_KEY=${token?.slice(0, 13)}…\n# Anthropic: ANTHROPIC_BASE_URL=${baseUrl}`}
      </pre>
    </Dialog>
  );
}
