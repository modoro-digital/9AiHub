import { X } from "lucide-react";
import { ProviderLogo } from "@/components/common";
import { Switch } from "@/components/ui/primitives";
import { fmtContext, fmtInt, fmtUsd } from "@/lib/format";
import { fmtPrice, type PickerModel } from "./catalog";
import type { Conversation } from "./types";

function Section({ title, children, aside }: { title: string; children: React.ReactNode; aside?: React.ReactNode }) {
  return (
    <section className="border-b border-line px-4 py-4 last:border-b-0">
      <div className="mb-2.5 flex items-center justify-between">
        <h3 className="text-[12px] font-medium text-fg">{title}</h3>
        {aside}
      </div>
      {children}
    </section>
  );
}

const CAP_LABEL: Record<string, string> = {
  vision: "Vision",
  tools: "Tools",
  streaming: "Streaming",
  thinking: "Reasoning",
  prompt_cache: "Prompt cache",
};

export function SettingsPanel({
  conv,
  model,
  onChange,
  onClose,
}: {
  conv: Conversation;
  model: PickerModel | undefined;
  onChange: (patch: Partial<Conversation>) => void;
  onClose: () => void;
}) {
  const totals = conv.messages.reduce(
    (a, m) => ({
      inTok: a.inTok + (m.meta?.input_tokens ?? 0),
      outTok: a.outTok + (m.meta?.output_tokens ?? 0),
      cost: a.cost + (m.meta?.cost_usd ?? 0),
    }),
    { inTok: 0, outTok: 0, cost: 0 },
  );
  const temp = conv.temperature;
  return (
    <aside
      aria-label="Chat settings"
      className="flex w-[300px] shrink-0 animate-slide-in flex-col border-l border-line bg-surface/40"
    >
      <div className="flex h-14 items-center justify-between border-b border-line px-4">
        <h2 className="text-[13px] font-semibold">Chat settings</h2>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close settings"
          className="grid size-7 place-items-center rounded-md text-faint hover:bg-surface-2 hover:text-fg"
        >
          <X className="size-4" />
        </button>
      </div>
      <div className="flex-1 overflow-y-auto">
        {model && (
          <Section title="Model">
            <div className="flex items-center gap-2.5">
              <ProviderLogo id={model.provider} name={model.providerName} size={30} />
              <div className="min-w-0 leading-tight">
                <p className="truncate text-[13px] font-medium">{model.isProfile ? model.id : model.label}</p>
                <p className="truncate text-[11.5px] text-faint">{model.isProfile ? model.sub : model.providerName}</p>
              </div>
            </div>
            {!model.isProfile && (
              <dl className="mt-3 grid grid-cols-3 gap-2 text-[11px]">
                {[
                  ["Context", fmtContext(model.context)],
                  ["Input", `${fmtPrice(model.input_per_mtok)}/M`],
                  ["Output", `${fmtPrice(model.output_per_mtok)}/M`],
                ].map(([k, v]) => (
                  <div key={k} className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
                    <dt className="text-faint">{k}</dt>
                    <dd className="mt-0.5 font-medium text-fg tabular">{v}</dd>
                  </div>
                ))}
              </dl>
            )}
            {!!model.caps?.length && (
              <div className="mt-2.5 flex flex-wrap gap-1">
                {model.caps.map((c) => (
                  <span key={c} className="rounded-md border border-line px-1.5 py-0.5 text-[10.5px] text-muted">
                    {CAP_LABEL[c] ?? c}
                  </span>
                ))}
              </div>
            )}
          </Section>
        )}
        <Section title="System prompt">
          <textarea
            value={conv.system}
            onChange={(e) => onChange({ system: e.target.value })}
            placeholder="You are a concise senior engineer…"
            rows={6}
            aria-label="System prompt"
            className="w-full resize-y rounded-lg border border-line bg-bg/60 px-3 py-2 text-[12.5px] leading-relaxed text-fg outline-none placeholder:text-faint focus:border-accent focus:ring-3 focus:ring-accent/20 focus-visible:outline-none"
          />
        </Section>
        <Section
          title="Temperature"
          aside={
            <label className="flex items-center gap-2 text-[11.5px] text-faint">
              Custom
              <Switch
                size="sm"
                label="Custom temperature"
                checked={temp !== null}
                onChange={(on) => onChange({ temperature: on ? 0.7 : null })}
              />
            </label>
          }
        >
          {temp === null ? (
            <p className="text-[12px] text-faint">Uses the model’s default.</p>
          ) : (
            <div className="flex items-center gap-3">
              <input
                type="range"
                min={0}
                max={2}
                step={0.05}
                value={temp}
                onChange={(e) => onChange({ temperature: Number(e.target.value) })}
                aria-label="Temperature"
                className="flex-1 accent-[var(--c-accent)]"
              />
              <span className="w-9 text-right font-mono text-[12px] text-fg tabular">{temp.toFixed(2)}</span>
            </div>
          )}
        </Section>
        <Section title="Max output tokens">
          <input
            type="number"
            min={1}
            max={model?.isProfile ? undefined : 1_000_000}
            value={conv.max_tokens ?? ""}
            placeholder="Model default"
            onChange={(e) => {
              const n = parseInt(e.target.value, 10);
              onChange({ max_tokens: Number.isFinite(n) && n > 0 ? n : null });
            }}
            aria-label="Max output tokens"
            className="h-8.5 w-full rounded-lg border border-line bg-bg/60 px-3 text-[12.5px] text-fg tabular outline-none placeholder:text-faint focus:border-accent focus:ring-3 focus:ring-accent/20 focus-visible:outline-none"
          />
        </Section>
        <Section title="This chat">
          <dl className="space-y-1.5 text-[12px]">
            <div className="flex justify-between">
              <dt className="text-faint">Messages</dt>
              <dd className="tabular">{conv.messages.length}</dd>
            </div>
            <div className="flex justify-between">
              <dt className="text-faint">Tokens in / out</dt>
              <dd className="tabular">
                {fmtInt(totals.inTok)} / {fmtInt(totals.outTok)}
              </dd>
            </div>
            <div className="flex justify-between">
              <dt className="text-faint">Spend</dt>
              <dd className="tabular">{fmtUsd(totals.cost, { precise: true })}</dd>
            </div>
          </dl>
        </Section>
      </div>
    </aside>
  );
}
