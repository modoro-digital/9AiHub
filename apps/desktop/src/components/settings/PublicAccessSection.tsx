// Settings › Public access (ADR-008): reach this hub from anywhere on your own
// domain through a Cloudflare Tunnel. Off by default. Nothing on the public
// host name works without signing in or a hub key.
import { useEffect, useMemo, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, ExternalLink, Globe, KeyRound, Power, Shield, Trash2, Zap } from "lucide-react";
import { api } from "@/lib/api";
import { qk, usePublic } from "@/lib/queries";
import type { OwnerInput, PublicState, Zone } from "@/lib/types";
import { fmtRelative } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, CopyButton, ErrorState, Field, Input, Skeleton, StatusDot, Switch } from "@/components/ui/primitives";
import { ConfirmDialog, useToast } from "@/components/ui/overlay";

const errMsg = (e: unknown) => (e instanceof Error ? e.message : String(e));
const TOKEN_URL = "https://dash.cloudflare.com/profile/api-tokens";
const SUB_RE = /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/;

const select =
  "h-8.5 w-full rounded-lg border border-line bg-bg/60 px-2.5 text-[13px] text-fg outline-none focus:border-accent disabled:opacity-50";

function stateDot(p: PublicState) {
  const s = p.tunnel.state;
  return s === "running" ? "ok" : s === "starting" ? "cooldown" : s === "stopped" ? "idle" : "error";
}

