import { useState, type ReactNode } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Check, ExternalLink, Eye, EyeOff, Globe, Link2, LockKeyhole, RefreshCw, ShieldOff, X } from "lucide-react";
import { api } from "@/lib/api";
import { useShare } from "@/lib/queries";
import type { ShareState } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, CopyButton, ErrorState, Segmented, Skeleton, Switch } from "@/components/ui/primitives";
import { ConfirmDialog, useToast } from "@/components/ui/overlay";

const CAN = ["Live request flow & recent requests (model, status, latency, tokens)", "Spend, savings & usage breakdowns", "Provider health (names, account labels, cooldowns)"];
const CANNOT = ["API keys, the proxy key or admin token", "Prompts, responses or upstream error text", "Any setting: viewers can't change anything"];

type Tunnel = "cloudflare" | "tailscale";

/** Settings card: turn the read-only viewer link on/off, copy, rotate, revoke. */
export function ShareSection() {
  const share = useShare();
  const qc = useQueryClient();
  const toast = useToast();
  const [confirm, setConfirm] = useState<"rotate" | "revoke" | null>(null);
  const [tunnel, setTunnel] = useState<Tunnel>("cloudflare");

  const set = (s: ShareState) => qc.setQueryData(["share"], s);
  const enable = useMutation({
    mutationFn: (rotate: boolean) => api.enableShare({ rotate }),
    onSuccess: (s, rotate) => {
      set(s);
      setConfirm(null);
      toast({
        tone: "success",
        title: rotate ? "New link created" : "Sharing is on",
        description: rotate ? "The old link stopped working." : "Copy the link below to open it on another device.",
      });
    },
    onError: (e) => toast({ tone: "error", title: "Couldn’t update sharing", description: e instanceof Error ? e.message : String(e) }),
  });
  const revoke = useMutation({
    mutationFn: api.revokeShare,
    onSuccess: (s) => {
      set(s);
      setConfirm(null);
      toast({ tone: "success", title: "Sharing is off", description: "Every shared link stopped working." });
    },
    onError: (e) => toast({ tone: "error", title: "Couldn’t revoke", description: e instanceof Error ? e.message : String(e) }),
  });

  const s = share.data;
  const on = !!s?.enabled;
  const busy = enable.isPending || revoke.isPending;

  return (
    <Card>
      <div className="flex items-start justify-between gap-4 border-b border-line px-5 py-3.5">
        <div>
          <h2 className="flex items-center gap-2 text-[13.5px] font-semibold">
            Share dashboard
            {on ? <Badge tone="good">On</Badge> : <Badge tone="outline">Off</Badge>}
          </h2>
          <p className="mt-0.5 text-[12.5px] text-faint">
            A read-only link to watch this hub from your phone or another computer.
          </p>
        </div>
        <Switch
          label="Share a read-only dashboard link"
          checked={on}
          disabled={!s || busy}
          onChange={(v) => (v ? enable.mutate(false) : setConfirm("revoke"))}
        />
      </div>

      {share.isLoading ? (
        <Skeleton className="m-5 h-24" />
      ) : share.isError ? (
        <ErrorState error={share.error} onRetry={() => share.refetch()} className="m-5" />
      ) : (
        s && (
          <div className="space-y-4 px-5 py-4">
            {on && s.token && (
              <>
                <LinkRows share={s} />
                <div className="flex flex-wrap gap-2">
                  <Button size="sm" variant="outline" onClick={() => setConfirm("rotate")} disabled={busy}>
                    <RefreshCw /> Rotate link
                  </Button>
                  <Button size="sm" variant="ghost" className="text-bad hover:text-bad" onClick={() => setConfirm("revoke")} disabled={busy}>
                    <ShieldOff /> Revoke
                  </Button>
                </div>
              </>
            )}

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <Scope title="Viewers can see" icon={<Eye className="text-accent" />} items={CAN} good />
              <Scope title="Viewers can never see or do" icon={<LockKeyhole className="text-good" />} items={CANNOT} />
            </div>

            <div className="rounded-xl border border-line bg-surface-2/40">
              <div className="flex flex-wrap items-center justify-between gap-3 px-4 pt-3">
                <p className="flex items-center gap-1.5 text-[12.5px] font-medium text-fg">
                  <Globe className="size-3.5 text-faint" aria-hidden /> Open it from another network
                </p>
                <Segmented
                  label="Tunnel"
                  value={tunnel}
                  onChange={setTunnel}
                  options={[
                    { value: "cloudflare", label: "Cloudflare" },
                    { value: "tailscale", label: "Tailscale" },
                  ]}
                />
              </div>
              <TunnelHelp tunnel={tunnel} />
            </div>

            {!s.ui_served && (
              <p className="rounded-lg border border-warn/30 bg-warn/8 px-3 py-2 text-[12px] text-fg">
                This hub doesn’t serve the web dashboard yet. Use a release build of the <code className="font-mono">9aihub</code> CLI, or
                set <code className="font-mono">NINEAIHUB_UI_DIR</code> to a built <code className="font-mono">apps/desktop/dist</code>.
              </p>
            )}
          </div>
        )
      )}

      <ConfirmDialog
        open={confirm === "rotate"}
        onClose={() => setConfirm(null)}
        onConfirm={() => enable.mutate(true)}
        loading={enable.isPending}
        title="Rotate the share link?"
        description="A new token is created. Anyone using the current link loses access immediately."
        confirmLabel="Rotate"
      />
      <ConfirmDialog
        open={confirm === "revoke"}
        onClose={() => setConfirm(null)}
        onConfirm={() => revoke.mutate()}
        loading={revoke.isPending}
        title="Stop sharing?"
        description="The viewer token is deleted and every shared link stops working. You can turn sharing on again later (with a new link)."
        confirmLabel="Revoke"
      />
    </Card>
  );
}

