import { useState, type ReactNode } from "react";
import { AlertTriangle, Check, Copy, CornerDownRight, Pencil, RefreshCw, Repeat2, Shuffle } from "lucide-react";
import { ProviderLogo } from "@/components/common";
import { Button } from "@/components/ui/primitives";
import { fmtInt, fmtMs, fmtUsd } from "@/lib/format";
import { cn, copyText } from "@/lib/utils";
import { Markdown } from "./Markdown";
import type { ChatMessage } from "./types";

/** Hover tooltip (CSS only). */
export function Tip({ children, tip, side = "top" }: { children: ReactNode; tip: ReactNode; side?: "top" | "bottom" }) {
  return (
    <span className="group/tip relative inline-flex">
      {children}
      <span
        role="tooltip"
        className={cn(
          "pointer-events-none absolute left-1/2 z-50 w-max max-w-[280px] -translate-x-1/2 rounded-lg bg-elevated px-2.5 py-1.5 text-left text-[11.5px] leading-snug font-normal text-muted opacity-0 shadow-pop transition-opacity delay-150 duration-150 group-hover/tip:opacity-100 group-focus-within/tip:opacity-100",
          side === "top" ? "bottom-full mb-1.5" : "top-full mt-1.5",
        )}
      >
        {tip}
      </span>
    </span>
  );
}

function IconAction({ label, onClick, children }: { label: string; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className="grid size-7 place-items-center rounded-md text-faint transition-colors hover:bg-surface-2 hover:text-fg [&_svg]:size-3.5"
    >
      {children}
    </button>
  );
}

function CopyAction({ text }: { text: string }) {
  const [done, setDone] = useState(false);
  return (
    <IconAction
      label={done ? "Copied" : "Copy message"}
      onClick={async () => {
        if (await copyText(text)) {
          setDone(true);
          setTimeout(() => setDone(false), 1400);
        }
      }}
    >
      {done ? <Check className="text-good" /> : <Copy />}
    </IconAction>
  );
}

/* ---------------- User ---------------- */
export function UserMessage({
  msg,
  editable,
  onEdit,
}: {
  msg: ChatMessage;
  editable: boolean;
  onEdit: (text: string) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(msg.content);
  return (
    <div className="group relative flex flex-col items-end gap-1.5">
      {!!msg.images?.length && (
        <div className="flex flex-wrap justify-end gap-2">
          {msg.images.map((src, i) => (
            <img
              key={i}
              src={src}
              alt={`Attachment ${i + 1}`}
              className="max-h-44 max-w-[260px] rounded-xl border border-line object-cover shadow-sm"
            />
          ))}
        </div>
      )}
      {editing ? (
        <div className="w-full max-w-[min(620px,88%)] rounded-2xl border border-accent/50 bg-surface p-2 ring-3 ring-accent/15">
          <textarea
            autoFocus
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                if (draft.trim()) {
                  setEditing(false);
                  onEdit(draft.trim());
                }
              } else if (e.key === "Escape") {
                e.stopPropagation();
                setEditing(false);
                setDraft(msg.content);
              }
            }}
            rows={Math.min(10, Math.max(2, draft.split("\n").length))}
            className="w-full resize-none bg-transparent px-2 py-1 text-[14px] leading-relaxed text-fg outline-none focus-visible:outline-none"
            aria-label="Edit message"
          />
          <div className="flex justify-end gap-2 pt-1">
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                setEditing(false);
                setDraft(msg.content);
              }}
            >
              Cancel
            </Button>
            <Button
              size="sm"
              variant="primary"
              disabled={!draft.trim()}
              onClick={() => {
                setEditing(false);
                onEdit(draft.trim());
              }}
            >
              Save & resend
            </Button>
          </div>
        </div>
      ) : (
        msg.content && (
          <div className="max-w-[min(620px,88%)] rounded-2xl rounded-br-md bg-surface-2 px-4 py-2.5 text-[14px] leading-relaxed whitespace-pre-wrap text-fg shadow-[inset_0_0_0_1px_var(--c-line)]">
            {msg.content}
          </div>
        )
      )}
      {!editing && (
        <div className="absolute right-full bottom-0 mr-1.5 flex gap-0.5 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
          {msg.content && <CopyAction text={msg.content} />}
          {editable && (
            <IconAction
              label="Edit and resend"
              onClick={() => {
                setDraft(msg.content);
                setEditing(true);
              }}
            >
              <Pencil />
            </IconAction>
          )}
        </div>
      )}
    </div>
  );
}

/* ---------------- Assistant ---------------- */
function Dot() {
  return <span className="text-faint/50">·</span>;
}