export function PublicAccessSection() {
  const pub = usePublic();
  const qc = useQueryClient();
  const toast = useToast();
  const [confirm, setConfirm] = useState<"teardown" | "token" | null>(null);
  const [editing, setEditing] = useState(false);

  const set = (p: PublicState) => {
    qc.setQueryData(qk.public, p);
    void qc.invalidateQueries({ queryKey: qk.users });
  };
  const fail = (title: string) => (e: unknown) => toast({ tone: "error", title, description: errMsg(e) });

  const stop = useMutation({
    mutationFn: (teardown: boolean) => api.publicStop(teardown),
    onSuccess: (p, teardown) => {
      set(p);
      setConfirm(null);
      const errs = p.teardown_errors ?? [];
      toast({
        tone: errs.length ? "error" : "success",
        title: teardown ? "Public access removed" : "Public access is off",
        description: errs.length ? errs.join("; ") : teardown ? "The tunnel and DNS record were deleted." : "The public host name stopped working.",
      });
    },
    onError: fail("Couldn’t stop public access"),
  });
  const start = useMutation({ mutationFn: api.publicStart, onSuccess: set, onError: fail("Couldn’t start public access") });
  const ownerKey = useMutation({
    mutationFn: (v: boolean) => api.patchPublic({ allow_owner_key: v }),
    onSuccess: set,
    onError: fail("Couldn’t change the setting"),
  });
  const forget = useMutation({
    mutationFn: api.deleteCloudflareToken,
    onSuccess: (p) => {
      set(p);
      setConfirm(null);
      toast({ tone: "success", title: "Cloudflare token removed", description: "The running tunnel keeps working until you stop it." });
    },
    onError: fail("Couldn’t remove the token"),
  });

  const p = pub.data;
  const on = !!p?.enabled;
  const host = p?.hostname ?? p?.quick_hosts[0] ?? null;
  const url = p?.tunnel.url ?? (host ? `https://${host}` : null);

  return (
    <Card id="public-access" className="scroll-mt-6">
      <div className="flex items-start justify-between gap-4 border-b border-line px-5 py-3.5">
        <div>
          <h2 className="flex items-center gap-2 text-[13.5px] font-semibold">
            <Globe className="size-4 text-accent" aria-hidden /> Public access
            {on ? <Badge tone={p?.tunnel.state === "running" ? "good" : "warn"}>On</Badge> : <Badge tone="outline">Off</Badge>}
          </h2>
          <p className="mt-0.5 text-[12.5px] text-faint">
            Use this hub from anywhere at your own domain, through a Cloudflare Tunnel. Everyone must sign in or use a hub key.
          </p>
        </div>
        {on && (
          <Button size="sm" variant="outline" loading={stop.isPending && !confirm} onClick={() => stop.mutate(false)} className="hover:border-bad/50 hover:text-bad">
            <Power /> Stop
          </Button>
        )}
      </div>

      {pub.isLoading ? (
        <Skeleton className="m-5 h-40" />
      ) : pub.isError ? (
        <ErrorState error={pub.error} onRetry={() => pub.refetch()} className="m-5" />
      ) : (
        p && (
          <div className="space-y-4 px-5 py-4">
            {!p.cloudflared && (
              <div className="rounded-lg border border-warn/30 bg-warn/8 px-3 py-2.5 text-[12.5px]">
                <p className="flex items-center gap-1.5 font-medium text-fg">
                  <AlertTriangle className="size-4 text-warn" aria-hidden /> cloudflared is not installed
                </p>
                <p className="mt-1 text-muted">9AIHub runs Cloudflare’s connector but never downloads it. Install it, then start again:</p>
                <pre className="mt-1.5 overflow-x-auto font-mono text-[11.5px] text-muted">
                  {"macOS    brew install cloudflared\nWindows  winget install --id Cloudflare.cloudflared\nLinux    see developers.cloudflare.com › Tunnel › Downloads"}
                </pre>
              </div>
            )}

            {(on || p.hostname) && (
              <div className="rounded-lg border border-line bg-surface-2/40 px-3.5 py-3">
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
                  <StatusDot state={stateDot(p)} pulse={p.tunnel.state === "running"} />
                  <span className="text-[13px] font-medium">
                    {on ? (p.tunnel.state === "running" ? "Online" : p.tunnel.state === "starting" ? "Connecting…" : "Tunnel problem") : "Stopped"}
                  </span>
                  {url && (
                    <a href={url} target="_blank" rel="noreferrer" className="flex items-center gap-1 font-mono text-[12.5px] text-accent hover:underline">
                      {url.replace(/^https:\/\//, "")} <ExternalLink className="size-3" aria-hidden />
                    </a>
                  )}
                  {url && <CopyButton value={url} label="Copy URL" />}
                  <span className="ml-auto text-[11.5px] text-faint">
                    {p.mode === "quick" ? "Quick tunnel" : p.zone_name ? `Zone ${p.zone_name}` : ""}
                    {on && p.tunnel.since_ms ? ` · since ${fmtRelative(p.tunnel.since_ms)}` : ""}
                  </span>
                </div>
                {p.tunnel.message && p.tunnel.state !== "running" && (
                  <pre className="mt-2 font-mono text-[11.5px] whitespace-pre-wrap text-muted">{p.tunnel.message}</pre>
                )}
                <div className="mt-3 flex flex-wrap gap-2">
                  {!on && (
                    <Button size="sm" variant="primary" loading={start.isPending} onClick={() => start.mutate()}>
                      <Power /> Start again
                    </Button>
                  )}
                  {p.mode === "named" && p.hostname && (
                    <Button size="sm" variant="ghost" onClick={() => setEditing((e) => !e)}>
                      Change domain
                    </Button>
                  )}
                  {p.tunnel_id && (
                    <Button size="sm" variant="ghost" className="text-bad hover:text-bad" onClick={() => setConfirm("teardown")}>
                      <Trash2 /> Stop & delete tunnel
                    </Button>
                  )}
                </div>
              </div>
            )}

            {(!p.hostname || editing) && !(on && p.mode === "quick") && <SetupForm
                p={p}
                onDone={(np) => {
                  set(np);
                  setEditing(false);
                }}
              />}

            <div className="flex flex-wrap items-start justify-between gap-3 border-t border-line pt-3">
              <div className="min-w-0 max-w-[560px]">
                <p className="text-[12.5px] font-medium">Accept the owner’s local proxy key on the public host</p>
                <p className="text-[12px] text-faint">Off: only hub keys (sk-hub-u-…) work there, each with its own limits. Your local proxy key keeps working on this computer either way.</p>
              </div>
              <Switch
                label="Accept the owner's proxy key on the public host name"
                checked={p.allow_owner_key}
                disabled={ownerKey.isPending}
                onChange={(v) => ownerKey.mutate(v)}
              />
            </div>

            <div className="grid gap-2 text-[12px] text-faint sm:grid-cols-2">
              <p className="flex gap-1.5">
                <Shield className="mt-0.5 size-3.5 shrink-0 text-good" aria-hidden />
                <span>
                  Nothing is anonymous on the public host: the dashboard needs an account (owner with 2FA recommended), the API needs a
                  hub key. View-only links work on your local network only.
                </span>
              </p>
              <p className="flex gap-1.5">
                <KeyRound className="mt-0.5 size-3.5 shrink-0 text-accent" aria-hidden />
                <span>
                  {p.has_api_token ? "A Cloudflare API token is saved in the system keychain." : "No Cloudflare API token saved."}{" "}
                  Optional: add a Cloudflare Access policy in front of the host name for one more sign-in.{" "}
                  {p.has_api_token && (
                    <button className="text-bad underline-offset-2 hover:underline" onClick={() => setConfirm("token")}>
                      Remove token
                    </button>
                  )}
                </span>
              </p>
            </div>
          </div>
        )
      )}

      <ConfirmDialog
        open={confirm === "teardown"}
        onClose={() => setConfirm(null)}
        onConfirm={() => stop.mutate(true)}
        loading={stop.isPending}
        title="Stop and delete the tunnel?"
        description={`Stops public access and deletes the Cloudflare tunnel and the DNS record for ${p?.hostname ?? "the host name"}. You can set it up again later.`}
        confirmLabel="Stop & delete"
      />
      <ConfirmDialog
        open={confirm === "token"}
        onClose={() => setConfirm(null)}
        onConfirm={() => forget.mutate()}
        loading={forget.isPending}
        title="Remove the Cloudflare API token?"
        description="The hub forgets the token. A running tunnel keeps working; to delete the tunnel later you’ll need to paste a token again (or delete it in the Cloudflare dashboard)."
        confirmLabel="Remove token"
      />
    </Card>
  );
}

/** API token → zone → subdomain (+ the owner account the first time). */
function SetupForm({ p, onDone }: { p: PublicState; onDone: (p: PublicState) => void }) {
  const toast = useToast();
  const [token, setToken] = useState("");
  const [zones, setZones] = useState<Zone[] | null>(null);
  const [zone, setZone] = useState(p.zone_id ?? "");
  const [sub, setSub] = useState("hub");
  const [owner, setOwner] = useState<OwnerInput>({ username: "owner", password: "" });
  const stored = useQuery({ queryKey: ["public", "zones"], queryFn: api.zones, enabled: p.has_api_token && !zones });

  const list = useMemo(() => zones ?? stored.data?.zones ?? [], [zones, stored.data]);
  useEffect(() => {
    if (!zone && list.length) setZone(list[0].id);
  }, [list, zone]);

  const verify = useMutation({
    mutationFn: () => api.setCloudflareToken(token.trim()),
    onSuccess: (r) => {
      setZones(r.zones);
      setToken("");
      toast({ tone: "success", title: "Token verified", description: `${r.zones.length} zone${r.zones.length === 1 ? "" : "s"} available.` });
    },
  });
  const needOwner = !p.owner;
  const ownerOk = !needOwner || (owner.username.trim().length >= 2 && owner.password.length >= 10);
  const ownerBody = needOwner ? { username: owner.username.trim(), password: owner.password } : undefined;
  const setup = useMutation({
    mutationFn: () => api.publicSetup({ zone_id: zone, subdomain: sub.trim().toLowerCase(), owner: ownerBody, allow_owner_key: p.allow_owner_key }),
    onSuccess: (np) => {
      onDone(np);
      toast({ tone: "success", title: "Public access is on", description: np.hostname ? `https://${np.hostname}` : undefined });
    },
  });
  const quick = useMutation({
    mutationFn: () => api.publicQuick(ownerBody),
    onSuccess: (np) => {
      onDone(np);
      toast({ tone: "success", title: "Quick tunnel started", description: "A random trycloudflare.com address; it changes every start." });
    },
  });

  const zoneName = list.find((z) => z.id === zone)?.name;
  const subOk = !sub.trim() || SUB_RE.test(sub.trim().toLowerCase());
  const haveToken = p.has_api_token || !!zones;
  const err = verify.error ?? setup.error ?? quick.error ?? stored.error;

  return (
    <div className="space-y-4">
      <ol className="space-y-4">
        <li className="flex gap-3">
          <StepNum n={1} done={haveToken} />
          <div className="min-w-0 flex-1">
            <p className="text-[12.5px] font-medium">Cloudflare API token</p>
            <p className="mt-0.5 text-[12px] text-faint">
              Create one at{" "}
              <a href={TOKEN_URL} target="_blank" rel="noreferrer" className="text-accent hover:underline">
                dash.cloudflare.com › API Tokens
              </a>{" "}
              with <b className="font-medium text-muted">Account › Cloudflare Tunnel › Edit</b>, <b className="font-medium text-muted">Zone › DNS › Edit</b>{" "}
              and <b className="font-medium text-muted">Zone › Zone › Read</b>, limited to the one zone you use. It is kept in the system keychain.
            </p>
            {haveToken && !token ? (
              <p className="mt-2 flex items-center gap-2 text-[12.5px] text-good">
                Token saved
                <button className="text-[12px] text-faint underline-offset-2 hover:text-fg hover:underline" onClick={() => setToken(" ")}>
                  replace
                </button>
              </p>
            ) : (
              <div className="mt-2 flex gap-2">
                <Input
                  aria-label="Cloudflare API token"
                  type="password"
                  autoComplete="off"
                  spellCheck={false}
                  placeholder="Paste the API token"
                  className="font-mono text-[12.5px]"
                  value={token.trim()}
                  onChange={(e) => setToken(e.target.value)}
                />
                <Button size="md" variant="outline" loading={verify.isPending} disabled={!token.trim()} onClick={() => verify.mutate()}>
                  Verify
                </Button>
              </div>
            )}
          </div>
        </li>

        <li className="flex gap-3">
          <StepNum n={2} done={!!zone && subOk && haveToken} />
          <div className="grid min-w-0 flex-1 gap-3 sm:grid-cols-2">
            <Field label="Domain (zone)" htmlFor="pa-zone">
              <select id="pa-zone" className={select} value={zone} onChange={(e) => setZone(e.target.value)} disabled={!list.length}>
                {!list.length && <option value="">{stored.isLoading ? "Loading zones…" : "Verify a token first"}</option>}
                {list.map((z) => (
                  <option key={z.id} value={z.id}>
                    {z.name}
                  </option>
                ))}
              </select>
            </Field>
            <Field
              label="Subdomain"
              htmlFor="pa-sub"
              error={subOk ? null : "Letters, digits and “-” only"}
              hint={zoneName ? `https://${sub.trim() ? `${sub.trim().toLowerCase()}.` : ""}${zoneName}` : "e.g. hub"}
            >
              <Input id="pa-sub" value={sub} onChange={(e) => setSub(e.target.value)} placeholder="hub" aria-invalid={!subOk} className="font-mono" />
            </Field>
          </div>
        </li>

        {needOwner && (
          <li className="flex gap-3">
            <StepNum n={3} done={ownerOk} />
            <div className="min-w-0 flex-1">
              <p className="text-[12.5px] font-medium">Owner account</p>
              <p className="mt-0.5 text-[12px] text-faint">You sign in with it on the public host. Turn on 2FA afterwards in My account.</p>
              <div className="mt-2 grid gap-3 sm:grid-cols-2">
                <Input aria-label="Owner username" autoCapitalize="none" value={owner.username} onChange={(e) => setOwner({ ...owner, username: e.target.value })} />
                <Input
                  aria-label="Owner password"
                  type="password"
                  autoComplete="new-password"
                  placeholder="Password (10+ characters)"
                  value={owner.password}
                  onChange={(e) => setOwner({ ...owner, password: e.target.value })}
                />
              </div>
            </div>
          </li>
        )}
      </ol>

      {err && (
        <p role="alert" className="text-[12.5px] text-bad">
          {errMsg(err)}
        </p>
      )}

      <div className="flex flex-wrap items-center gap-2 pl-9">
        <Button
          variant="primary"
          size="sm"
          loading={setup.isPending}
          disabled={!haveToken || !zone || !subOk || !ownerOk}
          onClick={() => setup.mutate()}
        >
          <Globe /> Turn on public access
        </Button>
        <span className="text-[12px] text-faint">or</span>
        <Button size="sm" variant="ghost" loading={quick.isPending} disabled={!ownerOk} onClick={() => quick.mutate()} title="No domain needed; random address">
          <Zap /> Quick tunnel (trycloudflare.com)
        </Button>
      </div>
    </div>
  );
}

function StepNum({ n, done }: { n: number; done: boolean }) {
  return (
    <span
      className={cn(
        "mt-0.5 grid size-6 shrink-0 place-items-center rounded-full border text-[11.5px] font-semibold",
        done ? "border-transparent bg-good/15 text-good" : "border-line text-faint",
      )}
      aria-hidden
    >
      {n}
    </span>
  );
}
