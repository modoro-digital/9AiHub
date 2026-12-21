import { useEffect, useMemo, useState, type ReactNode } from "react";
import { keepPreviousData, useMutation, useQuery } from "@tanstack/react-query";
import {
  ArrowLeft,
  ArrowUpRight,
  Check,
  ChevronDown,
  Eye,
  EyeOff,
  FileCog,
  Info,
  Plug,
  RotateCcw,
  Sparkles,
  Unplug,
  X,
} from "lucide-react";
import { api } from "@/lib/api";
import { getConnection } from "@/lib/connection";
import { maskKey } from "@/lib/format";
import { qk, useClientDetails, useInvalidate, useProfiles, useStatus } from "@/lib/queries";
import type { ClientDetails, ModelSlot } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Button, Card, CardHeader, CopyButton, ErrorState, Skeleton } from "@/components/ui/primitives";
import { useToast } from "@/components/ui/overlay";
import { ModelPicker } from "@/components/chat/ModelPicker";
import { useCatalog, type Catalog } from "@/components/chat/catalog";
import { ClientLogo } from "./ClientLogo";
import { StatusPill } from "./StatusPill";
import { TestPanel } from "./TestPanel";
import { clientStatus } from "./status";

type Draft = Record<string, string>;

const clean = (d: Draft): Draft => Object.fromEntries(Object.entries(d).filter(([, v]) => v.trim()));
const sameDraft = (a: Draft, b: Draft) => {
  const x = clean(a);
  const y = clean(b);
  const k = Object.keys(x);
  return k.length === Object.keys(y).length && k.every((key) => x[key] === y[key]);
};

/** Tier → routing profile suggestions (used only when those profiles exist). */
const SUGGEST: Record<string, string[]> = {
  opus: ["best"],
  sonnet: ["balanced"],
  haiku: ["fast", "cheap", "free"],
  subagent: ["balanced"],
  small_model: ["fast", "cheap", "free"],
  fast: ["fast", "cheap", "free"],
  strong: ["best"],
};

export function ClientDetail({ id, onBack }: { id: string; onBack: () => void }) {
  const q = useClientDetails(id);
  if (q.isError)
    return (
      <>
        <BackLink onBack={onBack} />
        <ErrorState error={q.error} onRetry={() => q.refetch()} />
      </>
    );
  if (!q.data)
    return (
      <>
        <BackLink onBack={onBack} />
        <Skeleton className="mb-6 h-16 rounded-xl" />
        <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_340px]">
          <Skeleton className="h-80 rounded-xl" />
          <Skeleton className="h-64 rounded-xl" />
        </div>
      </>
    );
  return <Loaded key={id} d={q.data} onBack={onBack} />;
}

function BackLink({ onBack }: { onBack: () => void }) {
  return (
    <button
      type="button"
      onClick={onBack}
      className="mb-4 -ml-1 inline-flex items-center gap-1.5 rounded-md px-1 py-0.5 text-[12.5px] text-muted hover:text-fg"
    >
      <ArrowLeft className="size-3.5" aria-hidden /> All tools
    </button>
  );
}

