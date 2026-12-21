import { useEffect, useId, useState, type FormEvent } from "react";
import { BookOpen, Eye, EyeOff, ExternalLink, FlaskConical, KeyRound, Plus, Server, Trash2 } from "lucide-react";
import { onAction, takePending } from "@/lib/actions";
import { useAccountMutations, useNow, useProviders } from "@/lib/queries";
import type { AccountView, ProviderView } from "@/lib/types";
import { fmtMs } from "@/lib/format";
import { cn } from "@/lib/utils";
import {
  Badge,
  Button,
  Card,
  EmptyState,
  ErrorState,
  Field,
  Input,
  PageHeader,
  Skeleton,
  Switch,
} from "@/components/ui/primitives";
import { ConfirmDialog, Dialog, useToast } from "@/components/ui/overlay";
import { HealthPill, ProviderAvatar, TierBadge } from "@/components/common";

const WIRE_LABEL: Record<string, string> = {
  "openai-chat": "OpenAI-compatible",
  "anthropic-messages": "Anthropic Messages",
  gemini: "Gemini",
};

export function ProvidersPage() {
  const providers = useProviders();
  const [addFor, setAddFor] = useState<string | null>(null);
  const [dialogOpen, setDialogOpen] = useState(false);
  // Track when data was fetched so cooldown countdowns tick locally.
  const fetchedAt = providers.dataUpdatedAt;

  useEffect(() => {
    const open = (provider?: string) => {
      setAddFor(provider ?? null);
      setDialogOpen(true);
    };
    const p = takePending("add-key");
    if (p && p.type === "add-key") open(p.provider);
    return onAction((a) => {
      if (a.type === "add-key") open(a.provider);
    });
  }, []);

  const list = providers.data ?? [];
  const configured = list.filter((p) => p.accounts.length > 0);
  const available = list.filter((p) => p.accounts.length === 0);

  return (
    <>
      <PageHeader
        title="Providers"
        description="API keys live in your OS keychain. Accounts rotate automatically and cool down on rate limits."
        actions={
          <Button
            variant="primary"
            onClick={() => {
              setAddFor(null);
              setDialogOpen(true);
            }}
          >
            <Plus /> Add key
          </Button>
        }
      />

      {providers.isLoading ? (
        <div className="grid grid-cols-1 gap-3 xl:grid-cols-2">
          {[0, 1, 2, 3].map((i) => (
            <Skeleton key={i} className="h-48 rounded-xl" />
          ))}
        </div>
      ) : providers.isError ? (
        <ErrorState error={providers.error} onRetry={() => providers.refetch()} />
      ) : list.length === 0 ? (
        <Card>
          <EmptyState icon={<Server />} title="No providers in the registry" description="Provider definitions ship with 9AIHub; check your installation." />
        </Card>
      ) : (
        <>
          {configured.length > 0 && (
            <div className="grid grid-cols-1 gap-3 xl:grid-cols-2">
              {configured.map((p) => (
                <ProviderCard
                  key={p.id}
                  provider={p}
                  fetchedAt={fetchedAt}
                  onAdd={() => {
                    setAddFor(p.id);
                    setDialogOpen(true);
                  }}
                />
              ))}
            </div>
          )}
          {available.length > 0 && (
            <>
              <h2 className="mt-8 mb-3 text-[13px] font-medium text-muted">
                {configured.length ? "Available providers" : "Pick a provider to get started"}
              </h2>
              <div className="grid grid-cols-1 gap-3 xl:grid-cols-2">
                {available.map((p) => (
                  <Card key={p.id} className="flex items-center gap-3 px-4 py-3.5">
                    <ProviderAvatar id={p.id} name={p.name} size="lg" />
                    <div className="min-w-0 flex-1">
                      <div className="flex min-w-0 items-center gap-2">
                        <p className="truncate text-[13.5px] font-medium">{p.name}</p>
                        <TierBadge tier={p.tier} />
                      </div>
                      <p className="truncate text-[12px] text-faint">
                        {p.open_catalog ? "Open catalog" : `${p.models.length} models`} · {WIRE_LABEL[p.wire] ?? p.wire}
                      </p>
                    </div>
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => {
                        setAddFor(p.id);
                        setDialogOpen(true);
                      }}
                    >
                      <Plus /> {p.auth_kind === "none" ? "Add" : "Add key"}
                    </Button>
                  </Card>
                ))}
              </div>
            </>
          )}
        </>
      )}

      <AddKeyDialog
        open={dialogOpen}
        onClose={() => setDialogOpen(false)}
        providers={list}
        initialProvider={addFor}
      />
    </>
  );
}

