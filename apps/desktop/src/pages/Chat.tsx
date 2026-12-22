// Chat: talk to any routed model through the local proxy (`/v1/chat/completions`).
// Lazy-loaded from App.tsx (markdown + highlight.js live in this chunk only).
import { useCallback, useEffect, useMemo, useRef, useState, type DragEvent } from "react";
import { ArrowRight, ImagePlus, MessageSquarePlus, PanelRight, Server, Sparkles } from "lucide-react";
import { ProviderLogo } from "@/components/common";
import { Button, Kbd, Skeleton } from "@/components/ui/primitives";
import { onAction, takePending } from "@/lib/actions";
import { fmtContext } from "@/lib/format";
import { navigate } from "@/lib/router";
import { cn, modKey } from "@/lib/utils";
import { costOf, fmtPrice, supportsVision, useCatalog, type Catalog, type PickerModel } from "@/components/chat/catalog";
import { Composer, imageFiles, imageToDataUrl } from "@/components/chat/Composer";
import { ConversationList } from "@/components/chat/ConversationList";
import { AssistantMessage, UserMessage } from "@/components/chat/Message";
import { ModelPicker } from "@/components/chat/ModelPicker";
import { ChatKeyPicker } from "@/components/chat/KeyPicker";
import { SettingsPanel } from "@/components/chat/SettingsPanel";
import { getLastModel, setLastModel, useConversations } from "@/components/chat/store";
import { ChatError, streamChat, type WireMessage } from "@/components/chat/stream";
import { newConversation, newId, titleFrom, type ChatMessage, type Conversation } from "@/components/chat/types";
import "@/components/chat/chat.css";

const SETTINGS_KEY = "9aihub.chat.settingsOpen";

const PROMPTS = [
  { title: "Write a rate limiter", body: "Write a token-bucket rate limiter in Rust with no dependencies." },
  { title: "Explain the profiles", body: "Explain the difference between hub/best, hub/balanced, hub/cheap and hub/free." },
  { title: "Review a diff", body: "Review this diff for bugs and edge cases:\n\n" },
  { title: "Draft a commit message", body: "Write a conventional commit message for these changes:\n\n" },
];

function toWire(conv: Conversation, history: ChatMessage[], vision: boolean): WireMessage[] {
  const out: WireMessage[] = [];
  if (conv.system.trim()) out.push({ role: "system", content: conv.system.trim() });
  for (const m of history) {
    if (m.role === "assistant") {
      if (m.status === "error" || !m.content) continue;
      out.push({ role: "assistant", content: m.content });
    } else if (m.images?.length && vision) {
      out.push({
        role: "user",
        content: [
          ...(m.content ? [{ type: "text" as const, text: m.content }] : []),
          ...m.images.map((url) => ({ type: "image_url" as const, image_url: { url } })),
        ],
      });
    } else {
      const note = m.images?.length ? `${m.content}\n\n[${m.images.length} image(s) omitted: model has no vision]` : m.content;
      out.push({ role: "user", content: note.trim() });
    }
  }
  return out;
}

