// Keys (ADR-008): hub-issued API keys (`sk-hub-u-…`) with token, spend, rate
// and model limits. Created and revoked by the owner; the secret is shown once.
import { useMemo, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { KeyRound, Plus } from "lucide-react";
import { api } from "@/lib/api";
import { qk, usePublic, useStatus, useKeys, useUsers } from "@/lib/queries";
import type { CreatedKey, HubKey, NewKey } from "@/lib/types";
import { fmtCompact, fmtUsd } from "@/lib/format";
import { Button, Card, EmptyState, ErrorState, PageHeader, Segmented, Skeleton } from "@/components/ui/primitives";
import { ConfirmDialog, Sheet, useToast } from "@/components/ui/overlay";
import { KeyCard, KeyFormDialog, ShowOnceDialog } from "@/components/keys/shared";
import { RequestRows } from "@/components/keys/RequestRows";

type Filter = "active" | "all";

const errMsg = (e: unknown) => (e instanceof Error ? e.message : String(e));

export function KeysPage() {
  const keys = useKeys();
  const users = useUsers();
  const status = useStatus();
  const pub = usePublic();
  const qc = useQueryClient();
  const toast = useToast();
  const [filter, setFilter] = useState<Filter>("active");
  const [form, setForm] = useState<{ edit: HubKey | null } | null>(null);
  const [created, setCreated] = useState<CreatedKey | null>(null);
  const [revoking, setRevoking] = useState<HubKey | null>(null);
  const [inspect, setInspect] = useState<HubKey | null>(null);

  const refresh = () => Promise.all([qc.invalidateQueries({ queryKey: qk.keys }), qc.invalidateQueries({ queryKey: qk.users })]);
  const save = useMutation({
    mutationFn: (b: NewKey) => (form?.edit ? api.patchKey(form.edit.id, b).then(() => null) : api.createKey(b)),
    onSuccess: (r) => {
      void refresh();
      setForm(null);
      if (r) setCreated(r);
      else toast({ tone: "success", title: "Limits saved", description: "They apply from the next request." });
    },
  });
  const revoke = useMutation({
    mutationFn: (id: string) => api.revokeKey(id),
    onSuccess: (k) => {
      void refresh();
      setRevoking(null);
      toast({ tone: "success", title: `Revoked ${k.name}`, description: "The key stopped working immediately." });
    },
    onError: (e) => toast({ tone: "error", title: "Couldn’t revoke", description: errMsg(e) }),
  });

  const all = useMemo(() => keys.data ?? [], [keys.data]);
  const shown = filter === "active" ? all.filter((k) => k.status === "active") : all;
  const active = all.filter((k) => k.status === "active");
  const today = active.reduce(
    (a, k) => ({ t: a.t + k.usage.today.input_tokens + k.usage.today.output_tokens, c: a.c + k.usage.today.cost_usd }),
    { t: 0, c: 0 },
  );
  const baseUrl =
    status.data?.public_url ??
    (pub.data?.enabled && pub.data.hostname ? `https://${pub.data.hostname}` : (status.data?.base_url ?? window.location.origin));

  return (
    <>
      <PageHeader
        title="Keys"
        description="API keys for people and tools, with daily and monthly token, spend, rate and model limits."
        actions={
          <Button
            variant="primary"
            size="sm"
            onClick={() => {
              save.reset();
              setForm({ edit: null });
            }}
          >
            <Plus /> Create key
          </Button>
        }
      />

      <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
        <Segmented
          label="Show"
          value={filter}
          onChange={setFilter}
          options={[
            { value: "active", label: `Active (${active.length})` },
            { value: "all", label: `All (${all.length})` },
          ]}
        />
        {keys.isSuccess && (
          <span className="text-[12px] text-faint tabular">
            Today across active keys: {fmtCompact(today.t)} tokens · {fmtUsd(today.c)}
          </span>
        )}
      </div>

      {keys.isLoading ? (
        <div className="grid gap-3 lg:grid-cols-2">
          {[0, 1, 2, 3].map((i) => (
            <Skeleton key={i} className="h-44 rounded-xl" />
          ))}
        </div>
      ) : keys.isError ? (
        <ErrorState error={keys.error} onRetry={() => keys.refetch()} />
      ) : !shown.length ? (
        <Card>
          <EmptyState
            icon={<KeyRound />}
            title={all.length ? "No active keys" : "No hub keys yet"}
            description="Create a key for each person or tool. It works with any OpenAI- or Anthropic-compatible client, locally or on your public host name."
            action={
              <Button variant="primary" size="sm" onClick={() => setForm({ edit: null })}>
                <Plus /> Create key
              </Button>
            }
          />
        </Card>
      ) : (
        <div className="grid gap-3 lg:grid-cols-2">
          {shown.map((k) => (
            <KeyCard
              key={k.id}
              k={k}
              onEdit={() => {
                save.reset();
                setForm({ edit: k });
              }}
              onRevoke={() => setRevoking(k)}
              onRequests={() => setInspect(k)}
            />
          ))}
        </div>
      )}

      <p className="mt-4 text-[12px] text-faint">
        A request over a limit gets HTTP 429 (or 403 for a model that isn’t allowed) in the client’s own error format, naming
        the limit and when it resets. Keys are stored as hashes; revoking takes effect on the next request.
      </p>

      {form && (
        <KeyFormDialog
          open
          key={form.edit?.id ?? "new"}
          onClose={() => setForm(null)}
          users={users.data ?? []}
          initial={form.edit}
          busy={save.isPending}
          error={save.error ? errMsg(save.error) : null}
          onSubmit={(b) => save.mutate(b)}
        />
      )}
      <ShowOnceDialog token={created?.token ?? null} name={created?.key.name ?? ""} baseUrl={baseUrl} onClose={() => setCreated(null)} />
      <ConfirmDialog
        open={!!revoking}
        onClose={() => setRevoking(null)}
        onConfirm={() => revoking && revoke.mutate(revoking.id)}
        loading={revoke.isPending}
        title={`Revoke ${revoking?.name}?`}
        description="Every client using this key gets 403 from its next request. This can’t be undone; create a new key instead."
        confirmLabel="Revoke key"
      />
      <KeyRequestsSheet k={inspect} onClose={() => setInspect(null)} />
    </>
  );
}

function KeyRequestsSheet({ k, onClose }: { k: HubKey | null; onClose: () => void }) {
  const q = useQuery({
    queryKey: ["requests", "key", k?.id],
    queryFn: () => api.requests(100, k!.id),
    enabled: !!k,
  });
  return (
    <Sheet
      open={!!k}
      onClose={onClose}
      label="Recent requests of this key"
      title={
        <div>
          <p className="text-[14px] font-semibold">{k?.name}</p>
          <p className="text-[12px] text-faint">Last 100 requests made with this key</p>
        </div>
      }
    >
      {q.isLoading ? (
        <Skeleton className="h-40" />
      ) : q.isError ? (
        <ErrorState error={q.error} onRetry={() => q.refetch()} />
      ) : (
        <div className="-mx-5">
          <RequestRows rows={q.data ?? []} empty="This key hasn’t made any requests yet." />
        </div>
      )}
    </Sheet>
  );
}
