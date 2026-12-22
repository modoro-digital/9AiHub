// My usage / My account (ADR-008): what a signed-in account sees about
// itself: its keys and their limits, its usage, recent requests (redacted),
// and its own password and two-step verification.
import { useState, type FormEvent } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { KeyRound, MessageSquare, ShieldCheck, Smartphone } from "lucide-react";
import { api } from "@/lib/api";
import { currentSession } from "@/lib/connection";
import { qk, useMyKeys, useMyUsage } from "@/lib/queries";
import type { MyUsage, TotpSetup } from "@/lib/types";
import { fmtCompact, fmtInt, fmtUsd } from "@/lib/format";
import { navigate } from "@/lib/router";
import { useRole } from "@/lib/session";
import { Badge, Button, Card, CardHeader, CopyButton, EmptyState, ErrorState, Field, Input, PageHeader, Segmented, Skeleton } from "@/components/ui/primitives";
import { useToast } from "@/components/ui/overlay";
import { KeyCard } from "@/components/keys/shared";
import { RequestRows } from "@/components/keys/RequestRows";

type Days = "7" | "30" | "90";
const errMsg = (e: unknown) => (e instanceof Error ? e.message : String(e));

export function MePage() {
  const role = useRole();
  const owner = role === "admin";
  const [days, setDays] = useState<Days>("30");
  const usage = useMyUsage(Number(days));
  const keys = useMyKeys(!owner);
  const user = currentSession()?.user;

  if (!user)
    return (
      <EmptyState
        icon={<ShieldCheck />}
        title="No account in this session"
        description="You are using the admin token. Sign in with an account to manage your own password and 2FA."
      />
    );

  return (
    <>
      <PageHeader
        title={owner ? "My account" : "My usage"}
        description={
          owner
            ? `Signed in as ${user.username} (owner). Password and two-step verification.`
            : `Signed in as ${user.username}. Your keys, their limits and what they used.`
        }
        actions={
          !owner && (
            <Button size="sm" variant="outline" onClick={() => navigate("chat")}>
              <MessageSquare /> Open chat
            </Button>
          )
        }
      />

      {!owner && (
        <>
          <div className="mb-3 flex items-center justify-between gap-3">
            <Segmented
              label="Period"
              value={days}
              onChange={setDays}
              options={[
                { value: "7", label: "7 days" },
                { value: "30", label: "30 days" },
                { value: "90", label: "90 days" },
              ]}
            />
          </div>
          {usage.isError ? (
            <ErrorState error={usage.error} onRetry={() => usage.refetch()} className="mb-3" />
          ) : (
            <UsageSummary data={usage.data} loading={usage.isLoading} />
          )}

          <h2 className="mt-6 mb-2 text-[13px] font-medium text-fg">My keys</h2>
          {keys.isLoading ? (
            <Skeleton className="h-40 rounded-xl" />
          ) : keys.isError ? (
            <ErrorState error={keys.error} onRetry={() => keys.refetch()} />
          ) : !keys.data?.length ? (
            <Card>
              <EmptyState icon={<KeyRound />} title="No keys yet" description="Ask the hub owner to create a key for you. It shows up here with its limits." />
            </Card>
          ) : (
            <div className="grid gap-3 lg:grid-cols-2">
              {keys.data.map((k) => (
                <KeyCard key={k.id} k={k} showOwner={false} />
              ))}
            </div>
          )}

          <Card className="mt-6 overflow-hidden">
            <CardHeader title="Recent requests" description="Your keys’ last 50 requests. Prompts and replies are never stored." />
            <div className="mt-3 border-t border-line">
              {usage.isLoading ? <Skeleton className="m-4 h-32" /> : <RequestRows rows={usage.data?.recent ?? []} />}
            </div>
          </Card>
        </>
      )}

      <div className="mt-6 grid gap-3 lg:grid-cols-2">
        <PasswordCard />
        <TotpCard enabled={user.totp_enabled} />
      </div>
    </>
  );
}

function UsageSummary({ data, loading }: { data?: MyUsage; loading: boolean }) {
  const t = data?.total;
  const max = Math.max(1, ...(data?.series ?? []).map((d) => d.usage.input_tokens + d.usage.output_tokens));
  return (
    <Card className="overflow-hidden">
      <div className="grid grid-cols-2 divide-line sm:grid-cols-4 sm:divide-x">
        {[
          { label: "Requests", value: t ? fmtInt(t.requests) : "", sub: t ? `${fmtInt(t.errors)} errors` : "" },
          { label: "Input tokens", value: t ? fmtCompact(t.input_tokens) : "", sub: "" },
          { label: "Output tokens", value: t ? fmtCompact(t.output_tokens) : "", sub: "" },
          { label: "Spent", value: t ? fmtUsd(t.cost_usd) : "", sub: "at provider list prices" },
        ].map((s) => (
          <div key={s.label} className="min-w-0 px-4 py-3.5">
            <p className="text-[11.5px] text-muted">{s.label}</p>
            {loading ? (
              <Skeleton className="mt-2 h-6 w-20" />
            ) : (
              <>
                <p className="mt-1 text-[20px] leading-tight font-semibold tracking-[-0.02em] tabular">{s.value}</p>
                <p className="mt-0.5 truncate text-[11px] text-faint">{s.sub || " "}</p>
              </>
            )}
          </div>
        ))}
      </div>
      <div className="border-t border-line px-4 pt-4 pb-3">
        <div className="flex h-24 items-end gap-[3px]" role="img" aria-label="Tokens per day">
          {(data?.series ?? []).map((d) => {
            const v = d.usage.input_tokens + d.usage.output_tokens;
            return (
              <div
                key={d.day}
                className="min-w-[3px] flex-1 rounded-t-[3px] bg-accent/70 transition-colors hover:bg-accent"
                style={{ height: `${Math.max(2, (v / max) * 100)}%` }}
                title={`${d.day}: ${fmtCompact(v)} tokens · ${fmtInt(d.usage.requests)} requests · ${fmtUsd(d.usage.cost_usd)}`}
              />
            );
          })}
        </div>
        <div className="mt-1 flex justify-between text-[10.5px] text-faint tabular">
          <span>{data?.series[0]?.day}</span>
          <span>tokens per day</span>
          <span>{data?.series[data.series.length - 1]?.day}</span>
        </div>
      </div>
    </Card>
  );
}

