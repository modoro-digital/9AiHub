// Chat data model. Conversations live only on this device (IndexedDB, see store.ts).

export interface MessageMeta {
  /** Model id the request asked for (a profile like `hub/balanced` or `provider/model`). */
  requested: string;
  /** `x-9aihub-route`: the provider/model that actually served the answer. */
  route?: string;
  /** `x-9aihub-attempts`: > 1 means the hub fell back. */
  attempts?: number;
  input_tokens?: number;
  output_tokens?: number;
  cost_usd?: number;
  latency_ms?: number;
  ttft_ms?: number;
}

export interface ChatMessage {
  id: string;
  role: "user" | "assistant";
  content: string;
  /** Image attachments as data URIs (user messages only). */
  images?: string[];
  createdAt: number;
  /** Assistant only. */
  status?: "streaming" | "done" | "stopped" | "error";
  error?: string;
  meta?: MessageMeta;
}

export interface Conversation {
  id: string;
  title: string;
  createdAt: number;
  updatedAt: number;
  model: string | null;
  system: string;
  /** null = provider default. */
  temperature: number | null;
  max_tokens: number | null;
  messages: ChatMessage[];
}

export const newId = () =>
  typeof crypto !== "undefined" && "randomUUID" in crypto
    ? crypto.randomUUID()
    : `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 10)}`;

export function newConversation(model: string | null): Conversation {
  const t = Date.now();
  return {
    id: newId(),
    title: "New chat",
    createdAt: t,
    updatedAt: t,
    model,
    system: "",
    temperature: null,
    max_tokens: null,
    messages: [],
  };
}

/** First line of the first prompt, trimmed to a sidebar-friendly length. */
export function titleFrom(text: string): string {
  const line = text.replace(/\s+/g, " ").trim();
  if (!line) return "Image";
  return line.length > 52 ? `${line.slice(0, 50).trimEnd()}…` : line;
}
