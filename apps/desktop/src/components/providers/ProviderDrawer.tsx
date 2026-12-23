import { useEffect, useId, useState, type FormEvent, type ReactNode } from "react";
import {
  Gift,
  BookOpen,
  Brain,
  Check,
  ExternalLink,
  Eye,
  EyeOff,
  FlaskConical,
  ImageIcon,
  KeyRound,
  Link2,
  Pencil,
  Plus,
  Trash2,
  Wrench,
  X,
} from "lucide-react";
import type { AccountView, ModelInfo, ProviderView } from "@/lib/types";
import { useAccountMutations, useCustomProviderMutations, useNow } from "@/lib/queries";
import { fmtContext, fmtMs } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge, Button, CopyButton, Field, Input, Switch } from "@/components/ui/primitives";
import { ConfirmDialog, Sheet, useToast } from "@/components/ui/overlay";
import { HealthPill, ProviderLogo, TierBadge } from "@/components/common";
import { QuotaBadge } from "@/components/quota/QuotaBar";
import { accountState, fmtPrice, remainingMs, WIRE_LABEL } from "./status";
import { useTestRunnerCtx } from "./testRunner";
import { FreeTierBadge, hasFreeTier } from "./FreeTier";

const AUTH_LABEL: Record<string, string> = { bearer: "Bearer token", header: "API key header", none: "No key" };

export function ProviderDrawer({
  provider: p,
  open,
  onClose,
  fetchedAt,
  startAdding,
}: {
  provider: ProviderView | null;
  open: boolean;
  onClose: () => void;
  fetchedAt: number;
  startAdding: boolean;
}) {
  return (
    <Sheet
      open={open && !!p}
      onClose={onClose}
      label={p ? `${p.name} details` : "Provider details"}
      title={
        p && (
          <div className="flex min-w-0 items-center gap-3">
            <ProviderLogo id={p.id} name={p.name} size={36} />
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <h2 className="truncate text-[15px] font-semibold">{p.name}</h2>
                <TierBadge tier={p.tier} />
                {hasFreeTier(p) && <FreeTierBadge />}
              </div>
              <p className="truncate font-mono text-[11.5px] text-faint">{p.id}</p>
            </div>
          </div>
        )
      }
    >
      {p && <DrawerBody key={p.id} p={p} fetchedAt={fetchedAt} startAdding={startAdding} onClose={onClose} />}
    </Sheet>
  );
}

function Fact({ label, children, className }: { label: string; children: ReactNode; className?: string }) {
  return (
    <div className={cn("min-w-0 px-3 py-2.5", className)}>
      <p className="text-[11px] tracking-wide text-faint uppercase">{label}</p>
      <div className="mt-0.5 min-w-0 text-[12.5px] text-fg">{children}</div>
    </div>
  );
}

function SectionTitle({ children, action }: { children: ReactNode; action?: ReactNode }) {
  return (
    <div className="mb-2 flex items-center justify-between">
      <h3 className="text-[12.5px] font-semibold text-fg">{children}</h3>
      {action}
    </div>
  );
}