function Loaded({ d, onBack }: { d: ClientDetails; onBack: () => void }) {
  const inv = useInvalidate();
  const toast = useToast();
  const catalog = useCatalog();
  const profiles = useProfiles();
  const fallbackModel = `hub/${profiles.data?.default_profile ?? "balanced"}`;
  const auto = d.mode === "auto";
  const status = clientStatus(d);
  const applied = d.model_overrides;
  const [draft, setDraft] = useState<Draft>(applied);
  // Re-sync when the server's applied mapping changes (after Apply / Disconnect).
  const appliedKey = JSON.stringify(applied);
  useEffect(() => setDraft(JSON.parse(appliedKey) as Draft), [appliedKey]);
  const dirty = !sameDraft(draft, applied);

  const done = (title: string, r: { message: string; backups: string[] }) => {
    void inv(qk.clients);
    toast({
      tone: "success",
      title,
      description: [r.message, r.backups.length ? `Backup: ${r.backups.join(", ")}` : ""].filter(Boolean).join(" "),
    });
  };
  const fail = (e: unknown) =>
    toast({ tone: "error", title: `Couldn’t update ${d.name}`, description: e instanceof Error ? e.message : String(e) });
  const connect = useMutation({
    mutationFn: () => api.connectClient(d.id, { model_overrides: clean(draft) }),
    onSuccess: (r) => done(d.connected ? `${d.name} updated` : `${d.name} connected`, r),
    onError: fail,
  });
  const disconnect = useMutation({
    mutationFn: () => api.disconnectClient(d.id),
    onSuccess: (r) => done(`${d.name} disconnected`, r),
    onError: fail,
  });

  const preview = useQuery({
    queryKey: ["client-preview", d.id, clean(draft)],
    queryFn: () => api.previewClient(d.id, { model_overrides: clean(draft) }),
    placeholderData: keepPreviousData,
    staleTime: 30_000,
  });
  const snippet = preview.data?.instructions ?? d.instructions;

  // Models a test should exercise: every mapped model, else the effective default.
  const testModels = useMemo(() => {
    const set = new Set<string>();
    for (const s of d.slots) {
      const v = draft[s.key]?.trim() || s.default;
      if (v) set.add(v);
    }
    if (!set.size) set.add(fallbackModel);
    return [...set];
  }, [d.slots, draft, fallbackModel]);

  const suggest = () => {
    const next: Draft = { ...draft };
    for (const s of d.slots) {
      const hit = (SUGGEST[s.key] ?? []).map((p) => `hub/${p}`).find((m) => catalog.get(m));
      if (hit && !next[s.key]) next[s.key] = hit;
    }
    setDraft(next);
  };

  return (
    <>
      <BackLink onBack={onBack} />
      {/* Header */}
      <div className="mb-6 flex flex-wrap items-start gap-4">
        <ClientLogo id={d.id} name={d.name} size={52} />
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2.5">
            <h1 className="text-[21px] font-semibold tracking-[-0.015em] text-fg">{d.name}</h1>
            <StatusPill status={status} />
          </div>
          <p className="mt-1 max-w-[640px] text-[13px] text-muted">{d.description}</p>
        </div>
        <div className="flex items-center gap-2 pt-1">
          {d.docs_url && (
            <a
              href={d.docs_url}
              target="_blank"
              rel="noreferrer"
              className="inline-flex h-8.5 items-center gap-1 rounded-lg px-2.5 text-[12.5px] text-muted hover:bg-surface-2 hover:text-fg"
            >
              Docs <ArrowUpRight className="size-3.5" aria-hidden />
            </a>
          )}
          {auto && d.connected && (
            <Button variant="outline" onClick={() => disconnect.mutate()} loading={disconnect.isPending}>
              {!disconnect.isPending && <Unplug />} Disconnect
            </Button>
          )}
          {auto && d.connected && !dirty && (
            <span className="inline-flex h-8.5 items-center gap-1.5 rounded-lg border border-good/25 bg-good/8 px-3 text-[13px] font-medium text-good">
              <Check className="size-4" aria-hidden /> Applied
            </span>
          )}
          {auto && (!d.connected || dirty) && (
            <Button variant="primary" onClick={() => connect.mutate()} loading={connect.isPending}>
              {!connect.isPending && <Plug />} {d.connected ? "Apply changes" : "Connect"}
            </Button>
          )}
          {!auto && <CopyAction value={snippet} />}
        </div>
      </div>

      <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1fr)_340px]">
        <div className="flex min-w-0 flex-col gap-4">
          {d.slots.length > 0 && (
            <MappingCard
              d={d}
              catalog={catalog}
              draft={draft}
              setDraft={setDraft}
              dirty={dirty}
              onSuggest={suggest}
              onReset={() => setDraft(applied)}
            />
          )}
          <SnippetCard auto={auto} snippet={snippet} pending={preview.isFetching} unsaved={dirty} configPath={d.config_path} />
        </div>
        <div className="flex flex-col gap-4">
          <ConnectionCard d={d} />
          <TestPanel models={testModels} />
        </div>
      </div>
    </>
  );
}

function CopyAction({ value }: { value: string }) {
  return (
    <span className="inline-flex h-8.5 items-center gap-1 rounded-lg border border-line bg-surface-2 pr-1 pl-3 text-[13px] text-fg">
      Copy setup
      <CopyButton value={value} label="Copy setup instructions" />
    </span>
  );
}

// ------------------------------------------------------------- mapping ----

