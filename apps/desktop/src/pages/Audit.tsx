// Audit log (ADR-008): sign-ins, failed sign-ins, key/user/config changes and
// public access on/off, with the client IP (Cloudflare's, when tunnelled).
import { useMemo, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ScrollText, Search } from "lucide-react";
import { api } from "@/lib/api";
import { qk, useAudit } from "@/lib/queries";
import type { AuditEntry } from "@/lib/types";
import { fmtRelative } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, EmptyState, ErrorState, Input, PageHeader, Segmented, Skeleton } from "@/components/ui/primitives";

type Kind = "all" | "auth" | "keys" | "users" | "config";

const KINDS: { value: Kind; label: string }[] = [
  { value: "all", label: "All" },
  { value: "auth", label: "Sign-ins" },
  { value: "keys", label: "Keys" },
  { value: "users", label: "Users" },
  { value: "config", label: "Config" },
];

function kindOf(a: string): Kind {
  if (a.startsWith("login") || a.startsWith("logout") || a.startsWith("me.")) return "auth";
  if (a.startsWith("key.")) return "keys";
  if (a.startsWith("user.")) return "users";
  return "config";
}

const LABELS: Record<string, string> = {
  login: "Signed in",
  "login.failed": "Sign-in failed",
  logout: "Signed out",
  "key.create": "Key created",
  "key.update": "Key limits changed",
  "key.revoke": "Key revoked",
  "user.create": "User added",
  "user.update": "User changed",
  "user.totp": "User 2FA changed",
  "me.password": "Own password changed",
  "me.totp": "Own 2FA changed",
  "user.delete": "User deleted",
  "public.setup": "Public access set up",
  "public.on": "Public access on",
  "public.off": "Public access off",
  "public.update": "Public access changed",
  "public.token.set": "Cloudflare token saved",
  "public.token.remove": "Cloudflare token removed",
  "config.settings": "Settings changed",
  "config.profiles": "Profiles changed",
  "config.providers": "Providers changed",
  "config.clients": "Tool connection changed",
  "config.share": "Sharing changed",
};

function actorLabel(actor: string): { who: string; kind: string } {
  const [kind, ...rest] = actor.split(":");
  return rest.length ? { who: rest.join(":"), kind } : { who: actor, kind: "" };
}

export function AuditPage() {
  const audit = useAudit();
  const qc = useQueryClient();
  const [kind, setKind] = useState<Kind>("all");
  const [q, setQ] = useState("");
  const [more, setMore] = useState<AuditEntry[]>([]);
  const [loadingMore, setLoadingMore] = useState(false);
  const [done, setDone] = useState(false);

  const rows = useMemo(() => {
    const all = [...(audit.data ?? []), ...more];
    const needle = q.trim().toLowerCase();
    return all.filter(
      (e) =>
        (kind === "all" || kindOf(e.action) === kind) &&
        (!needle || [e.actor, e.ip, e.action, e.target, e.detail].some((x) => x?.toLowerCase().includes(needle))),
    );
  }, [audit.data, more, kind, q]);
  const failures24h = (audit.data ?? []).filter((e) => !e.ok && e.ts_ms > Date.now() - 86_400_000).length;

  const loadMore = async () => {
    const all = [...(audit.data ?? []), ...more];
    const last = all[all.length - 1];
    if (!last) return;
    setLoadingMore(true);
    try {
      const next = await api.audit(300, last.id);
      if (next.length < 300) setDone(true);
      setMore((m) => [...m, ...next]);
    } finally {
      setLoadingMore(false);
    }
  };

  return (
    <>
      <PageHeader
        title="Audit log"
        description="Who signed in, from where, and what changed. Kept for a year."
        actions={
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              setMore([]);
              setDone(false);
              void qc.invalidateQueries({ queryKey: qk.audit });
            }}
          >
            Refresh
          </Button>
        }
      />

      <div className="mb-3 flex flex-wrap items-center gap-3">
        <Segmented label="Kind" value={kind} onChange={setKind} options={KINDS} />
        <div className="relative w-full max-w-[260px] sm:w-auto">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" aria-hidden />
          <Input aria-label="Search the audit log" placeholder="Search user, IP, key…" value={q} onChange={(e) => setQ(e.target.value)} className="h-8 pl-8" />
        </div>
        {failures24h > 0 && (
          <Badge tone="warn" className="ml-auto">
            {failures24h} failed in 24h
          </Badge>
        )}
      </div>

      {audit.isLoading ? (
        <Skeleton className="h-80 rounded-xl" />
      ) : audit.isError ? (
        <ErrorState error={audit.error} onRetry={() => audit.refetch()} />
      ) : !rows.length ? (
        <Card>
          <EmptyState icon={<ScrollText />} title="Nothing here yet" description="Sign-ins and changes made through the dashboard, the API and the CLI show up here." />
        </Card>
      ) : (
        <Card className="overflow-hidden">
          <div className="overflow-x-auto">
            <table className="w-full text-[12.5px]">
              <thead>
                <tr className="border-b border-line text-left text-[11px] text-faint">
                  <th className="px-4 py-2.5 font-medium">When</th>
                  <th className="px-2 py-2.5 font-medium">Event</th>
                  <th className="px-2 py-2.5 font-medium">Who</th>
                  <th className="px-2 py-2.5 font-medium">IP</th>
                  <th className="hidden px-4 py-2.5 font-medium lg:table-cell">Details</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((e) => {
                  const a = actorLabel(e.actor);
                  return (
                    <tr key={e.id} className={cn("border-b border-line/60 last:border-0", !e.ok && "bg-bad/[0.04]")}>
                      <td className="px-4 py-2 whitespace-nowrap text-muted tabular" title={new Date(e.ts_ms).toLocaleString()}>
                        {fmtRelative(e.ts_ms)}
                      </td>
                      <td className="px-2 py-2 whitespace-nowrap">
                        <Badge tone={!e.ok ? "bad" : e.action.startsWith("public") ? "accent" : e.action.endsWith("revoke") || e.action.endsWith("delete") || e.action.endsWith("remove") ? "warn" : "neutral"}>
                          {LABELS[e.action] ?? e.action}
                        </Badge>
                        {e.target && <code className="ml-1.5 font-mono text-[11px] text-faint">{e.target}</code>}
                      </td>
                      <td className="px-2 py-2 whitespace-nowrap">
                        <span className="font-medium text-fg">{a.who}</span>
                        {a.kind && <span className="ml-1 text-[11px] text-faint">{a.kind}</span>}
                      </td>
                      <td className="px-2 py-2 font-mono text-[11.5px] whitespace-nowrap text-muted">{e.ip ?? "–"}</td>
                      <td className="hidden max-w-[320px] truncate px-4 py-2 text-faint lg:table-cell" title={e.detail ?? ""}>
                        {e.detail ?? ""}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
          {!done && (audit.data?.length ?? 0) >= 300 && (
            <div className="border-t border-line p-2 text-center">
              <Button size="sm" variant="ghost" loading={loadingMore} onClick={() => void loadMore()}>
                Load older entries
              </Button>
            </div>
          )}
        </Card>
      )}
    </>
  );
}