export function ChatPage() {
  const store = useConversations();
  const catalog = useCatalog();
  const catalogRef = useRef<Catalog>(catalog);
  catalogRef.current = catalog;

  const [draft, setDraft] = useState<Conversation>(() => newConversation(getLastModel()));
  const [input, setInput] = useState("");
  const [images, setImages] = useState<string[]>([]);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [retryOnPick, setRetryOnPick] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(() => localStorage.getItem(SETTINGS_KEY) === "1");
  const [streamingId, setStreamingId] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);
  const ctrlRef = useRef<AbortController | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const stick = useRef(true);

  const conv: Conversation = useMemo(
    () => store.list?.find((c) => c.id === store.activeId) ?? draft,
    [store.list, store.activeId, draft],
  );
  const isDraft = conv === draft;
  const model = catalog.get(conv.model);
  const vision = supportsVision(model) && !!conv.model;
  const visionReason = !conv.model
    ? "Pick a model first"
    : `${model?.isProfile ? conv.model : (model?.label ?? conv.model)} can’t read images. Pick a model with the eye icon to attach screenshots or photos.`;
  const streaming = streamingId === conv.id;

  /** Apply a change to the visible conversation (draft or stored). */
  const patch = useCallback(
    (p: Partial<Conversation>) => {
      if (isDraft) setDraft((d) => ({ ...d, ...p }));
      else store.update(conv.id, (c) => ({ ...c, ...p }));
    },
    [isDraft, conv.id, store],
  );

  const newChat = useCallback(() => {
    ctrlRef.current = null;
    setDraft(newConversation(getLastModel() ?? conv.model));
    store.setActiveId(null);
    setInput("");
    setImages([]);
  }, [store, conv.model]);

  // ⌘K "New chat" and ⌘⇧O.
  useEffect(() => {
    if (takePending("new-chat")) newChat();
    return onAction((a) => a.type === "new-chat" && newChat());
  }, [newChat]);
  useEffect(() => {
    const on = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === "o") {
        e.preventDefault();
        newChat();
      } else if (e.key === "Escape" && ctrlRef.current && !e.defaultPrevented) {
        ctrlRef.current.abort();
      }
    };
    window.addEventListener("keydown", on);
    return () => window.removeEventListener("keydown", on);
  }, [newChat]);

  // Keep the view pinned to the bottom while streaming unless the user scrolled up.
  useEffect(() => {
    const el = scroller.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [conv.messages]);
  useEffect(() => {
    stick.current = true;
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [conv.id]);

  /** Stream an answer for `history` (which ends with a user message) into `base`. */
  const run = useCallback(
    async (base: Conversation, history: ChatMessage[], modelOverride?: string) => {
      const modelId = modelOverride ?? base.model;
      if (!modelId) return;
      const asst: ChatMessage = {
        id: newId(),
        role: "assistant",
        content: "",
        createdAt: Date.now(),
        status: "streaming",
        meta: { requested: modelId },
      };
      const start: Conversation = { ...base, model: modelId, messages: [...history, asst], updatedAt: Date.now() };
      store.upsert(start, { immediate: true });
      store.setActiveId(start.id);
      if (isDraft) setDraft(newConversation(modelId));

      const ctrl = new AbortController();
      ctrlRef.current = ctrl;
      setStreamingId(start.id);
      stick.current = true;

      const setAsst = (fn: (m: ChatMessage) => ChatMessage, immediate = false) =>
        store.update(
          start.id,
          (c) => ({ ...c, updatedAt: Date.now(), messages: c.messages.map((m) => (m.id === asst.id ? fn(m) : m)) }),
          { immediate },
        );

      const t0 = performance.now();
      let ttft: number | undefined;
      let text = "";
      let pending = "";
      let raf = 0;
      let usage: { input_tokens: number; output_tokens: number } | undefined;
      let route: string | null = null;
      let attempts: number | null = null;
      const flush = () => {
        raf = 0;
        if (!pending) return;
        text += pending;
        pending = "";
        const t = text;
        setAsst((m) => ({ ...m, content: t }));
      };
      const finalMeta = () => {
        const served = catalogRef.current.get(route ?? modelId);
        return {
          requested: modelId,
          route: route ?? undefined,
          attempts: attempts ?? undefined,
          input_tokens: usage?.input_tokens,
          output_tokens: usage?.output_tokens,
          cost_usd: usage ? costOf(served, usage.input_tokens, usage.output_tokens) : undefined,
          latency_ms: Math.round(performance.now() - t0),
          ttft_ms: ttft,
        };
      };

      try {
        const vis = supportsVision(catalogRef.current.get(modelId));
        await streamChat(
          {
            model: modelId,
            messages: toWire(start, history, vis),
            ...(start.temperature !== null ? { temperature: start.temperature } : {}),
            ...(start.max_tokens !== null ? { max_tokens: start.max_tokens } : {}),
          },
          ctrl.signal,
          {
            onStart: (info) => {
              route = info.route;
              attempts = info.attempts;
              setAsst((m) => ({ ...m, meta: { ...m.meta!, route: route ?? undefined, attempts: attempts ?? undefined } }));
            },
            onDelta: (d) => {
              if (ttft === undefined) ttft = Math.round(performance.now() - t0);
              pending += d;
              if (!raf) raf = requestAnimationFrame(flush);
            },
            onUsage: (u) => (usage = u),
          },
        );
        if (raf) cancelAnimationFrame(raf);
        flush();
        setAsst((m) => ({ ...m, content: text, status: "done", meta: finalMeta() }), true);
      } catch (e) {
        if (raf) cancelAnimationFrame(raf);
        flush();
        if (ctrl.signal.aborted) {
          setAsst((m) => ({ ...m, content: text, status: "stopped", meta: finalMeta() }), true);
        } else {
          const msg = e instanceof ChatError || e instanceof Error ? e.message : String(e);
          setAsst((m) => ({ ...m, content: text, status: "error", error: msg, meta: finalMeta() }), true);
        }
      } finally {
        if (ctrlRef.current === ctrl) ctrlRef.current = null;
        setStreamingId((s) => (s === start.id ? null : s));
      }
    },
    [store, isDraft],
  );

  const send = () => {
    const text = input.trim();
    if ((!text && !images.length) || streaming) return;
    if (!conv.model) {
      setPickerOpen(true);
      return;
    }
    const user: ChatMessage = {
      id: newId(),
      role: "user",
      content: text,
      images: images.length ? images : undefined,
      createdAt: Date.now(),
    };
    const base = conv.messages.length ? conv : { ...conv, title: titleFrom(text) };
    setInput("");
    setImages([]);
    void run(base, [...conv.messages, user]);
  };

  const lastUserIdx = conv.messages.map((m) => m.role).lastIndexOf("user");
  const regenerate = (modelOverride?: string) => {
    if (lastUserIdx < 0 || streaming) return;
    void run(conv, conv.messages.slice(0, lastUserIdx + 1), modelOverride);
  };
  const editLast = (text: string) => {
    if (lastUserIdx < 0 || streaming) return;
    const msgs = conv.messages.slice(0, lastUserIdx + 1);
    msgs[lastUserIdx] = { ...msgs[lastUserIdx], content: text };
    void run({ ...conv, title: lastUserIdx === 0 ? titleFrom(text) : conv.title }, msgs);
  };

  const pickModel = (id: string) => {
    setLastModel(id);
    patch({ model: id });
    if (retryOnPick) {
      setRetryOnPick(false);
      regenerate(id);
    }
  };

  const addFiles = async (files: File[]) => {
    if (!vision || !files.length) return;
    const urls = await Promise.all(files.slice(0, 6 - images.length).map(imageToDataUrl));
    setImages((xs) => [...xs, ...urls].slice(0, 6));
  };
  const onDrop = (e: DragEvent) => {
    e.preventDefault();
    setDragging(false);
    void addFiles(imageFiles(e.dataTransfer.files));
  };

  const toggleSettings = () => {
    setSettingsOpen((o) => {
      localStorage.setItem(SETTINGS_KEY, o ? "0" : "1");
      return !o;
    });
  };

  const noProviders = !catalog.loading && !catalog.error && !catalog.hasProviders;
  const empty = conv.messages.length === 0;

  const composer = (
    <Composer
      value={input}
      onChange={setInput}
      images={images}
      onImages={setImages}
      onSend={send}
      onStop={() => ctrlRef.current?.abort()}
      streaming={streaming}
      disabled={noProviders}
      disabledReason="Add a provider to start chatting"
      vision={vision}
      visionReason={visionReason}
      placeholder={conv.model ? `Message ${model?.isProfile ? conv.model : (model?.label ?? conv.model)}` : "Pick a model, then ask anything"}
      focusKey={conv.id}
    />
  );

  return (
    <div className="flex h-full min-h-0">
      {store.list === null ? (
        <div className="w-[256px] shrink-0 space-y-2 border-r border-line p-4">
          <Skeleton className="h-6 w-24" />
          <Skeleton className="h-8 w-full" />
          <Skeleton className="h-8 w-full" />
        </div>
      ) : (
        <ConversationList
          items={store.list}
          activeId={isDraft ? null : conv.id}
          onSelect={(id) => {
            store.setActiveId(id);
            setInput("");
            setImages([]);
          }}
          onNew={newChat}
          onRename={(id, title) => store.update(id, (c) => ({ ...c, title }), { immediate: true })}
          onDelete={(id) => {
            if (streamingId === id) ctrlRef.current?.abort();
            store.remove(id);
            if (id === conv.id) store.setActiveId(null);
          }}
          streamingId={streamingId}
        />
      )}

      <section
        className="relative flex min-w-0 flex-1 flex-col"
        onDragOver={(e) => {
          if (Array.from(e.dataTransfer.types).includes("Files")) {
            e.preventDefault();
            setDragging(true);
          }
        }}
        onDragLeave={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node)) setDragging(false);
        }}
        onDrop={onDrop}
        aria-label="Conversation"
      >
        <header className="flex h-14 shrink-0 items-center gap-2 border-b border-line px-4">
          <ModelPicker
            catalog={catalog}
            value={conv.model}
            onChange={pickModel}
            open={pickerOpen}
            onOpenChange={(o) => {
              setPickerOpen(o);
              if (!o) setRetryOnPick(false);
            }}
          />
          {!empty && (
            <span className="ml-1 hidden min-w-0 truncate text-[12.5px] text-faint lg:block">
              <span className="text-faint/60">/</span> {conv.title}
            </span>
          )}
          <div className="ml-auto flex items-center gap-1">
            <ChatKeyPicker className="mr-1" />
            <Button
              size="icon-sm"
              variant="ghost"
              onClick={newChat}
              aria-label="New chat"
              title={`New chat (${modKey}⇧O)`}
            >
              <MessageSquarePlus />
            </Button>
            <Button
              size="icon-sm"
              variant="ghost"
              onClick={toggleSettings}
              aria-label={settingsOpen ? "Hide chat settings" : "Show chat settings"}
              aria-pressed={settingsOpen}
              title="Chat settings"
              className={cn(settingsOpen && "bg-surface-2 text-fg")}
            >
              <PanelRight />
            </Button>
          </div>
        </header>

        {noProviders ? (
          <NoProviders />
        ) : empty ? (
          <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
            <div className="mx-auto flex w-full max-w-[760px] flex-1 flex-col justify-center px-6 py-10">
              {catalog.loading ? (
                <Skeleton className="mx-auto h-40 w-full max-w-[560px]" />
              ) : conv.model ? (
                <Welcome model={model} id={conv.model} onPrompt={(t) => setInput(t)} />
              ) : (
                <Suggestions catalog={catalog} onPick={pickModel} />
              )}
              <div className="mt-8">{composer}</div>
            </div>
          </div>
        ) : (
          <>
            <div
              ref={scroller}
              onScroll={(e) => {
                const el = e.currentTarget;
                stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
              }}
              className="min-h-0 flex-1 overflow-y-auto"
            >
              <div className="mx-auto w-full max-w-[780px] space-y-7 px-6 pt-8 pb-10">
                {conv.messages.map((m, i) =>
                  m.role === "user" ? (
                    <UserMessage key={m.id} msg={m} editable={i === lastUserIdx && !streaming} onEdit={editLast} />
                  ) : (
                    <AssistantMessage
                      key={m.id}
                      msg={m}
                      isLast={i === conv.messages.length - 1 && !streaming}
                      onRegenerate={() => regenerate()}
                      onTryAnother={() => {
                        setRetryOnPick(true);
                        setPickerOpen(true);
                      }}
                    />
                  ),
                )}
              </div>
            </div>
            <div className="relative shrink-0 px-6 pb-5 before:pointer-events-none before:absolute before:inset-x-0 before:-top-6 before:h-6 before:bg-gradient-to-b before:from-transparent before:to-bg">
              <div className="mx-auto w-full max-w-[780px]">{composer}</div>
            </div>
          </>
        )}

        {dragging && (
          <div className="pointer-events-none absolute inset-3 z-30 grid animate-fade-in place-items-center rounded-2xl border-2 border-dashed border-accent/60 bg-bg/80 backdrop-blur-sm">
            <div className="text-center">
              <div className="mx-auto mb-3 grid size-12 place-items-center rounded-2xl bg-accent-soft text-accent">
                <ImagePlus className="size-6" />
              </div>
              <p className="text-[14px] font-medium">{vision ? "Drop images to attach" : "This model can’t read images"}</p>
              <p className="mt-1 max-w-xs text-[12.5px] text-faint">
                {vision ? "PNG, JPEG, WebP or GIF. Large images are downscaled." : visionReason}
              </p>
            </div>
          </div>
        )}
      </section>

      {settingsOpen && <SettingsPanel conv={conv} model={model} onChange={patch} onClose={toggleSettings} />}
    </div>
  );
}