function MappingCard({
  d,
  catalog,
  draft,
  setDraft,
  dirty,
  onSuggest,
  onReset,
}: {
  d: ClientDetails;
  catalog: Catalog;
  draft: Draft;
  setDraft: (d: Draft) => void;
  dirty: boolean;
  onSuggest: () => void;
  onReset: () => void;
}) {
  const [open, setOpen] = useState<string | null>(null);
  const isClaude = d.id === "claude-code";
  return (
    <Card>
      <CardHeader
        title="Model mapping"
        description={
          isClaude
            ? "Send each Claude Code tier to any 9AIHub profile or model. Unmapped tiers keep Claude’s own names; 9AIHub routes those via your default profile."
            : "Choose which 9AIHub profile or model the tool uses for each setting."
        }
        actions={
          <Button size="sm" variant="ghost" onClick={onSuggest} title="Fill empty rows with matching routing profiles">
            <Sparkles /> Suggest
          </Button>
        }
      />
      <div className="mt-3 border-t border-line">
        {d.slots.map((s) => (
          <MappingRow
            key={s.key}
            slot={s}
            catalog={catalog}
            value={draft[s.key] ?? null}
            applied={d.model_overrides[s.key] ?? null}
            open={open === s.key}
            onOpenChange={(o) => setOpen(o ? s.key : null)}
            onChange={(v) => setDraft({ ...draft, [s.key]: v ?? "" })}
          />
        ))}
      </div>
      <div className="flex items-center justify-between gap-3 border-t border-line bg-surface-2/30 px-5 py-2.5 text-[12px]">
        <span className="flex min-w-0 items-center gap-1.5 text-faint">
          <Info className="size-3.5 shrink-0" aria-hidden />
          <span className="truncate">
            {dirty
              ? d.connected
                ? "Unsaved changes. Apply to write them; disconnect restores your previous values."
                : "Connect to write this mapping. Disconnect restores your previous values."
              : d.connected
                ? "This mapping is applied. Restart running sessions to pick up changes."
                : "Not connected yet."}
          </span>
        </span>
        {dirty && d.connected && (
          <Button size="sm" variant="ghost" onClick={onReset}>
            <RotateCcw /> Revert
          </Button>
        )}
      </div>
    </Card>
  );
}

function MappingRow({
  slot: s,
  catalog,
  value,
  applied,
  open,
  onOpenChange,
  onChange,
}: {
  slot: ModelSlot;
  catalog: Catalog;
  value: string | null;
  applied: string | null;
  open: boolean;
  onOpenChange: (o: boolean) => void;
  onChange: (v: string | null) => void;
}) {
  const set = !!value?.trim();
  const changed = (value?.trim() || null) !== applied;
  // A value in the tool's config that 9AIHub did not write (it is backed up and restored).
  const foreign = s.value && !s.managed ? s.value : null;
  return (
    <div className={cn("grid grid-cols-[200px_minmax(0,1fr)_28px] items-center gap-4 px-5 py-3", "border-b border-line last:border-b-0")}>
      <div className="min-w-0">
        <div className="flex items-center gap-1.5">
          <span className="text-[13px] font-medium text-fg">{s.label}</span>
          {changed && <span className="size-1.5 rounded-full bg-accent" title="Changed" aria-label="Changed" />}
        </div>
        <code className="mt-0.5 block truncate font-mono text-[10.5px] text-faint" title={s.setting}>
          {s.setting.replace(/^env\./, "")}
        </code>
      </div>
      <div className="min-w-0">
        <ModelPicker
          catalog={catalog}
          value={set ? value : null}
          onChange={(v) => onChange(v)}
          open={open}
          onOpenChange={onOpenChange}
          align="right"
          ariaLabel={`${s.label} model`}
          placeholder={s.default ? `Default · ${s.default}` : "Tool default"}
          triggerClassName="h-9 w-full max-w-none rounded-lg border-line bg-bg/50 hover:border-line-strong hover:bg-bg/70"
        />
        <p className="mt-1 truncate text-[11.5px] text-faint">
          {foreign ? (
            <>
              Currently <span className="font-mono text-muted">{foreign}</span> (set outside 9AIHub)
            </>
          ) : (
            s.description
          )}
        </p>
      </div>
      <div className="self-start pt-1">
        {set && (
          <Button size="icon-sm" variant="ghost" onClick={() => onChange(null)} aria-label={`Clear ${s.label}`} title="Use the default">
            <X />
          </Button>
        )}
      </div>
    </div>
  );
}

