import { useEffect, useId, useState, type FormEvent } from "react";
import { Eye, EyeOff, Plus, X } from "lucide-react";
import type { CustomWire, ProviderView } from "@/lib/types";
import { useCustomProviderMutations } from "@/lib/queries";
import { Button, Field, Input, Segmented } from "@/components/ui/primitives";
import { Dialog, useToast } from "@/components/ui/overlay";
import { ProviderLogo } from "@/components/common";

interface ModelRow {
  id: string;
  context: string;
  input: string;
  output: string;
}

const emptyRow = (): ModelRow => ({ id: "", context: "", input: "", output: "" });

/** Mirrors the server's slug rule (crates/hub-server/src/custom.rs). */
export function customId(name: string): string {
  const slug =
    name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+/, "")
      .slice(0, 40)
      .replace(/-+$/, "") || "endpoint";
  return `custom-${slug}`;
}

const PLACEHOLDER: Record<CustomWire, { name: string; url: string; model: string; path: string }> = {
  "openai-chat": { name: "LM Studio", url: "http://localhost:1234/v1", model: "qwen3-coder-30b", path: "/v1/chat/completions" },
  "anthropic-messages": { name: "Company gateway", url: "https://llm-gateway.example.com", model: "claude-sonnet", path: "/v1/messages" },
};