/* ---------------- Empty states ---------------- */

function NoProviders() {
  return (
    <div className="grid flex-1 place-items-center px-6">
      <div className="max-w-[440px] text-center">
        <div className="relative mx-auto mb-6 h-16 w-40">
          {["anthropic", "openai", "gemini"].map((p, i) => (
            <span
              key={p}
              className="absolute top-0"
              style={{ left: `${i * 44 + 14}px`, transform: `rotate(${(i - 1) * 8}deg) translateY(${i === 1 ? -6 : 0}px)` }}
            >
              <ProviderLogo id={p} size={48} className="shadow-lg" />
            </span>
          ))}
        </div>
        <h2 className="text-[18px] font-semibold tracking-[-0.01em]">Connect a provider to start chatting</h2>
        <p className="mt-2 text-[13px] leading-relaxed text-muted">
          Chat talks to models through your local 9AIHub router. Add an API key for Anthropic, OpenAI, OpenRouter or any
          compatible endpoint, and every model it unlocks shows up here.
        </p>
        <div className="mt-6 flex justify-center gap-2">
          <Button variant="primary" onClick={() => navigate("providers")}>
            <Server /> Add a provider
          </Button>
          <Button variant="ghost" onClick={() => navigate("profiles")}>
            How routing works
          </Button>
        </div>
      </div>
    </div>
  );
}