// ---------------------------------------------------------- side cards ----

function ConnectionCard({ d }: { d: ClientDetails }) {
  const status = useStatus();
  const conn = useQuery({ queryKey: ["connection"], queryFn: getConnection, staleTime: Infinity });
  const key = conn.data?.api_key || status.data?.api_key || "";
  const [show, setShow] = useState(false);
  return (
    <Card>
      <CardHeader title="Connection" />
      <dl className="mt-2 px-5 pb-4 text-[12.5px]">
        <Row label={d.protocol === "anthropic" ? "Anthropic base URL" : "OpenAI base URL"}>
          <code className="min-w-0 flex-1 truncate font-mono text-[12px] text-fg">{d.endpoint}</code>
          <CopyButton value={d.endpoint} label="Copy base URL" />
        </Row>
        <Row label="API key">
          {key ? (
            <>
              <code className="min-w-0 flex-1 truncate font-mono text-[12px] text-fg">{show ? key : maskKey(key)}</code>
              <Button
                size="icon-sm"
                variant="ghost"
                onClick={() => setShow((v) => !v)}
                aria-label={show ? "Hide API key" : "Reveal API key"}
                title={show ? "Hide" : "Reveal"}
              >
                {show ? <EyeOff /> : <Eye />}
              </Button>
              <CopyButton value={key} label="Copy API key" />
            </>
          ) : (
            <Skeleton className="h-5 flex-1" />
          )}
        </Row>
        <Row label="Protocol">
          <span className="text-fg">{d.protocol === "anthropic" ? "Anthropic Messages" : "OpenAI Chat Completions"}</span>
        </Row>
        {d.config_path && (
          <Row label={d.mode === "auto" ? "Writes to" : "Config file"}>
            <span className="flex min-w-0 items-center gap-1.5 text-muted">
              <FileCog className="size-3.5 shrink-0" aria-hidden />
              <code className="truncate font-mono text-[11.5px]" title={d.config_path}>
                {d.config_path}
              </code>
            </span>
          </Row>
        )}
      </dl>
      {d.mode === "auto" && (
        <p className="border-t border-line px-5 py-2.5 text-[11.5px] leading-relaxed text-faint">
          The original file is backed up once to <code className="font-mono">.9aihub.bak</code>; only 9AIHub’s keys change.
        </p>
      )}
    </Card>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="py-1.5">
      <dt className="text-[11.5px] text-faint">{label}</dt>
      <dd className="mt-0.5 flex min-h-7 items-center gap-1">{children}</dd>
    </div>
  );
}

function SnippetCard({
  auto,
  snippet,
  pending,
  unsaved,
  configPath,
}: {
  auto: boolean;
  snippet: string;
  pending: boolean;
  unsaved: boolean;
  configPath: string | null;
}) {
  const [open, setOpen] = useState(!auto);
  return (
    <Card className="overflow-hidden">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        className="flex w-full items-center justify-between gap-3 px-5 py-3.5 text-left"
      >
        <span>
          <span className="block text-[13px] font-medium text-fg">{auto ? "Manual config" : "Setup"}</span>
          <span className="mt-0.5 block text-[12.5px] text-faint">
            {auto
              ? `The exact values${unsaved ? " for this mapping" : ""}, if you prefer to edit ${configPath ?? "the file"} yourself.`
              : "This tool keeps its settings where 9AIHub can’t write them. Paste these values:"}
          </span>
        </span>
        <ChevronDown className={cn("size-4 shrink-0 text-faint transition-transform", open && "rotate-180")} aria-hidden />
      </button>
      {open && (
        <div className="relative border-t border-line bg-bg/50">
          <pre
            className={cn(
              "max-h-[420px] overflow-auto px-5 py-4 pr-12 font-mono text-[11.5px] leading-relaxed whitespace-pre-wrap text-muted transition-opacity",
              pending && "opacity-60",
            )}
          >
            {snippet}
          </pre>
          <CopyButton value={snippet} label="Copy config" className="absolute top-2 right-3" />
        </div>
      )}
    </Card>
  );
}
