// Combo models (ADR-012): user-named models such as `my-coder` that resolve to an
// ordered list of provider/model targets.
import { useEffect, useId, useMemo, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { ArrowDown, ArrowUp, CheckCircle2, Combine, FlaskConical, GripVertical, Plus, Trash2, TriangleAlert, X } from "lucide-react";
import { api } from "@/lib/api";
import { qk, useCombos, useModels } from "@/lib/queries";
import type { Combo, ComboStrategy, ComboTarget, ComboTest, ModelEntry } from "@/lib/types";
import { fmtContext, fmtUsd } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, CopyButton, EmptyState, ErrorState, Field, Input, PageHeader, Segmented, Skeleton } from "@/components/ui/primitives";
import { Combobox, type ComboItem } from "@/components/ui/combobox";
import { ConfirmDialog, useToast } from "@/components/ui/overlay";
import { ProviderAvatar } from "@/components/common";

const NAME_RE = /^[a-z0-9][a-z0-9._-]{0,63}$/;

const STRATEGIES: { value: ComboStrategy; label: string; help: string }[] = [
  { value: "fallback", label: "Fallback", help: "Always try the first target; later ones only when it fails." },
  { value: "round-robin", label: "Round-robin", help: "Rotate the first target by weight; the others stay as fallbacks." },
  { value: "cheapest-first", label: "Cheapest first", help: "Order by catalog price; unknown prices last." },
  {
    value: "decision",
    label: "Decision (experimental)",
    help: "A decision model labels each session’s task easy or hard (Settings → Decision router). Easy targets first for easy tasks; hard targets first otherwise. Needs at least one of each.",
  },
];

const move = <T,>(xs: T[], from: number, to: number): T[] => {
  if (to < 0 || to >= xs.length) return xs;
  const out = [...xs];
  const [x] = out.splice(from, 1);
  out.splice(to, 0, x);
  return out;
};

const empty = (): Combo => ({ name: "", description: "", strategy: "fallback", targets: [] });

export function CombosPage() {
  const combos = useCombos();
  const models = useModels();
  const [selected, setSelected] = useState<string | null>(null);
  const [isNew, setIsNew] = useState(false);

  useEffect(() => {
    if (!selected && !isNew && combos.data?.length) setSelected(combos.data[0].name);
  }, [combos.data, selected, isNew]);

  const current = isNew ? empty() : (combos.data?.find((c) => c.name === selected) ?? null);

  return (
    <>
      <PageHeader
        title="Combos"
        description={
          <>
            Your own model names. Clients send e.g. <code className="rounded bg-surface-2 px-1 py-0.5 font-mono text-[12px] text-fg">my-coder</code> and the hub tries its
            targets in order, with the same fallback, cooldown and quota rules as profiles.
          </>
        }
        actions={
          <Button
            variant="primary"
            onClick={() => {
              setIsNew(true);
              setSelected(null);
            }}
          >
            <Plus /> New combo
          </Button>
        }
      />
      {combos.isLoading ? (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-[220px_1fr]">
          <Skeleton className="h-48 rounded-xl" />
          <Skeleton className="h-80 rounded-xl" />
        </div>
      ) : combos.isError ? (
        <ErrorState error={combos.error} onRetry={() => combos.refetch()} />
      ) : (combos.data?.length ?? 0) === 0 && !isNew ? (
        <Card>
          <EmptyState
            icon={<Combine />}
            title="No combos yet"
            description="A combo is a model name you choose, backed by an ordered list of provider models. Handy for giving a team one stable name."
            action={
              <Button variant="primary" onClick={() => setIsNew(true)}>
                <Plus /> Create your first combo
              </Button>
            }
          />
        </Card>
      ) : (
        <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[220px_minmax(0,1fr)]">
          <Card className="p-1.5">
            <ul role="listbox" aria-label="Combos" className="space-y-0.5">
              {(combos.data ?? []).map((c) => (
                <li key={c.name}>
                  <button
                    role="option"
                    aria-selected={!isNew && selected === c.name}
                    onClick={() => {
                      setIsNew(false);
                      setSelected(c.name);
                    }}
                    className={cn(
                      "flex w-full flex-col rounded-lg px-2.5 py-2 text-left transition-colors",
                      !isNew && selected === c.name ? "bg-surface-2 text-fg" : "text-muted hover:bg-surface-2/60 hover:text-fg",
                    )}
                  >
                    <span className="truncate font-mono text-[12.5px]">{c.name}</span>
                    <span className="text-[11.5px] text-faint">
                      {c.strategy} · {c.targets.length} {c.targets.length === 1 ? "target" : "targets"}
                    </span>
                  </button>
                </li>
              ))}
              {isNew && (
                <li>
                  <span className="flex w-full rounded-lg bg-surface-2 px-2.5 py-2 font-mono text-[12.5px] text-fg">new combo…</span>
                </li>
              )}
            </ul>
          </Card>
          {current && (
            <ComboEditor
              key={isNew ? "__new" : current.name}
              initial={current}
              isNew={isNew}
              models={models.data ?? []}
              modelsLoading={models.isLoading}
              onSaved={(c) => {
                setIsNew(false);
                setSelected(c.name);
              }}
              onDeleted={() => {
                setIsNew(false);
                setSelected(null);
              }}
              onCancelNew={() => setIsNew(false)}
            />
          )}
        </div>
      )}
    </>
  );
}