function ProviderCard({ provider: p, onAdd, fetchedAt }: { provider: ProviderView; onAdd: () => void; fetchedAt: number }) {
  const ok = p.accounts.filter((a) => a.health.state === "ok").length;
  return (
    <Card className="flex flex-col">
      <div className="flex items-start gap-3 px-5 pt-4 pb-3">
        <ProviderAvatar id={p.id} name={p.name} size="lg" />
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-[14px] font-semibold">{p.name}</h2>
            <TierBadge tier={p.tier} />
            <Badge tone="outline">{WIRE_LABEL[p.wire] ?? p.wire}</Badge>
          </div>
          <p className="mt-0.5 truncate font-mono text-[11.5px] text-faint" title={p.base_url}>
            {p.base_url}
          </p>
        </div>
        <div className="flex items-center gap-0.5">
          {p.docs && (
            <a href={p.docs} target="_blank" rel="noreferrer" className="grid size-7 place-items-center rounded-md text-faint hover:bg-surface-2 hover:text-fg" aria-label={`${p.name} docs`} title="Docs">
              <BookOpen className="size-4" />
            </a>
          )}
        </div>
      </div>
      <div className="flex items-center justify-between border-y border-line bg-surface-2/40 px-5 py-1.5 text-[11.5px] text-faint">
        <span>
          {p.accounts.length} {p.accounts.length === 1 ? "account" : "accounts"} · {ok} healthy
        </span>
        <span>{p.open_catalog ? `${p.models.length} featured · open catalog` : `${p.models.length} models`}</span>
      </div>
      <ul className="flex-1 divide-y divide-line/70">
        {p.accounts.map((a) => (
          <AccountRow key={a.id} account={a} provider={p} fetchedAt={fetchedAt} />
        ))}
      </ul>
      <div className="flex items-center justify-between border-t border-line px-3 py-2">
        <Button size="sm" variant="ghost" onClick={onAdd}>
          <Plus /> Add account
        </Button>
        {p.key_url && (
          <a href={p.key_url} target="_blank" rel="noreferrer" className="flex items-center gap-1 px-2 text-[12px] text-faint hover:text-fg">
            Get a key <ExternalLink className="size-3" />
          </a>
        )}
      </div>
    </Card>
  );
}

