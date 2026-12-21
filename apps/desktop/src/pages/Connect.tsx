import { useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { Cable, Check, ChevronDown, Eye, EyeOff, FileCog, Plug, Unplug } from "lucide-react";
import { api } from "@/lib/api";
import { getConnection } from "@/lib/connection";
import { qk, useClients, useInvalidate, useStatus } from "@/lib/queries";
import type { ClientInfo } from "@/lib/types";
import { maskKey } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, CopyButton, EmptyState, ErrorState, PageHeader, Skeleton, StatusDot } from "@/components/ui/primitives";
import { useToast } from "@/components/ui/overlay";

const CLIENT_GLYPH: Record<string, { bg: string; ch: string }> = {
  "claude-code": { bg: "#d97757", ch: "✳" },
  codex: { bg: "#111827", ch: ">_" },
  cursor: { bg: "#27272a", ch: "⌖" },
  cline: { bg: "#2563eb", ch: "C" },
  opencode: { bg: "#3f3f46", ch: "{}" },
};

export function ConnectPage() {
  const clients = useClients();
  const status = useStatus();
  const conn = useQuery({ queryKey: ["connection"], queryFn: getConnection, staleTime: Infinity });

  return (
    <>
      <PageHeader title="Connect tools" description="Point your coding tools at 9AIHub. Auto-connect backs up the original config and can be undone." />

      <Card className="mb-6 overflow-hidden">
        <div className="grid grid-cols-1 divide-y divide-line md:grid-cols-3 md:divide-x md:divide-y-0">
          <EndpointField label="Anthropic base URL" hint="Claude Code" value={conn.data?.base_url} />
          <EndpointField label="OpenAI base URL" hint="Codex, Cline, OpenCode" value={conn.data ? `${conn.data.base_url}/v1` : undefined} />
          <KeyField value={conn.data?.api_key || status.data?.api_key} />
        </div>
        <div className="flex items-center gap-2 border-t border-line bg-surface-2/40 px-5 py-2 text-[12px] text-faint">
          Default model
          <code className="rounded bg-surface-2 px-1.5 py-0.5 font-mono text-[11.5px] text-fg">
            hub/{status.data?.default_profile ?? "balanced"}
          </code>
          <span>· or any</span>
          <code className="rounded bg-surface-2 px-1.5 py-0.5 font-mono text-[11.5px] text-fg">provider/model</code>
        </div>
      </Card>

      {clients.isLoading ? (
        <div className="grid grid-cols-1 gap-3 lg:grid-cols-2">
          {[0, 1, 2, 3].map((i) => (
            <Skeleton key={i} className="h-36 rounded-xl" />
          ))}
        </div>
      ) : clients.isError ? (
        <ErrorState error={clients.error} onRetry={() => clients.refetch()} />
      ) : clients.data!.length === 0 ? (
        <Card>
          <EmptyState icon={<Cable />} title="No supported tools found" />
        </Card>
      ) : (
        <div className="grid grid-cols-1 items-start gap-3 lg:grid-cols-2">
          {[...clients.data!]
            .sort((a, b) => Number(b.connected) - Number(a.connected) || Number(b.detected) - Number(a.detected))
            .map((c) => (
              <ClientCard key={c.id} client={c} />
            ))}
        </div>
      )}
    </>
  );
}

function EndpointField({ label, hint, value }: { label: string; hint: string; value?: string }) {
  return (
    <div className="px-5 py-4">
      <p className="text-[12px] text-faint">{label}</p>
      <div className="mt-1 flex items-center gap-2">
        {value ? <code className="min-w-0 flex-1 truncate font-mono text-[13px] text-fg">{value}</code> : <Skeleton className="h-5 flex-1" />}
        {value && <CopyButton value={value} label={`Copy ${label}`} />}
      </div>
      <p className="mt-0.5 text-[11.5px] text-faint">{hint}</p>
    </div>
  );
}