function Welcome({ model, id, onPrompt }: { model: PickerModel | undefined; id: string; onPrompt: (t: string) => void }) {
  return (
    <div className="text-center">
      <div className="relative mx-auto mb-5 w-fit">
        <div className="absolute inset-0 -z-10 scale-150 rounded-full bg-accent/20 blur-2xl" aria-hidden />
        <ProviderLogo id={model?.provider ?? id.split("/")[0]} name={model?.providerName} size={52} className="shadow-lg" />
      </div>
      <h2 className="text-[22px] font-semibold tracking-[-0.02em]">What can I help with?</h2>
      <p className="mt-1.5 text-[13px] text-muted">
        {model?.isProfile ? (
          <>
            <span className="font-mono text-[12.5px] text-fg">{id}</span> picks the best available model and falls back
            automatically.
          </>
        ) : model ? (
          <>
            <span className="text-fg">{model.label}</span> · {model.providerName} · {fmtContext(model.context)} context ·{" "}
            {fmtPrice(model.input_per_mtok)} / {fmtPrice(model.output_per_mtok)} per 1M
          </>
        ) : (
          <span className="font-mono">{id}</span>
        )}
      </p>
      <div className="mx-auto mt-7 grid max-w-[600px] grid-cols-2 gap-2.5 text-left">
        {PROMPTS.map((p) => (
          <button
            key={p.title}
            type="button"
            onClick={() => onPrompt(p.body)}
            className="group rounded-xl border border-line bg-surface/60 px-3.5 py-3 text-left transition-colors hover:border-line-strong hover:bg-surface"
          >
            <p className="flex items-center justify-between text-[12.5px] font-medium text-fg">
              {p.title}
              <ArrowRight className="size-3.5 -translate-x-1 text-faint opacity-0 transition-all group-hover:translate-x-0 group-hover:opacity-100" />
            </p>
            <p className="mt-0.5 truncate text-[12px] text-faint">{p.body.trim()}</p>
          </button>
        ))}
      </div>
    </div>
  );
}