function Footer({ msg, isLast, onRegenerate }: { msg: ChatMessage; isLast: boolean; onRegenerate: () => void }) {
  const m = msg.meta;
  const route = m?.route ?? null;
  const fell = (m?.attempts ?? 1) > 1;
  return (
    <div className="mt-2.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-[11.5px] text-faint tabular">
      {route && (
        <Tip
          tip={
            <>
              Served by <span className="font-mono text-fg">{route}</span>
              {m?.requested && m.requested !== route && (
                <>
                  {" "}
                  for <span className="font-mono text-fg">{m.requested}</span>
                </>
              )}
            </>
          }
        >
          <span className="inline-flex items-center gap-1.5 rounded-md border border-line bg-surface/60 py-0.5 pr-1.5 pl-1 text-muted">
            <ProviderLogo id={route.split("/")[0]} size={15} />
            <span className="max-w-[260px] truncate font-mono text-[11px]">{route}</span>
          </span>
        </Tip>
      )}
      {fell && (
        <Tip
          tip={
            <>
              <span className="font-medium text-fg">Fell back after {m!.attempts! - 1} failed attempt{m!.attempts! > 2 ? "s" : ""}.</span>{" "}
              Earlier targets in <span className="font-mono">{m?.requested}</span> errored, were rate-limited or cooling
              down, so the hub moved on. Open Live for the full route trace.
            </>
          }
        >
          <span
            tabIndex={0}
            className="inline-flex items-center gap-1 rounded-md bg-warn/12 px-1.5 py-0.5 text-[11px] font-medium text-warn"
          >
            <Shuffle className="size-3" aria-hidden /> fell back · {m!.attempts}
          </span>
        </Tip>
      )}
      {m?.input_tokens !== undefined && (
        <>
          <span>
            <span className="text-muted">{fmtInt(m.input_tokens)}</span> in
          </span>
          <Dot />
          <span>
            <span className="text-muted">{fmtInt(m.output_tokens ?? 0)}</span> out
          </span>
        </>
      )}
      {m?.cost_usd !== undefined && (
        <>
          <Dot />
          <span className="text-muted">{fmtUsd(m.cost_usd, { precise: true })}</span>
        </>
      )}
      {m?.latency_ms !== undefined && (
        <>
          <Dot />
          <Tip tip={<>Total time{m.ttft_ms !== undefined ? <>; first token after {fmtMs(m.ttft_ms)}</> : null}</>}>
            <span>
              <span className="text-muted">{fmtMs(m.latency_ms)}</span>
              {m.ttft_ms !== undefined && <> · TTFT {fmtMs(m.ttft_ms)}</>}
            </span>
          </Tip>
        </>
      )}
      {msg.status === "stopped" && (
        <span className="rounded-md border border-line px-1.5 py-0.5 text-[10.5px] text-faint">stopped</span>
      )}
      <span className="ml-auto flex gap-0.5 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
        {msg.content && <CopyAction text={msg.content} />}
        {isLast && (
          <IconAction label="Regenerate" onClick={onRegenerate}>
            <RefreshCw />
          </IconAction>
        )}
      </span>
    </div>
  );
}

export function AssistantMessage({
  msg,
  isLast,
  onRegenerate,
  onTryAnother,
}: {
  msg: ChatMessage;
  isLast: boolean;
  onRegenerate: () => void;
  onTryAnother: () => void;
}) {
  const streaming = msg.status === "streaming";
  const provider = (msg.meta?.route ?? msg.meta?.requested ?? "hub").split("/")[0];
  return (
    <div className="group flex gap-3.5">
      <div className="pt-0.5">
        <ProviderLogo id={provider} size={26} className={cn(streaming && !msg.content && "animate-pulse-soft")} />
      </div>
      <div className="min-w-0 flex-1">
        {msg.status === "error" ? (
          <div role="alert" className="rounded-xl border border-bad/25 bg-bad/[0.06] px-4 py-3">
            <div className="flex items-start gap-2.5">
              <AlertTriangle className="mt-0.5 size-4 shrink-0 text-bad" aria-hidden />
              <div className="min-w-0 flex-1">
                <p className="text-[13px] font-medium text-fg">
                  {msg.meta?.requested ? (
                    <>
                      <span className="font-mono text-[12.5px]">{msg.meta.requested}</span> couldn’t answer
                    </>
                  ) : (
                    "Request failed"
                  )}
                </p>
                <p className="mt-1 font-mono text-[12px] leading-relaxed break-words text-muted">{msg.error}</p>
                <div className="mt-3 flex gap-2">
                  <Button size="sm" variant="primary" onClick={onTryAnother}>
                    <Repeat2 /> Try another model
                  </Button>
                  <Button size="sm" variant="outline" onClick={onRegenerate}>
                    <RefreshCw /> Retry
                  </Button>
                </div>
              </div>
            </div>
            {msg.content && (
              <div className="mt-3 border-t border-bad/15 pt-3 opacity-80">
                <Markdown text={msg.content} />
              </div>
            )}
          </div>
        ) : streaming && !msg.content ? (
          <div className="flex h-7 items-center gap-2 text-[13px] text-faint">
            <span className="flex gap-1">
              <span className="size-1.5 animate-bounce rounded-full bg-accent [animation-delay:-0.3s]" />
              <span className="size-1.5 animate-bounce rounded-full bg-accent/80 [animation-delay:-0.15s]" />
              <span className="size-1.5 animate-bounce rounded-full bg-accent/60" />
            </span>
            {msg.meta?.route ? (
              <span className="flex items-center gap-1">
                <CornerDownRight className="size-3.5" aria-hidden />
                <span className="font-mono text-[12px]">{msg.meta.route}</span>
              </span>
            ) : (
              <span>
                Routing via <span className="font-mono text-[12px]">{msg.meta?.requested}</span>…
              </span>
            )}
          </div>
        ) : (
          <Markdown text={msg.content} streaming={streaming} />
        )}
        {!streaming && msg.status !== "error" && <Footer msg={msg} isLast={isLast} onRegenerate={onRegenerate} />}
      </div>
    </div>
  );
}