function ComboEditor({
  initial,
  isNew,
  models,
  modelsLoading,
  onSaved,
  onDeleted,
  onCancelNew,
}: {
  initial: Combo;
  isNew: boolean;
  models: ModelEntry[];
  modelsLoading: boolean;
  onSaved: (c: Combo) => void;
  onDeleted: () => void;
  onCancelNew: () => void;
}) {
  const id = useId();
  const qc = useQueryClient();
  const toast = useToast();
  const [draft, setDraft] = useState<Combo>(() => structuredClone(initial));
  const [confirmDel, setConfirmDel] = useState(false);
  const [test, setTest] = useState<ComboTest | null>(null);
  const dirty = isNew || JSON.stringify(draft) !== JSON.stringify(initial);

  const nameErr =
    draft.name && !NAME_RE.test(draft.name)
      ? "Lowercase letters, digits, '-', '_' or '.'; up to 64 characters."
      : draft.name.startsWith("hub")
        ? "Names starting with 'hub' are reserved for profiles."
        : null;

  const invalidate = () => {
    void qc.invalidateQueries({ queryKey: qk.combos });
    void qc.invalidateQueries({ queryKey: qk.models });
  };
  const save = useMutation({
    mutationFn: (c: Combo) => (isNew ? api.createCombo(c) : api.updateCombo(initial.name, c)),
    onSuccess: (c) => {
      invalidate();
      toast({ tone: "success", title: `Saved ${c.name}` });
      onSaved(c);
    },
    onError: (e) => toast({ tone: "error", title: "Couldn’t save the combo", description: e instanceof Error ? e.message : String(e) }),
  });
  const del = useMutation({
    mutationFn: () => api.deleteCombo(initial.name),
    onSuccess: () => {
      invalidate();
      toast({ tone: "success", title: `Deleted ${initial.name}` });
      onDeleted();
    },
    onError: (e) => toast({ tone: "error", title: "Couldn’t delete", description: e instanceof Error ? e.message : String(e) }),
  });
  const runTest = useMutation({
    mutationFn: () => api.testCombo(initial.name),
    onSuccess: setTest,
    onError: (e) => toast({ tone: "error", title: "Test failed", description: e instanceof Error ? e.message : String(e) }),
  });

  const items: ComboItem[] = useMemo(
    () =>
      models
        .filter((m) => m.provider !== "hub" && m.provider !== "combo")
        .filter((m) => !draft.targets.some((t) => t.target === m.id))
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
    [models, draft.targets],
  );
  const byId = useMemo(() => new Map(models.map((m) => [m.id, m])), [models]);
  const setTargets = (targets: ComboTarget[]) => setDraft((d) => ({ ...d, targets }));
  const strategy = STRATEGIES.find((s) => s.value === draft.strategy) ?? STRATEGIES[0];

  return (
    <div className="space-y-3">
      <Card className="space-y-4 px-5 py-4">
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label="Model name" htmlFor={`${id}-name`} error={nameErr} hint="What clients send as `model`.">
            <div className="flex items-center gap-1.5">
              <Input
                id={`${id}-name`}
                value={draft.name}
                placeholder="my-coder"
                autoFocus={isNew}
                className="font-mono"
                onChange={(e) => setDraft((d) => ({ ...d, name: e.target.value.toLowerCase().trim() }))}
              />
              {!isNew && <CopyButton value={initial.name} label="Copy model name" />}
            </div>
          </Field>
          <Field label="Description" htmlFor={`${id}-desc`}>
            <Input
              id={`${id}-desc`}
              value={draft.description ?? ""}
              placeholder="Team default for coding agents"
              onChange={(e) => setDraft((d) => ({ ...d, description: e.target.value }))}
            />
          </Field>
        </div>
        <div className="space-y-1.5">
          <Segmented
            label="Strategy"
            value={draft.strategy}
            onChange={(v) => setDraft((d) => ({ ...d, strategy: v }))}
            options={STRATEGIES.map((s) => ({ value: s.value, label: s.label }))}
          />
          <p className="text-[12px] text-faint">{strategy.help}</p>
        </div>
      </Card>

      <Card className="overflow-hidden">
        <div className="border-b border-line bg-surface-2/40 px-4 py-2.5 text-[13px] font-medium">Targets (in order)</div>
        <TargetRows
          targets={draft.targets}
          byId={byId}
          weights={draft.strategy === "round-robin"}
          classes={draft.strategy === "decision"}
          onChange={setTargets}
        />
        <div className="px-4 pb-3">
          <Combobox
            label="Add a target"
            placeholder={modelsLoading ? "Loading models…" : "Add a model — type to search provider/model"}
            items={items}
            onSelect={(v) => setTargets([...draft.targets, { target: v, weight: 1 }])}
          />
        </div>
      </Card>

      {test && (
        <div
          role="status"
          className={cn(
            "flex items-start gap-2.5 rounded-xl border px-4 py-3 text-[12.5px]",
            test.ok ? "border-good/30 bg-good/6" : "border-bad/30 bg-bad/6",
          )}
        >
          {test.ok ? <CheckCircle2 className="mt-0.5 size-4 text-good" /> : <TriangleAlert className="mt-0.5 size-4 text-bad" />}
          <div className="min-w-0">
            {test.ok ? (
              <p>
                Answered by <span className="font-mono">{test.answered_by}</span>
                {test.attempts && test.attempts > 1 ? ` after ${test.attempts} attempts` : ""} in {test.latency_ms} ms
                {test.reply && <span className="text-muted"> · “{test.reply}”</span>}
              </p>
            ) : (
              <p className="break-words text-bad">
                HTTP {test.status}: {test.error}
              </p>
            )}
          </div>
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        {!isNew && (
          <Button variant="ghost" className="hover:text-bad" onClick={() => setConfirmDel(true)}>
            <Trash2 /> Delete
          </Button>
        )}
        {!isNew && (
          <Button variant="outline" loading={runTest.isPending} disabled={dirty} onClick={() => runTest.mutate()} title={dirty ? "Save first" : "Send a tiny request (8 tokens) through this combo"}>
            <FlaskConical /> Test
          </Button>
        )}
        <span className="flex-1" />
        {isNew ? (
          <Button variant="ghost" onClick={onCancelNew}>
            Cancel
          </Button>
        ) : (
          dirty && (
            <Button variant="ghost" onClick={() => setDraft(structuredClone(initial))}>
              Discard
            </Button>
          )
        )}
        <Button
          variant="primary"
          loading={save.isPending}
          disabled={!dirty || !draft.name || !!nameErr || draft.targets.length === 0}
          onClick={() => save.mutate({ ...draft, description: draft.description?.trim() || undefined })}
        >
          {isNew ? "Create combo" : "Save changes"}
        </Button>
      </div>

      <ConfirmDialog
        open={confirmDel}
        onClose={() => setConfirmDel(false)}
        title={`Delete ${initial.name}?`}
        description="Clients sending this model name will get an error."
        loading={del.isPending}
        onConfirm={() => del.mutate(undefined, { onSettled: () => setConfirmDel(false) })}
      />
    </div>
  );
}

function TargetRows({
  targets,
  byId,
  weights,
  classes,
  onChange,
}: {
  targets: ComboTarget[];
  byId: Map<string, ModelEntry>;
  weights: boolean;
  classes: boolean;
  onChange: (t: ComboTarget[]) => void;
}) {
  const [drag, setDrag] = useState<number | null>(null);
  const [over, setOver] = useState<number | null>(null);
  if (targets.length === 0) return <p className="px-4 pt-3 pb-2 text-[12.5px] text-faint">No targets yet. Add at least one model below.</p>;
  return (
    <ul className="@container px-2 pt-2 pb-2">
      {targets.map((t, i) => {
        const m = byId.get(t.target);
        const provider = t.target.split("/")[0];
        return (
          <li
            key={t.target}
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
            <span className="min-w-0 flex-1 truncate font-mono text-[12.5px]">{t.target}</span>
            {m ? (
              <span className="hidden items-center gap-2 text-[11.5px] text-faint @lg:flex">
                <span>{fmtContext(m.context)} ctx</span>
                <span className="tabular">{m.input_per_mtok === 0 ? "free" : `${fmtUsd(m.input_per_mtok)} / ${fmtUsd(m.output_per_mtok)}`}</span>
                {!m.available && <Badge tone="warn">no key</Badge>}
              </span>
            ) : (
              <Badge tone="outline">custom</Badge>
            )}
            {weights && (
              <label className="flex items-center gap-1 text-[11.5px] text-faint">
                weight
                <Input
                  type="number"
                  min={1}
                  max={100}
                  aria-label={`Weight of ${t.target}`}
                  value={t.weight}
                  onChange={(e) =>
                    onChange(targets.map((x, j) => (j === i ? { ...x, weight: Math.min(100, Math.max(1, Math.round(Number(e.target.value) || 1))) } : x)))
                  }
                  className="h-7 w-14 text-[12px] tabular"
                />
              </label>
            )}
            {classes && (
              <Segmented
                label={`Class of ${t.target}`}
                value={t.class ?? "hard"}
                onChange={(v) => onChange(targets.map((x, j) => (j === i ? { ...x, class: v } : x)))}
                options={[
                  { value: "easy", label: "easy" },
                  { value: "hard", label: "hard" },
                ]}
              />
            )}
            <div className="flex items-center opacity-60 group-focus-within:opacity-100 group-hover:opacity-100">
              <Button size="icon-sm" variant="ghost" aria-label={`Move ${t.target} up`} disabled={i === 0} onClick={() => onChange(move(targets, i, i - 1))}>
                <ArrowUp />
              </Button>
              <Button size="icon-sm" variant="ghost" aria-label={`Move ${t.target} down`} disabled={i === targets.length - 1} onClick={() => onChange(move(targets, i, i + 1))}>
                <ArrowDown />
              </Button>
              <Button size="icon-sm" variant="ghost" aria-label={`Remove ${t.target}`} onClick={() => onChange(targets.filter((_, j) => j !== i))} className="hover:text-bad">
                <X />
              </Button>
            </div>
          </li>
        );
      })}
    </ul>
  );
}