export function AddCompatibleDialog({
  open,
  onClose,
  initialWire,
  existing,
  onCreated,
}: {
  open: boolean;
  onClose: () => void;
  initialWire: CustomWire;
  existing: ProviderView[];
  onCreated: (id: string) => void;
}) {
  const id = useId();
  const { create } = useCustomProviderMutations();
  const toast = useToast();
  const [wire, setWire] = useState<CustomWire>(initialWire);
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [key, setKey] = useState("");
  const [show, setShow] = useState(false);
  const [rows, setRows] = useState<ModelRow[]>([emptyRow()]);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      setWire(initialWire);
      setName("");
      setUrl("");
      setKey("");
      setShow(false);
      setRows([emptyRow()]);
      setErr(null);
      create.reset();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, initialWire]);

  const ph = PLACEHOLDER[wire];
  let previewId = customId(name || ph.name);
  for (let n = 2; existing.some((p) => p.id === previewId); n++) previewId = `${customId(name || ph.name)}-${n}`;
  const firstModel = rows.find((r) => r.id.trim())?.id.trim() || "<model>";

  const setRow = (i: number, patch: Partial<ModelRow>) => setRows((rs) => rs.map((r, j) => (j === i ? { ...r, ...patch } : r)));

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const models = rows.filter((r) => r.id.trim());
    if (!name.trim()) return setErr("Give the endpoint a name");
    if (!/^https?:\/\/[^/\s]+/.test(url.trim())) return setErr("Base URL must start with http:// or https://");
    if (models.length === 0) return setErr("Add at least one model id");
    const num = (s: string) => (s.trim() === "" ? undefined : Number(s));
    for (const r of models) {
      if (/\s/.test(r.id.trim())) return setErr(`Model id “${r.id.trim()}” must not contain spaces`);
      for (const v of [num(r.context), num(r.input), num(r.output)])
        if (v !== undefined && (!Number.isFinite(v) || v < 0)) return setErr(`Check the numbers for “${r.id.trim()}”`);
      if (num(r.context) === 0) return setErr(`Context for “${r.id.trim()}” must be > 0`);
    }
    setErr(null);
    create.mutate(
      {
        name: name.trim(),
        wire,
        base_url: url.trim(),
        api_key: key.trim() || undefined,
        models: models.map((r) => ({
          id: r.id.trim(),
          context: num(r.context),
          input_per_mtok: num(r.input),
          output_per_mtok: num(r.output),
        })),
      },
      {
        onSuccess: (res) => {
          toast({ tone: "success", title: `${res.provider.name} added`, description: `Route as ${res.provider.id}/${models[0].id.trim()}` });
          onClose();
          onCreated(res.provider.id);
        },
      },
    );
  };

  const error = err ?? (create.isError ? (create.error instanceof Error ? create.error.message : String(create.error)) : null);

  return (
    <Dialog
      open={open}
      onClose={onClose}
      className="w-[min(600px,calc(100vw-32px))]"
      title="Add a compatible endpoint"
      description="Any server that speaks the OpenAI or Anthropic API: LM Studio, vLLM, LiteLLM, a company gateway…"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" form={`${id}-form`} loading={create.isPending}>
            Add endpoint
          </Button>
        </>
      }
    >
      <form id={`${id}-form`} onSubmit={submit} className="space-y-4">
        <div className="flex items-center justify-between gap-3">
          <Segmented<CustomWire>
            label="API format"
            value={wire}
            onChange={setWire}
            options={[
              { value: "openai-chat", label: "OpenAI-compatible" },
              { value: "anthropic-messages", label: "Anthropic-compatible" },
            ]}
          />
          <span className="truncate font-mono text-[11.5px] text-faint">POST …{ph.path}</span>
        </div>

        <div className="grid grid-cols-[1fr_1.3fr] gap-3">
          <Field label="Name" htmlFor={`${id}-name`}>
            <div className="flex items-center gap-2">
              <ProviderLogo id={previewId} name={name || ph.name} size={28} />
              <Input id={`${id}-name`} value={name} onChange={(e) => setName(e.target.value)} placeholder={ph.name} maxLength={64} autoFocus autoComplete="off" />
            </div>
          </Field>
          <Field label="Base URL" htmlFor={`${id}-url`}>
            <Input id={`${id}-url`} value={url} onChange={(e) => setUrl(e.target.value)} placeholder={ph.url} className="font-mono" spellCheck={false} />
          </Field>
        </div>

        <Field
          label={
            <>
              API key <span className="font-normal text-faint">(optional)</span>
            </>
          }
          htmlFor={`${id}-key`}
          hint="Leave empty for keyless local servers. Stored in your OS keychain, never in the provider file."
        >
          <div className="relative">
            <Input
              id={`${id}-key`}
              type={show ? "text" : "password"}
              value={key}
              onChange={(e) => setKey(e.target.value)}
              placeholder="sk-…"
              autoComplete="off"
              spellCheck={false}
              className="pr-9 font-mono"
            />
            <button
              type="button"
              onClick={() => setShow((s) => !s)}
              className="absolute top-1/2 right-1.5 grid size-6 -translate-y-1/2 place-items-center rounded text-faint hover:text-fg"
              aria-label={show ? "Hide key" : "Show key"}
            >
              {show ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
            </button>
          </div>
        </Field>

        <div>
          <div className="mb-1.5 flex items-center justify-between">
            <p className="text-[12.5px] font-medium">Models</p>
            <Button size="sm" variant="ghost" onClick={() => setRows((rs) => [...rs, emptyRow()])} disabled={rows.length >= 50}>
              <Plus /> Add model
            </Button>
          </div>
          <div className="overflow-hidden rounded-lg border border-line">
            <div className="grid grid-cols-[1fr_96px_76px_76px_28px] gap-2 bg-surface-2/60 px-2.5 py-1.5 text-[11px] text-faint">
              <span>Model id</span>
              <span>Context</span>
              <span>In $/M</span>
              <span>Out $/M</span>
              <span />
            </div>
            <div className="space-y-1.5 p-2.5">
              {rows.map((r, i) => (
                <div key={i} className="grid grid-cols-[1fr_96px_76px_76px_28px] items-center gap-2">
                  <Input aria-label={`Model ${i + 1} id`} value={r.id} onChange={(e) => setRow(i, { id: e.target.value })} placeholder={i === 0 ? ph.model : "model-id"} className="h-7.5 font-mono text-[12px]" spellCheck={false} />
                  <Input aria-label={`Model ${i + 1} context`} value={r.context} onChange={(e) => setRow(i, { context: e.target.value })} placeholder="128000" inputMode="numeric" className="h-7.5 text-[12px] tabular" />
                  <Input aria-label={`Model ${i + 1} input price`} value={r.input} onChange={(e) => setRow(i, { input: e.target.value })} placeholder="0" inputMode="decimal" className="h-7.5 text-[12px] tabular" />
                  <Input aria-label={`Model ${i + 1} output price`} value={r.output} onChange={(e) => setRow(i, { output: e.target.value })} placeholder="0" inputMode="decimal" className="h-7.5 text-[12px] tabular" />
                  <Button size="icon-sm" variant="ghost" aria-label={`Remove model ${i + 1}`} disabled={rows.length === 1} onClick={() => setRows((rs) => rs.filter((_, j) => j !== i))}>
                    <X />
                  </Button>
                </div>
              ))}
            </div>
          </div>
          <p className="mt-1.5 text-[12px] text-faint">
            Route as <code className="font-mono text-muted">{previewId}/{firstModel}</code>. Unlisted model ids pass through too; prices only feed cost
            tracking.
          </p>
        </div>

        {error && (
          <p role="alert" className="rounded-lg border border-bad/30 bg-bad/6 px-3 py-2 text-[12.5px] text-bad">
            {error}
          </p>
        )}
      </form>
    </Dialog>
  );
}