function DrawerBody({
  p,
  fetchedAt,
  startAdding,
  onClose,
}: {
  p: ProviderView;
  fetchedAt: number;
  startAdding: boolean;
  onClose: () => void;
}) {
  const [adding, setAdding] = useState(startAdding || p.accounts.length === 0);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const custom = useCustomProviderMutations();
  const toast = useToast();

  return (
    <div className="space-y-6">
      <div className="overflow-hidden rounded-xl border border-line bg-surface">
        <div className="grid grid-cols-2 divide-x divide-line">
          <Fact label="API format">{WIRE_LABEL[p.wire] ?? p.wire}</Fact>
          <Fact label="Auth">{AUTH_LABEL[p.auth_kind] ?? p.auth_kind}</Fact>
        </div>
        <div className="flex items-center gap-2 border-t border-line px-3 py-2">
          <Link2 className="size-3.5 shrink-0 text-faint" aria-hidden />
          <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-muted" title={p.base_url}>
            {p.base_url}
          </span>
          <CopyButton value={p.base_url} label="Copy base URL" />
        </div>
        {p.free_tier?.available && (
          <div className="border-t border-line bg-good/6 px-3 py-2.5 text-[12px]">
            <p className="flex items-center gap-1.5 font-medium text-good">
              <Gift className="size-3.5" aria-hidden /> Free tier
            </p>
            {p.free_tier.notes && <p className="mt-0.5 text-muted">{p.free_tier.notes}</p>}
            {p.free_profile_excluded && (
              <p className="mt-1 text-warn">
                Not used by <code className="font-mono">hub/free</code> on this server: {p.free_profile_excluded}
              </p>
            )}
            {!p.free_profile_excluded && (p.free_tier.models?.length ?? 0) > 0 && (
              <p className="mt-1 text-faint">
                Used by <code className="font-mono text-fg">hub/free</code>:{" "}
                <span className="font-mono">{p.free_tier.models?.join(", ")}</span>
              </p>
            )}
            <div className="mt-1.5 flex flex-wrap gap-x-4 gap-y-1">
              {p.signup_url && (
                <a href={p.signup_url} target="_blank" rel="noreferrer" className="flex items-center gap-1 text-accent hover:underline">
                  Sign up <ExternalLink className="size-3" />
                </a>
              )}
              {p.free_tier.docs_url && (
                <a href={p.free_tier.docs_url} target="_blank" rel="noreferrer" className="flex items-center gap-1 text-accent hover:underline">
                  Free-tier limits <ExternalLink className="size-3" />
                </a>
              )}
            </div>
          </div>
        )}
        {(p.docs || p.key_url) && (
          <div className="flex items-center gap-4 border-t border-line bg-surface-2/40 px-3 py-2 text-[12px]">
            {p.docs && (
              <a href={p.docs} target="_blank" rel="noreferrer" className="flex items-center gap-1.5 text-muted hover:text-fg">
                <BookOpen className="size-3.5" /> Docs
              </a>
            )}
            {p.key_url && (
              <a href={p.key_url} target="_blank" rel="noreferrer" className="flex items-center gap-1.5 text-muted hover:text-fg">
                <KeyRound className="size-3.5" /> Get an API key <ExternalLink className="size-3" />
              </a>
            )}
          </div>
        )}
      </div>

      <section>
        <SectionTitle
          action={
            !adding && (
              <Button size="sm" variant="ghost" onClick={() => setAdding(true)}>
                <Plus /> Add account
              </Button>
            )
          }
        >
          Accounts <span className="font-normal text-faint">· {p.accounts.length}</span>
        </SectionTitle>
        {adding && <AddAccountForm p={p} onDone={() => setAdding(false)} />}
        {p.accounts.length > 0 ? (
          <ul className={cn("divide-y divide-line overflow-hidden rounded-xl border border-line bg-surface", adding && "mt-3")}>
            {p.accounts.map((a) => (
              <AccountRow key={a.id} a={a} p={p} fetchedAt={fetchedAt} />
            ))}
          </ul>
        ) : (
          !adding && (
            <p className="rounded-xl border border-dashed border-line px-4 py-6 text-center text-[12.5px] text-faint">
              No accounts yet.
            </p>
          )
        )}
        <p className="mt-2 text-[11.5px] text-faint">
          Accounts rotate round-robin and cool down on rate limits. Keys live in your OS keychain.
        </p>
      </section>

      <section>
        <SectionTitle>
          Models <span className="font-normal text-faint">· {p.models.length}</span>
          {p.open_catalog && (
            <Badge tone="outline" className="ml-2">
              open catalog
            </Badge>
          )}
        </SectionTitle>
        <ModelTable p={p} />
        {p.open_catalog && (
          <p className="mt-2 text-[11.5px] text-faint">
            Any other model id also works: route it as <code className="font-mono text-muted">{p.id}/&lt;model&gt;</code>.
          </p>
        )}
      </section>

      {p.custom && (
        <section className="rounded-xl border border-bad/25 bg-bad/5 px-4 py-3">
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0">
              <p className="text-[12.5px] font-medium">Delete this endpoint</p>
              <p className="text-[11.5px] text-faint">Removes the provider file, its accounts and their keys.</p>
            </div>
            <Button size="sm" variant="outline" className="border-bad/40 text-bad hover:bg-bad/10" onClick={() => setConfirmDelete(true)}>
              <Trash2 /> Delete
            </Button>
          </div>
          <ConfirmDialog
            open={confirmDelete}
            onClose={() => setConfirmDelete(false)}
            loading={custom.remove.isPending}
            title={`Delete “${p.name}”?`}
            description={`Requests to ${p.id}/… stop working. Profiles that still target it must be edited first.`}
            onConfirm={() =>
              custom.remove.mutate(p.id, {
                onSuccess: () => {
                  setConfirmDelete(false);
                  onClose();
                  toast({ tone: "success", title: `${p.name} deleted` });
                },
                onError: (e) => toast({ tone: "error", title: "Couldn’t delete", description: e instanceof Error ? e.message : String(e) }),
              })
            }
          />
        </section>
      )}
    </div>
  );
}