function KeyField({ value }: { value?: string }) {
  const [show, setShow] = useState(false);
  return (
    <div className="px-5 py-4">
      <p className="text-[12px] text-faint">API key for your tools</p>
      <div className="mt-1 flex items-center gap-1">
        {value ? (
          <code className="min-w-0 flex-1 truncate font-mono text-[13px] text-fg" aria-label={show ? "API key" : "API key (hidden)"}>
            {show ? value : maskKey(value)}
          </code>
        ) : (
          <Skeleton className="h-5 flex-1" />
        )}
        {value && (
          <>
            <Button size="icon-sm" variant="ghost" onClick={() => setShow((s) => !s)} aria-label={show ? "Hide API key" : "Reveal API key"} title={show ? "Hide" : "Reveal"}>
              {show ? <EyeOff /> : <Eye />}
            </Button>
            <CopyButton value={value} label="Copy API key" />
          </>
        )}
      </div>
      <p className="mt-0.5 text-[11.5px] text-faint">Works on /v1 only. The dashboard uses a separate admin token that never leaves this computer.</p>
    </div>
  );
}

function ClientCard({ client: c }: { client: ClientInfo }) {
  const inv = useInvalidate();
  const toast = useToast();
  const [open, setOpen] = useState(false);
  const glyph = CLIENT_GLYPH[c.id] ?? { bg: "#3f3f46", ch: c.name.charAt(0) };

  const mut = useMutation({
    mutationFn: (connect: boolean) => (connect ? api.connectClient(c.id) : api.disconnectClient(c.id)),
    onSuccess: (r, connect) => {
      void inv(qk.clients);
      toast({
        tone: "success",
        title: connect ? `${c.name} connected` : `${c.name} disconnected`,
        description: [r.message, r.backups.length ? `Backup: ${r.backups.join(", ")}` : ""].filter(Boolean).join(" "),
      });
    },
    onError: (e) => toast({ tone: "error", title: `Couldn’t update ${c.name}`, description: e instanceof Error ? e.message : String(e) }),
  });

  const auto = c.mode === "auto";
  return (
    <Card className={cn("flex flex-col", c.connected && "border-good/30")}>
      <div className="flex items-start gap-3 px-5 pt-4 pb-4">
        <span
          aria-hidden
          className="grid size-10 shrink-0 place-items-center rounded-xl font-mono text-[14px] font-semibold text-white shadow-[inset_0_0_0_1px_rgb(255_255_255/0.08)]"
          style={{ background: glyph.bg }}
        >
          {glyph.ch}
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-[14px] font-semibold">{c.name}</h2>
            {c.connected ? (
              <Badge tone="good">
                <StatusDot state="ok" className="size-1.5 [&>span]:size-1.5" /> Connected
              </Badge>
            ) : c.detected ? (
              <Badge tone="neutral">Detected</Badge>
            ) : (
              <Badge tone="outline">Not found</Badge>
            )}
            <Badge tone="outline">{auto ? "One-click" : "Manual setup"}</Badge>
          </div>
          {c.config_path ? (
            <p className="mt-1 flex items-center gap-1.5 truncate font-mono text-[11.5px] text-faint">
              <FileCog className="size-3 shrink-0" aria-hidden /> {c.config_path}
            </p>
          ) : (
            <p className="mt-1 text-[12px] text-faint">Configured from the app’s settings UI.</p>
          )}
        </div>
        {auto ? (
          c.connected ? (
            <Button size="sm" variant="outline" loading={mut.isPending} onClick={() => mut.mutate(false)}>
              {!mut.isPending && <Unplug />} Disconnect
            </Button>
          ) : (
            <Button size="sm" variant={c.detected ? "primary" : "outline"} loading={mut.isPending} onClick={() => mut.mutate(true)}>
              {!mut.isPending && <Plug />} Connect
            </Button>
          )
        ) : (
          c.connected && (
            <span className="flex items-center gap-1 text-[12px] text-good">
              <Check className="size-3.5" /> Set up
            </span>
          )
        )}
      </div>
      <div className="mt-auto border-t border-line">
        <button
          onClick={() => setOpen((o) => !o)}
          aria-expanded={open}
          className="flex w-full items-center justify-between px-5 py-2.5 text-[12.5px] text-muted hover:text-fg"
        >
          {auto ? "Manual instructions" : "Setup instructions"}
          <ChevronDown className={cn("size-3.5 transition-transform", open && "rotate-180")} aria-hidden />
        </button>
        {open && (
          <div className="relative px-5 pb-4">
            <pre className="overflow-x-auto rounded-lg border border-line bg-bg/70 p-3 pr-10 font-mono text-[11.5px] leading-relaxed whitespace-pre-wrap text-muted">
              {c.instructions}
            </pre>
            <CopyButton value={c.instructions} label="Copy instructions" className="absolute top-1.5 right-6.5" />
          </div>
        )}
      </div>
    </Card>
  );
}