function Suggestions({ catalog, onPick }: { catalog: Catalog; onPick: (id: string) => void }) {
  const profiles = catalog.groups.find((g) => g.key === "hub")?.items.filter((m) => m.available) ?? [];
  const models = catalog.groups
    .filter((g) => g.key !== "hub" && g.key !== "combo")
    .map((g) => g.items[0])
    .filter(Boolean)
    .slice(0, 3);
  const card = (m: PickerModel) => (
    <button
      key={m.id}
      type="button"
      onClick={() => onPick(m.id)}
      className="group flex items-center gap-3 rounded-xl border border-line bg-surface/60 px-3.5 py-3 text-left transition-colors hover:border-accent/50 hover:bg-surface"
    >
      <ProviderLogo id={m.provider} name={m.providerName} size={30} />
      <div className="min-w-0 flex-1 leading-tight">
        <p className="flex items-center gap-1.5 text-[13px] font-medium">
          <span className={cn("truncate", m.isProfile && "font-mono text-[12.5px]")}>{m.isProfile ? m.id : m.label}</span>
          {m.isDefault && <span className="rounded bg-accent-soft px-1.5 text-[10px] font-medium text-accent">default</span>}
        </p>
        <p className="mt-0.5 truncate text-[11.5px] text-faint">
          {m.isProfile ? m.sub : `${m.providerName} · ${fmtContext(m.context)} · ${fmtPrice(m.input_per_mtok)} / ${fmtPrice(m.output_per_mtok)}`}
        </p>
      </div>
      <ArrowRight className="size-4 text-faint transition-transform group-hover:translate-x-0.5 group-hover:text-accent" />
    </button>
  );
  return (
    <div>
      <div className="text-center">
        <div className="mx-auto mb-4 grid size-12 place-items-center rounded-2xl border border-line bg-surface-2 text-accent">
          <Sparkles className="size-5" />
        </div>
        <h2 className="text-[20px] font-semibold tracking-[-0.02em]">Choose who to talk to</h2>
        <p className="mt-1.5 text-[13px] text-muted">
          Profiles route across your providers and fall back on errors. Or pin one exact model.
        </p>
      </div>
      <div className="mx-auto mt-6 max-w-[560px] space-y-4">
        {profiles.length > 0 && (
          <div>
            <p className="mb-2 text-[11px] font-medium text-faint">Profiles · recommended</p>
            <div className="grid gap-2">{profiles.map(card)}</div>
          </div>
        )}
        {models.length > 0 && (
          <div>
            <p className="mb-2 text-[11px] font-medium text-faint">Or a specific model</p>
            <div className="grid gap-2">{models.map(card)}</div>
          </div>
        )}
        <p className="pt-1 text-center text-[11.5px] text-faint">
          Browse all models with the picker above · <Kbd>↵</Kbd> to select
        </p>
      </div>
    </div>
  );
}