function CapIcons({ m }: { m: ModelInfo }) {
  const caps: [boolean, ReactNode, string][] = [
    [m.caps.includes("tools"), <Wrench key="t" />, "Tools"],
    [m.caps.includes("vision"), <ImageIcon key="v" />, "Vision"],
    [m.caps.includes("thinking"), <Brain key="b" />, "Thinking"],
  ];
  return (
    <span className="flex items-center gap-1 text-faint [&_svg]:size-3">
      {caps.map(([on, icon, label]) => (
        <span key={label} title={label} aria-label={label} className={cn(!on && "opacity-20")}>
          {icon}
        </span>
      ))}
    </span>
  );
}

function ModelTable({ p }: { p: ProviderView }) {
  if (p.models.length === 0)
    return <p className="rounded-xl border border-dashed border-line px-4 py-5 text-center text-[12.5px] text-faint">No models listed.</p>;
  return (
    <div className="overflow-hidden rounded-xl border border-line">
      <table className="w-full table-fixed text-[12px]">
        <colgroup>
          <col />
          <col className="w-[68px]" />
          <col className="w-[60px]" />
          <col className="w-[64px]" />
          <col className="w-[76px]" />
        </colgroup>
        <thead className="bg-surface-2/60 text-[11px] text-faint">
          <tr>
            <th className="px-3 py-1.5 text-left font-medium">Model</th>
            <th className="px-2 py-1.5 text-right font-medium">Context</th>
            <th className="px-2 py-1.5 text-right font-medium" title="USD per 1M input tokens">
              In $/M
            </th>
            <th className="px-2 py-1.5 text-right font-medium" title="USD per 1M output tokens">
              Out $/M
            </th>
            <th className="px-3 py-1.5 text-right font-medium">Caps</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-line/70">
          {p.models.map((m) => (
            <tr key={m.id} className="group hover:bg-surface-2/40">
              <td className="px-3 py-1.5">
                <div className="flex items-center gap-1">
                  <div className="min-w-0 flex-1">
                    {m.name && <p className="truncate text-[12.5px] text-fg">{m.name}</p>}
                    <p className={cn("truncate font-mono", m.name ? "text-[11px] text-faint" : "text-[12px] text-fg")} title={m.id}>
                      {m.id}
                    </p>
                  </div>
                  <span className="opacity-0 group-hover:opacity-100">
                    <CopyButton value={`${p.id}/${m.id}`} label={`Copy ${p.id}/${m.id}`} />
                  </span>
                </div>
              </td>
              <td className="px-2 py-1.5 text-right text-muted tabular">{fmtContext(m.context)}</td>
              <td className="px-2 py-1.5 text-right text-muted tabular">{m.input_per_mtok === 0 ? "free" : fmtPrice(m.input_per_mtok)}</td>
              <td className="px-2 py-1.5 text-right text-muted tabular">{m.output_per_mtok === 0 ? "free" : fmtPrice(m.output_per_mtok)}</td>
              <td className="px-3 py-1.5">
                <div className="flex justify-end">
                  <CapIcons m={m} />
                </div>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function KeyInput({ id, value, onChange, autoFocus, placeholder = "sk-…" }: { id: string; value: string; onChange: (v: string) => void; autoFocus?: boolean; placeholder?: string }) {
  const [show, setShow] = useState(false);
  return (
    <div className="relative">
      <Input
        id={id}
        type={show ? "text" : "password"}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        autoComplete="off"
        spellCheck={false}
        className="pr-9 font-mono"
        autoFocus={autoFocus}
      />
      <button
        type="button"
        onClick={() => setShow((s) => !s)}
        className="absolute top-1/2 right-1.5 grid size-6 -translate-y-1/2 place-items-center rounded text-faint hover:text-fg"
        aria-label={show ? "Hide key" : "Show key"}
      >
        {show ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
      </button>
    </div>
  );
}

function AddAccountForm({ p, onDone }: { p: ProviderView; onDone: () => void }) {
  const id = useId();
  const { add } = useAccountMutations();
  const toast = useToast();
  const [label, setLabel] = useState("");
  const [key, setKey] = useState("");
  const [baseUrl, setBaseUrl] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const needsKey = p.auth_kind !== "none";
  const defaultLabel = p.accounts.length ? `${p.name} #${p.accounts.length + 1}` : "Default";

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (needsKey && !key.trim()) return setErr("Paste an API key");
    if (baseUrl && !/^https?:\/\//.test(baseUrl.trim())) return setErr("Base URL must start with http:// or https://");
    setErr(null);
    add.mutate(
      { provider: p.id, label: label.trim() || defaultLabel, api_key: needsKey ? key.trim() : undefined, base_url: baseUrl.trim() || undefined },
      {
        onSuccess: (acc) => {
          toast({ tone: "success", title: `${p.name} connected`, description: `“${acc.label}” is ready to route.` });
          onDone();
        },
      },
    );
  };

  return (
    <form onSubmit={submit} className="space-y-3 rounded-xl border border-accent/30 bg-accent-soft/30 p-4">
      <div className="grid grid-cols-2 gap-3">
        <Field label="Label" htmlFor={`${id}-label`}>
          <Input id={`${id}-label`} value={label} onChange={(e) => setLabel(e.target.value)} placeholder={defaultLabel} autoComplete="off" />
        </Field>
        <Field label={<>Base URL <span className="font-normal text-faint">(optional)</span></>} htmlFor={`${id}-url`}>
          <Input id={`${id}-url`} value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} placeholder="Default" className="font-mono" spellCheck={false} />
        </Field>
      </div>
      {needsKey && (
        <Field
          label={
            <span className="flex items-center justify-between">
              API key
              {p.key_url && (
                <a href={p.key_url} target="_blank" rel="noreferrer" className="flex items-center gap-1 text-[12px] font-normal text-accent hover:underline">
                  Get a key <ExternalLink className="size-3" />
                </a>
              )}
            </span>
          }
          htmlFor={`${id}-key`}
        >
          <KeyInput id={`${id}-key`} value={key} onChange={setKey} autoFocus />
        </Field>
      )}
      {(err || add.isError) && (
        <p role="alert" className="text-[12px] text-bad">
          {err ?? (add.error instanceof Error ? add.error.message : String(add.error))}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button size="sm" variant="ghost" onClick={onDone}>
          Cancel
        </Button>
        <Button size="sm" variant="primary" type="submit" loading={add.isPending}>
          {needsKey ? "Save key" : "Connect"}
        </Button>
      </div>
    </form>
  );
}

function AccountRow({ a, p, fetchedAt }: { a: AccountView; p: ProviderView; fetchedAt: number }) {
  const { patch, remove } = useAccountMutations();
  const { tests, runOne } = useTestRunnerCtx();
  const toast = useToast();
  const now = useNow(a.health.state === "cooldown" ? 1000 : 30_000);
  const [confirm, setConfirm] = useState(false);
  const [editing, setEditing] = useState(false);
  const t = tests[a.id];
  const testing = t?.status === "running" || t?.status === "queued";
  const left = remainingMs(a, now, fetchedAt);
  const state = accountState(a, now, fetchedAt, t);

  return (
    <li className={cn("px-3.5 py-2.5", !a.enabled && "opacity-60")}>
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex min-w-0 items-center gap-2">
            <p className="truncate text-[13px] font-medium">{a.label}</p>
            {a.base_url && a.base_url !== p.base_url && (
              <Badge tone="outline" className="max-w-[180px] truncate font-mono" title={a.base_url}>
                {a.base_url.replace(/^https?:\/\//, "")}
              </Badge>
            )}
          </div>
          <div className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-0.5">
            {state === "error" && a.enabled ? (
              <span className="inline-flex items-center gap-1.5 text-[12px] text-bad">
                <span className="size-2 rounded-full bg-bad" aria-hidden /> Error
              </span>
            ) : (
              <HealthPill health={a.health} remainingMs={left} />
            )}
            {a.health.latency_ms_ewma != null && a.enabled && (
              <span className="text-[11.5px] text-faint tabular">~{fmtMs(a.health.latency_ms_ewma)}</span>
            )}
            {a.enabled && <QuotaBadge health={a.health} />}
            <span className="text-[11.5px] text-faint tabular">
              {a.health.successes} ok · {a.health.failures} failed
            </span>
          </div>
        </div>
        <Button
          size="sm"
          variant="ghost"
          loading={testing}
          disabled={!a.enabled}
          onClick={async () => {
            const r = await runOne(a.id);
            if (r.status === "ok") toast({ tone: "success", title: `${a.label} works`, description: `${r.model} answered in ${fmtMs(r.latency_ms)}` });
            else if (r.status === "fail") toast({ tone: "error", title: `${a.label} failed`, description: r.error });
          }}
        >
          {!testing && <FlaskConical />} Test
        </Button>
        <Switch
          size="sm"
          checked={a.enabled}
          label={`${a.enabled ? "Disable" : "Enable"} ${a.label}`}
          disabled={patch.isPending}
          onChange={(v) =>
            patch.mutate({ id: a.id, enabled: v }, { onError: (e) => toast({ tone: "error", title: "Couldn’t update account", description: String(e) }) })
          }
        />
        <Button size="icon-sm" variant="ghost" aria-label={`Edit base URL of ${a.label}`} title="Base URL override" onClick={() => setEditing((v) => !v)}>
          <Pencil />
        </Button>
        <Button size="icon-sm" variant="ghost" aria-label={`Delete ${a.label}`} title="Delete" onClick={() => setConfirm(true)} className="hover:text-bad">
          <Trash2 />
        </Button>
      </div>
      {t?.status === "ok" && (
        <p className="mt-1.5 flex items-center gap-1.5 text-[11.5px] text-good tabular">
          <Check className="size-3.5" /> {t.model} answered in {fmtMs(t.latency_ms)}
        </p>
      )}
      {t?.status === "fail" && (
        <p className="mt-1.5 flex items-start gap-1.5 text-[11.5px] break-words text-bad">
          <X className="mt-px size-3.5 shrink-0" /> {t.error}
        </p>
      )}
      {!t && a.health.state === "cooldown" && a.health.last_error && left > 0 && (
        <p className="mt-1 truncate text-[11.5px] text-warn/90" title={a.health.last_error}>
          {a.health.last_error}
        </p>
      )}
      {editing && <BaseUrlEditor a={a} p={p} onDone={() => setEditing(false)} />}
      <ConfirmDialog
        open={confirm}
        onClose={() => setConfirm(false)}
        loading={remove.isPending}
        title={`Delete “${a.label}”?`}
        description={`The ${p.name} key is removed from your keychain. Profiles keep working with the remaining accounts.`}
        onConfirm={() =>
          remove.mutate(a.id, {
            onSuccess: () => {
              setConfirm(false);
              toast({ tone: "success", title: "Account deleted" });
            },
            onError: (e) => toast({ tone: "error", title: "Couldn’t delete", description: String(e) }),
          })
        }
      />
    </li>
  );
}

function BaseUrlEditor({ a, p, onDone }: { a: AccountView; p: ProviderView; onDone: () => void }) {
  const id = useId();
  const { patch } = useAccountMutations();
  const toast = useToast();
  const [url, setUrl] = useState(a.base_url ?? "");
  const [key, setKey] = useState("");
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => patch.reset(), []); // eslint-disable-line react-hooks/exhaustive-deps
  const needsKey = p.auth_kind !== "none";

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (url.trim() && !/^https?:\/\//.test(url.trim())) return setErr("Base URL must start with http:// or https://");
    setErr(null);
    patch.mutate(
      { id: a.id, base_url: url.trim(), api_key: key.trim() || undefined },
      {
        onSuccess: () => {
          toast({ tone: "success", title: "Base URL saved" });
          onDone();
        },
        onError: (e2) => setErr(e2 instanceof Error ? e2.message : String(e2)),
      },
    );
  };

  return (
    <form onSubmit={submit} className="mt-2.5 space-y-2.5 rounded-lg border border-line bg-surface-2/40 p-3">
      <Field label="Base URL override" htmlFor={`${id}-url`} hint={`Empty = provider default (${p.base_url}).`}>
        <Input id={`${id}-url`} value={url} onChange={(e) => setUrl(e.target.value)} placeholder={p.base_url} className="font-mono" spellCheck={false} autoFocus />
      </Field>
      {needsKey && (
        <Field label={<>API key <span className="font-normal text-faint">(required when the host changes)</span></>} htmlFor={`${id}-key`}>
          <KeyInput id={`${id}-key`} value={key} onChange={setKey} placeholder="Keep current key" />
        </Field>
      )}
      {err && (
        <p role="alert" className="text-[12px] text-bad">
          {err}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button size="sm" variant="ghost" onClick={onDone}>
          Cancel
        </Button>
        <Button size="sm" variant="primary" type="submit" loading={patch.isPending}>
          Save
        </Button>
      </div>
    </form>
  );
}