function LinkRows({ share }: { share: ShareState }) {
  const [reveal, setReveal] = useState(false);
  const rows = [
    ...share.links.map((l) => ({ label: "Remote", link: l })),
    ...(share.local_link ? [{ label: "This computer", link: share.local_link }] : []),
  ];
  const mask = (l: string) => (reveal || !share.token ? l : l.replace(share.token, `${share.token.slice(0, 15)}••••••••`));
  return (
    <div className="space-y-2">
      {rows.map((r) => (
        <div key={r.link} className="flex items-center gap-2 rounded-lg border border-line bg-bg/60 py-1 pr-1 pl-3">
          <Link2 className="size-3.5 shrink-0 text-faint" aria-hidden />
          <span className="w-[92px] shrink-0 text-[11.5px] text-faint">{r.label}</span>
          <code className="min-w-0 flex-1 truncate font-mono text-[12px] text-fg" title={reveal ? r.link : undefined}>
            {mask(r.link)}
          </code>
          <button
            type="button"
            onClick={() => setReveal((v) => !v)}
            aria-label={reveal ? "Hide token" : "Show token"}
            className="grid size-7 place-items-center rounded-md text-faint hover:bg-surface-2 hover:text-fg"
          >
            {reveal ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
          </button>
          <CopyButton value={r.link} label="Copy link" />
          <a
            href={r.link}
            target="_blank"
            rel="noreferrer noopener"
            aria-label="Open link"
            className="grid size-7 place-items-center rounded-md text-faint hover:bg-surface-2 hover:text-fg"
          >
            <ExternalLink className="size-3.5" />
          </a>
        </div>
      ))}
      <p className="text-[11.5px] text-faint">
        The token sits after <code className="font-mono">#</code>, so it never reaches server or tunnel logs. Treat the link like a
        password: anyone who has it can watch usage until you rotate or revoke it.
      </p>
    </div>
  );
}

function Scope({ title, icon, items, good }: { title: string; icon: ReactNode; items: string[]; good?: boolean }) {
  return (
    <div className="rounded-xl border border-line p-3.5">
      <p className="flex items-center gap-1.5 text-[12.5px] font-medium text-fg [&_svg]:size-3.5">
        {icon} {title}
      </p>
      <ul className="mt-2 space-y-1.5 text-[12px] text-muted">
        {items.map((t) => (
          <li key={t} className="flex gap-2">
            {good ? (
              <Check className="mt-0.5 size-3.5 shrink-0 text-accent" aria-hidden />
            ) : (
              <X className="mt-0.5 size-3.5 shrink-0 text-faint" aria-hidden />
            )}
            <span>{t}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

function Cmd({ cmd }: { cmd: string }) {
  return (
    <div className="flex items-center gap-2 rounded-lg border border-line bg-bg/70 py-1 pr-1 pl-3">
      <span className="text-faint select-none" aria-hidden>
        $
      </span>
      <code className="min-w-0 flex-1 truncate font-mono text-[12px] text-fg">{cmd}</code>
      <CopyButton value={cmd} label="Copy command" />
    </div>
  );
}

function TunnelHelp({ tunnel }: { tunnel: Tunnel }) {
  return (
    <div className={cn("space-y-2 px-4 pt-2.5 pb-3.5 text-[12px] text-muted")}>
      {tunnel === "cloudflare" ? (
        <>
          <p>
            A free quick tunnel gives you a public <span className="font-mono">https://….trycloudflare.com</span> address. Needs{" "}
            <span className="font-mono">cloudflared</span> installed; 9AIHub never downloads it.
          </p>
          <Cmd cmd="9aihub share --tunnel cloudflare" />
          <p className="text-faint">It prints the full viewer link and stops when you press Ctrl-C.</p>
        </>
      ) : (
        <>
          <p>Serve the hub over HTTPS to devices on your tailnet only (nothing is public).</p>
          <Cmd cmd="9aihub share --tunnel tailscale" />
          <p className="text-faint">
            It prints the exact <span className="font-mono">tailscale serve</span> command and your <span className="font-mono">*.ts.net</span>{" "}
            link.
          </p>
        </>
      )}
      <p className="text-faint">
        Only the dashboard and the read-only API answer through a tunnel. The admin API and the AI proxy refuse tunnelled requests.
      </p>
    </div>
  );
}
