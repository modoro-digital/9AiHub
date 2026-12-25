// Decision router settings (ADR-017, experimental, off by default).
import { useEffect, useId, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { FlaskConical } from "lucide-react";
import { api } from "@/lib/api";
import { qk, useDecision } from "@/lib/queries";
import type { DecisionConfig, DecisionDoc, DecisionProvider, DecisionTest } from "@/lib/types";
import { fmtInt, fmtUsd } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, ErrorState, Field, Input, Segmented, Skeleton, Switch } from "@/components/ui/primitives";
import { useToast } from "@/components/ui/overlay";

const CHOICES: { value: DecisionProvider; label: string }[] = [
  { value: "ollaya", label: "Ollaya (local)" },
  { value: "openai-chat", label: "Any chat model" },
  { value: "jev", label: "Jev (hosted)" },
  { value: "openrouter-jev", label: "Jev via OpenRouter" },
];

const SAMPLE = "Rename the variable `x` to `count` in src/main.rs.";

/** Settings card: enable the decision router, pick a decider, test it. */
export function DecisionSection() {
  const q = useDecision();
  const qc = useQueryClient();
  const toast = useToast();
  const id = useId();
  const [draft, setDraft] = useState<DecisionConfig | null>(null);
  const [key, setKey] = useState("");
  const [prompt, setPrompt] = useState(SAMPLE);
  const [result, setResult] = useState<DecisionTest | null>(null);

  useEffect(() => {
    if (q.data && !draft) setDraft(structuredClone(q.data.config));
  }, [q.data, draft]);

  const onDoc = (d: DecisionDoc) => {
    qc.setQueryData(qk.decision, d);
    setDraft(structuredClone(d.config));
  };
  const fail = (title: string) => (e: unknown) => toast({ tone: "error", title, description: e instanceof Error ? e.message : String(e) });

  const save = useMutation({
    mutationFn: api.saveDecision,
    onSuccess: (d) => {
      onDoc(d);
      toast({ tone: "success", title: "Decision router saved" });
    },
    onError: fail("Couldn’t save the decision router"),
  });
  const saveKey = useMutation({
    mutationFn: api.setDecisionKey,
    onSuccess: (d) => {
      onDoc(d);
      setKey("");
      toast({ tone: "success", title: "Key stored in the secret store" });
    },
    onError: fail("Couldn’t store the key"),
  });
  const dropKey = useMutation({ mutationFn: api.deleteDecisionKey, onSuccess: onDoc, onError: fail("Couldn’t remove the key") });
  const test = useMutation({
    mutationFn: () => api.testDecision({ prompt, config: draft ?? undefined }),
    onSuccess: setResult,
    onError: fail("Test failed"),
  });

  const doc = q.data;
  const preset = doc?.presets.find((p) => p.id === draft?.provider);
  const dirty = !!draft && !!doc && JSON.stringify(draft) !== JSON.stringify(doc.config);
  const set = (patch: Partial<DecisionConfig>) => setDraft((d) => (d ? { ...d, ...patch } : d));

  return (
    <Card>
      <div className="flex items-start justify-between gap-4 border-b border-line px-5 py-3.5">
        <div>
          <h2 className="flex items-center gap-2 text-[13.5px] font-semibold">
            Decision router <Badge tone="warn">Experimental</Badge>
          </h2>
          <p className="mt-0.5 text-[12.5px] text-faint">
            For combos with the <span className="font-mono">decision</span> strategy: a small model labels the task easy or hard once per
            session; easy work goes to cheap targets, hard work (and any doubt, error or timeout) to strong ones.
          </p>
        </div>
        {draft && <Switch label="Enable the decision router" checked={draft.enabled} onChange={(v) => set({ enabled: v })} />}
      </div>

      {q.isLoading || (!draft && !q.isError) ? (
        <Skeleton className="m-5 h-28" />
      ) : q.isError ? (
        <ErrorState error={q.error} onRetry={() => q.refetch()} className="m-5" />
      ) : (
        draft &&
        doc && (
          <div className="space-y-4 px-5 py-4">
            <div className="space-y-1.5">
              <Segmented label="Decider" value={draft.provider} onChange={(v) => set({ provider: v, base_url: undefined, model: undefined })} options={CHOICES} />
              {preset && (
                <p className="text-[12px] text-faint">
                  {preset.hosted ? (
                    <>
                      Hosted: only an excerpt of the latest user message is sent, masked by Secret Shield; requests with{" "}
                      <span className="font-mono">x-9aihub-shield: off</span> are never sent.{" "}
                      {preset.input_per_mtok > 0 && <>About {fmtUsd(preset.input_per_mtok)} per 1M input tokens. </>}
                    </>
                  ) : (
                    <>Runs on this computer; nothing leaves it. </>
                  )}
                  <a className="text-accent underline-offset-2 hover:underline" href={preset.docs} target="_blank" rel="noreferrer">
                    Docs
                  </a>
                </p>
              )}
            </div>

            <div className="grid gap-3 md:grid-cols-2">
              <Field label="Base URL" htmlFor={`${id}-url`} hint={`Empty = ${preset?.base_url ?? "preset default"}`}>
                <Input
                  id={`${id}-url`}
                  value={draft.base_url ?? ""}
                  placeholder={preset?.base_url}
                  onChange={(e) => set({ base_url: e.target.value || undefined })}
                  className="font-mono text-[12.5px]"
                />
              </Field>
              <Field label="Model" htmlFor={`${id}-model`} hint={`Empty = ${preset?.model ?? "preset default"}`}>
                <Input
                  id={`${id}-model`}
                  value={draft.model ?? ""}
                  placeholder={preset?.model}
                  onChange={(e) => set({ model: e.target.value || undefined })}
                  className="font-mono text-[12.5px]"
                />
              </Field>
              <Field label="Timeout" htmlFor={`${id}-to`} hint="50–5000 ms; on timeout the strong targets go first.">
                <Input
                  id={`${id}-to`}
                  type="number"
                  min={50}
                  max={5000}
                  value={draft.timeout_ms}
                  onChange={(e) => set({ timeout_ms: Math.round(Number(e.target.value) || 0) })}
                  className="h-8 w-[110px] text-right tabular"
                  aria-invalid={draft.timeout_ms < 50 || draft.timeout_ms > 5000}
                />
              </Field>
              <Field label="Minimum confidence for “easy”" htmlFor={`${id}-mc`} hint="Below it the strong targets go first.">
                <Input
                  id={`${id}-mc`}
                  type="number"
                  min={0}
                  max={1}
                  step={0.05}
                  value={draft.min_confidence}
                  onChange={(e) => set({ min_confidence: Number(e.target.value) })}
                  className="h-8 w-[110px] text-right tabular"
                  aria-invalid={!(draft.min_confidence >= 0 && draft.min_confidence <= 1)}
                />
              </Field>
            </div>

            {preset?.needs_key || draft.provider === "openai-chat" ? (
              <div className="flex flex-wrap items-end gap-2">
                <Field
                  label="API key"
                  htmlFor={`${id}-key`}
                  className="min-w-[260px] flex-1"
                  hint={
                    doc.has_key
                      ? "A key is stored in the secret store."
                      : draft.provider === "openrouter-jev"
                        ? "Optional: your OpenRouter account key is used when none is stored."
                        : preset?.needs_key
                          ? "Required. Stored in the secret store, never in config.toml."
                          : "Optional, for chat APIs that need one."
                  }
                >
                  <Input id={`${id}-key`} type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} />
                </Field>
                <Button size="sm" variant="outline" disabled={!key.trim()} loading={saveKey.isPending} onClick={() => saveKey.mutate(key.trim())}>
                  Store key
                </Button>
                {doc.has_key && (
                  <Button size="sm" variant="ghost" loading={dropKey.isPending} onClick={() => dropKey.mutate()}>
                    Remove
                  </Button>
                )}
              </div>
            ) : null}

            <div className="space-y-2 rounded-lg border border-line/70 p-3">
              <Field label="Test prompt" htmlFor={`${id}-p`} hint="Sends this one prompt to the decider with the settings above (saved or not).">
                <Input id={`${id}-p`} value={prompt} onChange={(e) => setPrompt(e.target.value)} />
              </Field>
              <div className="flex flex-wrap items-center gap-3">
                <Button size="sm" variant="outline" loading={test.isPending} onClick={() => test.mutate()}>
                  {!test.isPending && <FlaskConical aria-hidden />}
                  Test
                </Button>
                {result && (
                  <p role="status" className={cn("text-[12.5px]", result.ok ? "text-fg" : "text-warn")}>
                    {result.class && <Badge tone={result.class === "easy" ? "good" : "accent"}>{result.class}</Badge>} {result.note}
                    {result.cost_usd > 0 && <span className="text-faint"> · {fmtUsd(result.cost_usd, { precise: true })}</span>}
                  </p>
                )}
              </div>
            </div>

            <dl className="grid grid-cols-3 gap-x-6 gap-y-2 text-[12.5px] md:grid-cols-6">
              <Stat k="Calls" v={fmtInt(doc.stats.calls)} />
              <Stat k="Easy" v={fmtInt(doc.stats.easy)} />
              <Stat k="Hard" v={fmtInt(doc.stats.hard)} />
              <Stat k="Reused" v={fmtInt(doc.stats.reused)} />
              <Stat k="Failed" v={fmtInt(doc.stats.failures)} />
              <Stat k="Cost" v={fmtUsd(doc.stats.cost_usd, { precise: true })} />
            </dl>

            <div className="flex justify-end gap-2">
              {dirty && (
                <Button variant="ghost" size="sm" onClick={() => setDraft(structuredClone(doc.config))}>
                  Discard
                </Button>
              )}
              <Button variant="primary" size="sm" disabled={!dirty} loading={save.isPending} onClick={() => save.mutate(draft)}>
                Save
              </Button>
            </div>
          </div>
        )
      )}
    </Card>
  );
}

function Stat({ k, v }: { k: string; v: string }) {
  return (
    <div className="min-w-0">
      <dt className="text-faint">{k}</dt>
      <dd className="mt-0.5 truncate tabular text-fg">{v}</dd>
    </div>
  );
}