function AccountRow({ account: a, provider, fetchedAt }: { account: AccountView; provider: ProviderView; fetchedAt: number }) {
  const { patch, remove, test } = useAccountMutations();
  const toast = useToast();
  const now = useNow(a.health.state === "cooldown" ? 1000 : 60_000);
  const [confirm, setConfirm] = useState(false);
  const remaining = Math.max(0, a.health.cooldown_ms - (now - fetchedAt));
  const testing = test.isPending && test.variables === a.id;

  return (
    <li className={cn("flex items-center gap-3 px-5 py-2.5", !a.enabled && "opacity-60")}>
      <KeyRound className="size-3.5 shrink-0 text-faint" aria-hidden />
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <p className="truncate text-[13px] font-medium">{a.label}</p>
          {a.base_url && a.base_url !== provider.base_url && (
            <Badge tone="outline" className="max-w-[160px] truncate font-mono" title={a.base_url}>
              {a.base_url.replace(/^https?:\/\//, "")}
            </Badge>
          )}
        </div>
        <div className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-0.5 whitespace-nowrap">
          <HealthPill health={a.health} remainingMs={remaining} />
          {a.health.latency_ms_ewma != null && a.enabled && (
            <span className="text-[11.5px] text-faint tabular">~{fmtMs(a.health.latency_ms_ewma)}</span>
          )}
          <span className="text-[11.5px] text-faint tabular">
            {a.health.successes} ok · {a.health.failures} failed
          </span>
        </div>
        {a.health.state === "cooldown" && a.health.last_error && remaining > 0 && (
          <p className="mt-1 truncate text-[11.5px] text-warn/90" title={a.health.last_error}>
            {a.health.last_error}
          </p>
        )}
      </div>
      <Button
        size="sm"
        variant="ghost"
        loading={testing}
        disabled={!a.enabled}
        onClick={() =>
          test.mutate(a.id, {
            onSuccess: (r) =>
              r.ok
                ? toast({ tone: "success", title: `${a.label} works`, description: `${r.model} answered in ${fmtMs(r.latency_ms)}` })
                : toast({ tone: "error", title: `${a.label} failed`, description: r.error ?? "Unknown error" }),
            onError: (e) => toast({ tone: "error", title: "Test failed", description: String(e) }),
          })
        }
      >
        {!testing && <FlaskConical />} Test
      </Button>
      <Switch
        size="sm"
        checked={a.enabled}
        label={`${a.enabled ? "Disable" : "Enable"} ${a.label}`}
        disabled={patch.isPending}
        onChange={(v) =>
          patch.mutate(
            { id: a.id, enabled: v },
            { onError: (e) => toast({ tone: "error", title: "Couldn’t update account", description: String(e) }) },
          )
        }
      />
      <Button size="icon-sm" variant="ghost" aria-label={`Delete ${a.label}`} title="Delete" onClick={() => setConfirm(true)} className="hover:text-bad">
        <Trash2 />
      </Button>
      <ConfirmDialog
        open={confirm}
        onClose={() => setConfirm(false)}
        loading={remove.isPending}
        title={`Delete “${a.label}”?`}
        description={`The ${provider.name} key is removed from your keychain. Profiles keep working with the remaining accounts.`}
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

function AddKeyDialog({
  open,
  onClose,
  providers,
  initialProvider,
}: {
  open: boolean;
  onClose: () => void;
  providers: ProviderView[];
  initialProvider: string | null;
}) {
  const id = useId();
  const { add } = useAccountMutations();
  const toast = useToast();
  const [provider, setProvider] = useState("");
  const [label, setLabel] = useState("");
  const [key, setKey] = useState("");
  const [baseUrl, setBaseUrl] = useState("");
  const [show, setShow] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      const first = initialProvider ?? providers.find((p) => p.accounts.length === 0)?.id ?? providers[0]?.id ?? "";
      setProvider(first);
      setLabel("");
      setKey("");
      setBaseUrl("");
      setShow(false);
      setErr(null);
      add.reset();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, initialProvider]);

  const p = providers.find((x) => x.id === provider);
  const needsKey = p?.auth_kind !== "none";
  const defaultLabel = p ? (p.accounts.length ? `${p.name} #${p.accounts.length + 1}` : "Default") : "";

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!p) return;
    if (needsKey && !key.trim()) {
      setErr("Paste an API key");
      return;
    }
    if (baseUrl && !/^https?:\/\//.test(baseUrl)) {
      setErr("Base URL must start with http:// or https://");
      return;
    }
    setErr(null);
    add.mutate(
      { provider: p.id, label: label.trim() || defaultLabel, api_key: needsKey ? key.trim() : undefined, base_url: baseUrl.trim() || undefined },
      {
        onSuccess: (acc) => {
          toast({ tone: "success", title: `${p.name} added`, description: `“${acc.label}” is ready to route.` });
          onClose();
        },
      },
    );
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Add provider key"
      description="Stored in your OS keychain. Never written to logs or the database."
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" form={`${id}-form`} loading={add.isPending}>
            Save key
          </Button>
        </>
      }
    >
      <form id={`${id}-form`} onSubmit={submit} className="space-y-4">
        <Field label="Provider" htmlFor={`${id}-prov`}>
          <select
            id={`${id}-prov`}
            value={provider}
            onChange={(e) => setProvider(e.target.value)}
            className="h-8.5 w-full rounded-lg border border-line bg-bg/60 px-2.5 text-[13px] text-fg outline-none focus:border-accent focus:ring-3 focus:ring-accent/20"
          >
            {providers.map((x) => (
              <option key={x.id} value={x.id}>
                {x.name}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Label" htmlFor={`${id}-label`} hint="Helps you tell accounts apart, e.g. “Work” or “Personal”.">
          <Input id={`${id}-label`} value={label} onChange={(e) => setLabel(e.target.value)} placeholder={defaultLabel} autoComplete="off" />
        </Field>
        {needsKey && (
          <Field
            label={
              <span className="flex items-center justify-between">
                API key
                {p?.key_url && (
                  <a href={p.key_url} target="_blank" rel="noreferrer" className="flex items-center gap-1 text-[12px] font-normal text-accent hover:underline">
                    Get a {p.name} key <ExternalLink className="size-3" />
                  </a>
                )}
              </span>
            }
            htmlFor={`${id}-key`}
            error={err && err.includes("key") ? err : null}
          >
            <div className="relative">
              <Input
                id={`${id}-key`}
                type={show ? "text" : "password"}
                value={key}
                onChange={(e) => setKey(e.target.value)}
                placeholder="sk-…"
                autoComplete="off"
                spellCheck={false}
                className="pr-9 font-mono"
                aria-invalid={!!err && err.includes("key")}
                autoFocus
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
          </Field>
        )}
        <Field
          label={
            <>
              Base URL <span className="font-normal text-faint">(optional)</span>
            </>
          }
          htmlFor={`${id}-url`}
          hint="Override for proxies, Azure-style gateways or a remote Ollama."
          error={err && err.includes("URL") ? err : null}
        >
          <Input id={`${id}-url`} value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} placeholder={p?.base_url} className="font-mono" spellCheck={false} />
        </Field>
        {add.isError && (
          <p role="alert" className="rounded-lg border border-bad/30 bg-bad/6 px-3 py-2 text-[12.5px] text-bad">
            {add.error instanceof Error ? add.error.message : String(add.error)}
          </p>
        )}
      </form>
    </Dialog>
  );
}
