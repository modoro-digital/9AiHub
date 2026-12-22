import { useEffect, useId, useMemo, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { ArrowDown, ArrowUp, GripVertical, Layers, Plus, Star, Trash2, X } from "lucide-react";
import { api } from "@/lib/api";
import { qk, useModels, useProfiles } from "@/lib/queries";
import type { ModelEntry, Profile, ProfilesDoc, Tier } from "@/lib/types";
import { fmtContext, fmtUsd } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, EmptyState, ErrorState, Field, Input, PageHeader, Skeleton } from "@/components/ui/primitives";
import { Combobox, type ComboItem } from "@/components/ui/combobox";
import { ConfirmDialog, Dialog, useToast } from "@/components/ui/overlay";
import { ProviderAvatar } from "@/components/common";

const move = <T,>(xs: T[], from: number, to: number): T[] => {
  if (to < 0 || to >= xs.length) return xs;
  const out = [...xs];
  const [x] = out.splice(from, 1);
  out.splice(to, 0, x);
  return out;
};

export function ProfilesPage() {
  const profiles = useProfiles();
  const models = useModels();
  const qc = useQueryClient();
  const toast = useToast();
  const [draft, setDraft] = useState<ProfilesDoc | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [newOpen, setNewOpen] = useState(false);
  const [confirmDel, setConfirmDel] = useState(false);

  useEffect(() => {
    if (profiles.data && !draft) {
      setDraft(structuredClone(profiles.data));
      setSelected((s) => s ?? profiles.data.default_profile ?? profiles.data.profiles[0]?.id ?? null);
    }
  }, [profiles.data, draft]);

  const dirty = useMemo(
    () => !!draft && !!profiles.data && JSON.stringify(draft) !== JSON.stringify(profiles.data),
    [draft, profiles.data],
  );

  const save = useMutation({
    mutationFn: (doc: ProfilesDoc) => api.saveProfiles(doc),
    onSuccess: (doc) => {
      qc.setQueryData(qk.profiles, doc);
      setDraft(structuredClone(doc));
      void qc.invalidateQueries({ queryKey: qk.status });
      void qc.invalidateQueries({ queryKey: qk.models });
      toast({ tone: "success", title: "Profiles saved" });
    },
    onError: (e) => toast({ tone: "error", title: "Couldn’t save profiles", description: e instanceof Error ? e.message : String(e) }),
  });

  const profile = draft?.profiles.find((p) => p.id === selected) ?? null;
  const updateProfile = (fn: (p: Profile) => Profile) =>
    setDraft((d) => (d ? { ...d, profiles: d.profiles.map((p) => (p.id === selected ? fn(p) : p)) } : d));

  return (
    <>
      <PageHeader
        title="Profiles"
        description={
          <>
            Clients pick a profile by model name, e.g. <code className="rounded bg-surface-2 px-1 py-0.5 font-mono text-[12px] text-fg">hub/balanced</code>. Tiers are tried top to bottom.
          </>
        }
        actions={
          <>
            {dirty && (
              <Button variant="ghost" onClick={() => profiles.data && setDraft(structuredClone(profiles.data))}>
                Discard
              </Button>
            )}
            <Button variant="primary" disabled={!dirty} loading={save.isPending} onClick={() => draft && save.mutate(draft)}>
              Save changes
            </Button>
          </>
        }
      />

      {profiles.isLoading || (!draft && !profiles.isError) ? (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-[220px_1fr]">
          <Skeleton className="h-64 rounded-xl" />
          <Skeleton className="h-96 rounded-xl" />
        </div>
      ) : profiles.isError ? (
        <ErrorState error={profiles.error} onRetry={() => profiles.refetch()} />
      ) : (
        draft && (
          <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[220px_minmax(0,1fr)]">
            <Card className="p-1.5">
              <ul role="listbox" aria-label="Profiles" className="space-y-0.5">
                {draft.profiles.map((p) => (
                  <li key={p.id}>
                    <button
                      role="option"
                      aria-selected={selected === p.id}
                      onClick={() => setSelected(p.id)}
                      className={cn(
                        "flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-left transition-colors",
                        selected === p.id ? "bg-surface-2 text-fg" : "text-muted hover:bg-surface-2/60 hover:text-fg",
                      )}
                    >
                      <span className="min-w-0 flex-1">
                        <span className="block truncate font-mono text-[12.5px]">hub/{p.id}</span>
                        <span className="block text-[11.5px] text-faint">
                          {p.tiers.length} {p.tiers.length === 1 ? "tier" : "tiers"}
                        </span>
                      </span>
                      {draft.default_profile === p.id && (
                        <Badge tone="accent" className="gap-0.5">
                          <Star className="size-2.5 fill-current" /> Default
                        </Badge>
                      )}
                    </button>
                  </li>
                ))}
              </ul>
              <div className="mt-1 border-t border-line pt-1.5">
                <Button size="sm" variant="ghost" className="w-full justify-start" onClick={() => setNewOpen(true)}>
                  <Plus /> New profile
                </Button>
              </div>
            </Card>

            {profile ? (
              <ProfileEditor
                key={profile.id}
                profile={profile}
                models={models.data ?? []}
                modelsLoading={models.isLoading}
                isDefault={draft.default_profile === profile.id}
                onChange={updateProfile}
                onMakeDefault={() => setDraft({ ...draft, default_profile: profile.id })}
                onDelete={() => setConfirmDel(true)}
                canDelete={draft.profiles.length > 1}
              />
            ) : (
              <Card>
                <EmptyState icon={<Layers />} title="No profile selected" description="Pick a profile on the left or create a new one." />
              </Card>
            )}
          </div>
        )
      )}

      {draft && (
        <NewProfileDialog
          open={newOpen}
          onClose={() => setNewOpen(false)}
          existing={draft.profiles.map((p) => p.id)}
          onCreate={(id, from) => {
            const base = draft.profiles.find((p) => p.id === from);
            const np: Profile = base
              ? { ...structuredClone(base), id, description: base.description }
              : { id, description: "", tiers: [{ name: "Tier 1", targets: [] }] };
            setDraft({ ...draft, profiles: [...draft.profiles, np] });
            setSelected(id);
            setNewOpen(false);
          }}
        />
      )}
      <ConfirmDialog
        open={confirmDel}
        onClose={() => setConfirmDel(false)}
        title={`Delete hub/${selected}?`}
        description="Clients requesting this profile will get an error after you save."
        onConfirm={() => {
          if (!draft || !selected) return;
          const rest = draft.profiles.filter((p) => p.id !== selected);
          setDraft({
            default_profile: draft.default_profile === selected ? rest[0].id : draft.default_profile,
            profiles: rest,
          });
          setSelected(rest[0]?.id ?? null);
          setConfirmDel(false);
        }}
      />
    </>
  );
}