function PasswordCard() {
  const toast = useToast();
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const save = useMutation({
    mutationFn: () => api.myPassword(current, next),
    onSuccess: () => {
      setCurrent("");
      setNext("");
      toast({ tone: "success", title: "Password changed", description: "Other sessions were signed out." });
    },
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    save.mutate();
  };
  return (
    <Card>
      <CardHeader title="Password" description="At least 10 characters. Changing it signs out your other sessions." />
      <form onSubmit={submit} className="space-y-3 px-5 py-4">
        <Field label="Current password" htmlFor="pw-cur">
          <Input id="pw-cur" type="password" autoComplete="current-password" value={current} onChange={(e) => setCurrent(e.target.value)} />
        </Field>
        <Field label="New password" htmlFor="pw-new" error={save.error ? errMsg(save.error) : null}>
          <Input id="pw-new" type="password" autoComplete="new-password" value={next} onChange={(e) => setNext(e.target.value)} />
        </Field>
        <Button type="submit" size="sm" variant="primary" loading={save.isPending} disabled={!current || next.length < 10}>
          Change password
        </Button>
      </form>
    </Card>
  );
}

function TotpCard({ enabled: initial }: { enabled: boolean }) {
  const toast = useToast();
  const qc = useQueryClient();
  const [enabled, setEnabled] = useState(initial);
  const [setup, setSetup] = useState<TotpSetup | null>(null);
  const [code, setCode] = useState("");
  const [password, setPassword] = useState("");
  const start = useMutation({ mutationFn: api.myTotpSetup, onSuccess: setSetup });
  const enable = useMutation({
    mutationFn: () => api.myTotpEnable(code.replace(/\s+/g, "")),
    onSuccess: () => {
      setEnabled(true);
      setSetup(null);
      setCode("");
      void qc.invalidateQueries({ queryKey: qk.users });
      toast({ tone: "success", title: "Two-step verification is on", description: "Sign-ins now ask for a code from your app." });
    },
  });
  const disable = useMutation({
    mutationFn: () => api.myTotpDisable(password),
    onSuccess: () => {
      setEnabled(false);
      setPassword("");
      toast({ tone: "success", title: "Two-step verification is off" });
    },
  });
  return (
    <Card>
      <CardHeader
        title={
          <span className="flex items-center gap-2">
            Two-step verification {enabled ? <Badge tone="good">On</Badge> : <Badge tone="outline">Off</Badge>}
          </span>
        }
        description="A 6-digit code from an authenticator app (1Password, Google Authenticator, Aegis…) after your password."
      />
      <div className="space-y-3 px-5 py-4">
        {enabled ? (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              disable.mutate();
            }}
            className="space-y-3"
          >
            <Field label="Password to turn it off" htmlFor="totp-pw" error={disable.error ? errMsg(disable.error) : null}>
              <Input id="totp-pw" type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} />
            </Field>
            <Button type="submit" size="sm" variant="outline" loading={disable.isPending} disabled={!password}>
              Turn off
            </Button>
          </form>
        ) : !setup ? (
          <Button size="sm" variant="primary" loading={start.isPending} onClick={() => start.mutate()}>
            <Smartphone /> Set up
          </Button>
        ) : (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              enable.mutate();
            }}
            className="space-y-3"
          >
            <p className="text-[12.5px] text-muted">Add this key to your authenticator app (or open the link on your phone), then type the code it shows.</p>
            <div className="flex items-center gap-2 rounded-lg border border-line bg-bg/60 py-1.5 pr-1.5 pl-3">
              <code className="min-w-0 flex-1 font-mono text-[13px] tracking-wider break-all">{setup.secret.replace(/(.{4})/g, "$1 ").trim()}</code>
              <CopyButton value={setup.secret} />
            </div>
            <a href={setup.uri} className="block text-[12px] text-accent underline-offset-2 hover:underline">
              Open in authenticator app
            </a>
            <Field label="Code" htmlFor="totp-code" error={enable.error ? errMsg(enable.error) : null}>
              <Input
                id="totp-code"
                inputMode="numeric"
                autoComplete="one-time-code"
                maxLength={7}
                className="max-w-[160px] font-mono tracking-[0.3em]"
                value={code}
                onChange={(e) => setCode(e.target.value.replace(/[^0-9 ]/g, ""))}
              />
            </Field>
            <Button type="submit" size="sm" variant="primary" loading={enable.isPending} disabled={code.replace(/\s+/g, "").length < 6}>
              Turn on
            </Button>
          </form>
        )}
      </div>
    </Card>
  );
}