function ProfileEditor({
  profile,
  models,
  modelsLoading,
  isDefault,
  onChange,
  onMakeDefault,
  onDelete,
  canDelete,
}: {
  profile: Profile;
  models: ModelEntry[];
  modelsLoading: boolean;
  isDefault: boolean;
  onChange: (fn: (p: Profile) => Profile) => void;
  onMakeDefault: () => void;
  onDelete: () => void;
  canDelete: boolean;
}) {
  const id = useId();
  const setTiers = (fn: (t: Tier[]) => Tier[]) => onChange((p) => ({ ...p, tiers: fn(p.tiers) }));
  const setTier = (i: number, fn: (t: Tier) => Tier) => setTiers((ts) => ts.map((t, j) => (j === i ? fn(t) : t)));

  const items: ComboItem[] = useMemo(
    () =>
      models
        .filter((m) => m.provider !== "hub" && m.provider !== "combo")
        .map((m) => ({
          value: m.id,
          label: m.id,
          group: m.provider,
          keywords: m.provider,
          hint: (
            <span className="flex items-center gap-2">
              {fmtContext(m.context)}
              <span>{m.input_per_mtok === 0 ? "free" : `$${m.input_per_mtok}/$${m.output_per_mtok}`}</span>
              {!m.available && <span className="text-warn">no key</span>}
            </span>
          ),
        })),
    [models],
  );
  const byId = useMemo(() => new Map(models.map((m) => [m.id, m])), [models]);

  return (
    <div className="space-y-3">
      <Card className="px-5 py-4">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0 flex-1">
            <p className="font-mono text-[15px] font-medium">hub/{profile.id}</p>
            <label htmlFor={`${id}-desc`} className="sr-only">
              Description
            </label>
            <input
              id={`${id}-desc`}
              value={profile.description}
              onChange={(e) => onChange((p) => ({ ...p, description: e.target.value }))}
              placeholder="Describe when to use this profile…"
              className="mt-1 w-full rounded-md bg-transparent text-[12.5px] text-muted outline-none placeholder:text-faint focus:text-fg"
            />
          </div>
          <div className="flex items-center gap-2">
            {isDefault ? (
              <Badge tone="accent" className="h-7 rounded-lg px-2.5">
                <Star className="size-3 fill-current" /> Default profile
              </Badge>
            ) : (
              <Button size="sm" variant="outline" onClick={onMakeDefault}>
                <Star /> Make default
              </Button>
            )}
            <Button size="icon-sm" variant="ghost" aria-label="Delete profile" title="Delete profile" disabled={!canDelete} onClick={onDelete} className="hover:text-bad">
              <Trash2 />
            </Button>
          </div>
        </div>
      </Card>

      <ol className="space-y-3">
        {profile.tiers.map((t, i) => (
          <li key={i}>
            <Card className="overflow-hidden">
              <div className="flex flex-wrap items-center gap-3 border-b border-line bg-surface-2/40 px-4 py-2.5">
                <span className="grid size-6 place-items-center rounded-md bg-accent-soft text-[11.5px] font-semibold text-accent">
                  {i + 1}
                </span>
                <label htmlFor={`${id}-t${i}`} className="sr-only">
                  Tier name
                </label>
                <input
                  id={`${id}-t${i}`}
                  value={t.name}
                  onChange={(e) => setTier(i, (x) => ({ ...x, name: e.target.value }))}
                  className="min-w-[120px] flex-1 rounded bg-transparent text-[13px] font-medium outline-none focus:text-fg"
                />
                <div className="flex items-center gap-1.5">
                  <label htmlFor={`${id}-b${i}`} className="text-[12px] text-faint">
                    Daily budget
                  </label>
                  <div className="relative">
                    <span className="pointer-events-none absolute top-1/2 left-2 -translate-y-1/2 text-[12px] text-faint">$</span>
                    <Input
                      id={`${id}-b${i}`}
                      type="number"
                      min={0}
                      step="0.5"
                      inputMode="decimal"
                      value={t.daily_budget_usd ?? ""}
                      placeholder="∞"
                      onChange={(e) =>
                        setTier(i, (x) => {
                          const v = e.target.value;
                          const n = Number(v);
                          const next = { ...x };
                          if (v === "" || !Number.isFinite(n)) delete next.daily_budget_usd;
                          else next.daily_budget_usd = Math.max(0, n);
                          return next;
                        })
                      }
                      className="h-7 w-[88px] pl-5 text-[12.5px] tabular"
                    />
                  </div>
                </div>
                <div className="flex items-center">
                  <Button size="icon-sm" variant="ghost" aria-label="Move tier up" disabled={i === 0} onClick={() => setTiers((ts) => move(ts, i, i - 1))}>
                    <ArrowUp />
                  </Button>
                  <Button size="icon-sm" variant="ghost" aria-label="Move tier down" disabled={i === profile.tiers.length - 1} onClick={() => setTiers((ts) => move(ts, i, i + 1))}>
                    <ArrowDown />
                  </Button>
                  <Button size="icon-sm" variant="ghost" aria-label="Remove tier" disabled={profile.tiers.length === 1} onClick={() => setTiers((ts) => ts.filter((_, j) => j !== i))} className="hover:text-bad">
                    <Trash2 />
                  </Button>
                </div>
              </div>
              <TargetList
                targets={t.targets}
                byId={byId}
                onChange={(targets) => setTier(i, (x) => ({ ...x, targets }))}
              />
              <div className="px-4 pb-3">
                <Combobox
                  label={`Add model to ${t.name}`}
                  placeholder={modelsLoading ? "Loading models…" : "Add a model — type to search provider/model"}
                  items={items.filter((it) => !t.targets.includes(it.value))}
                  onSelect={(v) => setTier(i, (x) => ({ ...x, targets: [...x.targets, v] }))}
                />
              </div>
            </Card>
          </li>
        ))}
      </ol>
      <Button
        variant="outline"
        className="w-full border-dashed"
        onClick={() => setTiers((ts) => [...ts, { name: `Tier ${ts.length + 1}`, targets: [] }])}
      >
        <Plus /> Add fallback tier
      </Button>
    </div>
  );
}

function TargetList({
  targets,
  byId,
  onChange,
}: {
  targets: string[];
  byId: Map<string, ModelEntry>;
  onChange: (t: string[]) => void;
}) {
  const [drag, setDrag] = useState<number | null>(null);
  const [over, setOver] = useState<number | null>(null);
  if (targets.length === 0)
    return <p className="px-4 pt-3 pb-2 text-[12.5px] text-faint">No models yet. This tier is skipped until you add one.</p>;
  return (
    <ul className="@container px-2 pt-2 pb-2">
      {targets.map((t, i) => {
        const m = byId.get(t);
        const provider = t.split("/")[0];
        return (
          <li
            key={t}
            draggable
            onDragStart={(e) => {
              setDrag(i);
              e.dataTransfer.effectAllowed = "move";
            }}
            onDragOver={(e) => {
              e.preventDefault();
              setOver(i);
            }}
            onDragLeave={() => setOver((o) => (o === i ? null : o))}
            onDrop={(e) => {
              e.preventDefault();
              if (drag !== null && drag !== i) onChange(move(targets, drag, i));
              setDrag(null);
              setOver(null);
            }}
            onDragEnd={() => {
              setDrag(null);
              setOver(null);
            }}
            className={cn(
              "group flex items-center gap-2.5 rounded-lg px-2 py-1.5 transition-colors hover:bg-surface-2/60",
              drag === i && "opacity-40",
              over === i && drag !== null && drag !== i && "ring-1 ring-accent",
            )}
          >
            <GripVertical className="size-3.5 cursor-grab text-faint opacity-50 group-hover:opacity-100" aria-hidden />
            <span className="w-4 text-right text-[11px] text-faint tabular">{i + 1}</span>
            <ProviderAvatar id={provider} size="sm" />
            <span className="min-w-0 flex-1 truncate font-mono text-[12.5px]">{t}</span>
            {m ? (
              <span className="hidden items-center gap-2 text-[11.5px] text-faint @lg:flex">
                <span>{fmtContext(m.context)} ctx</span>
                <span className="tabular">
                  {m.input_per_mtok === 0 ? "free" : `${fmtUsd(m.input_per_mtok)} / ${fmtUsd(m.output_per_mtok)}`}
                </span>
                {!m.available && <Badge tone="warn">no key</Badge>}
              </span>
            ) : (
              <Badge tone="outline">custom</Badge>
            )}
            <div className="flex items-center opacity-60 group-focus-within:opacity-100 group-hover:opacity-100">
              <Button size="icon-sm" variant="ghost" aria-label={`Move ${t} up`} disabled={i === 0} onClick={() => onChange(move(targets, i, i - 1))}>
                <ArrowUp />
              </Button>
              <Button size="icon-sm" variant="ghost" aria-label={`Move ${t} down`} disabled={i === targets.length - 1} onClick={() => onChange(move(targets, i, i + 1))}>
                <ArrowDown />
              </Button>
              <Button size="icon-sm" variant="ghost" aria-label={`Remove ${t}`} onClick={() => onChange(targets.filter((_, j) => j !== i))} className="hover:text-bad">
                <X />
              </Button>
            </div>
          </li>
        );
      })}
    </ul>
  );
}

function NewProfileDialog({
  open,
  onClose,
  existing,
  onCreate,
}: {
  open: boolean;
  onClose: () => void;
  existing: string[];
  onCreate: (id: string, from: string | null) => void;
}) {
  const fid = useId();
  const [name, setName] = useState("");
  const [from, setFrom] = useState<string>("");
  useEffect(() => {
    if (open) {
      setName("");
      setFrom("");
    }
  }, [open]);
  const slug = name.trim().toLowerCase().replace(/[^a-z0-9-]+/g, "-").replace(/^-+|-+$/g, "");
  const err = !slug ? null : existing.includes(slug) ? "A profile with this name already exists" : null;
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="New profile"
      description="Profiles are addressed as hub/<name> by your tools."
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" form={`${fid}-f`} disabled={!slug || !!err}>
            Create
          </Button>
        </>
      }
    >
      <form
        id={`${fid}-f`}
        className="space-y-4"
        onSubmit={(e) => {
          e.preventDefault();
          if (slug && !err) onCreate(slug, from || null);
        }}
      >
        <Field label="Name" htmlFor={`${fid}-n`} hint={slug ? `Model name: hub/${slug}` : "Lowercase letters, digits and dashes."} error={err}>
          <Input id={`${fid}-n`} value={name} onChange={(e) => setName(e.target.value)} placeholder="coding" autoFocus autoComplete="off" />
        </Field>
        <Field label="Start from" htmlFor={`${fid}-from`}>
          <select
            id={`${fid}-from`}
            value={from}
            onChange={(e) => setFrom(e.target.value)}
            className="h-8.5 w-full rounded-lg border border-line bg-bg/60 px-2.5 text-[13px] text-fg outline-none focus:border-accent focus:ring-3 focus:ring-accent/20"
          >
            <option value="">Empty profile</option>
            {existing.map((x) => (
              <option key={x} value={x}>
                Copy of hub/{x}
              </option>
            ))}
          </select>
        </Field>
      </form>
    </Dialog>
  );
}
