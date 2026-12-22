// Streams a chat completion through the real 9AIHub proxy (`POST /v1/chat/completions`)
// with the proxy key, parsing the OpenAI SSE framing from a ReadableStream.
import { getProxyKey } from "@/lib/api";
import { getChatKeyId } from "@/lib/chatKey";
import { getConnection, IS_MOCK } from "@/lib/connection";

type Part = { type: "text"; text: string } | { type: "image_url"; image_url: { url: string } };
export interface WireMessage {
  role: "system" | "user" | "assistant";
  content: string | Part[];
}

export interface ChatRequest {
  model: string;
  messages: WireMessage[];
  temperature?: number;
  max_tokens?: number;
}

export interface StreamHandlers {
  onStart?: (info: { route: string | null; attempts: number | null }) => void;
  onDelta: (text: string) => void;
  onUsage?: (u: { input_tokens: number; output_tokens: number }) => void;
}

/** An error the proxy (or upstream) returned, with its message. */
export class ChatError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
    this.name = "ChatError";
  }
}

function errorMessage(j: unknown): string | null {
  if (!j || typeof j !== "object") return null;
  const e = (j as { error?: unknown }).error;
  if (typeof e === "string") return e;
  if (e && typeof e === "object" && typeof (e as { message?: unknown }).message === "string")
    return (e as { message: string }).message;
  const m = (j as { message?: unknown }).message;
  return typeof m === "string" ? m : null;
}

interface Chunk {
  choices?: { delta?: { content?: string | null } }[];
  usage?: { prompt_tokens?: number; completion_tokens?: number } | null;
  error?: unknown;
}

export async function streamChat(req: ChatRequest, signal: AbortSignal, h: StreamHandlers): Promise<void> {
  const body = { ...req, stream: true, stream_options: { include_usage: true } };
  let res: Response;
  if (IS_MOCK) {
    const { mockChatCompletion } = await import("@/lib/mock");
    res = await mockChatCompletion(body, signal);
  } else {
    const [conn, key] = await Promise.all([getConnection(), getProxyKey()]);
    // Account sessions (ADR-008) send one of the account's hub keys by id; the
    // hub applies that key's limits. The cookie carries the session.
    const session = conn.auth === "session";
    if (session && !getChatKeyId())
      throw new ChatError(401, "Choose one of your hub keys (top of the chat) to send messages.");
    try {
      res = await fetch(`${conn.base_url}/v1/chat/completions`, {
        method: "POST",
        credentials: session ? "same-origin" : undefined,
        headers: {
          ...(session
            ? { "X-CSRF-Token": conn.csrf ?? "", "X-9AIHub-Key-Id": getChatKeyId() }
            : { Authorization: `Bearer ${key}` }),
          "Content-Type": "application/json",
          Accept: "text/event-stream",
        },
        body: JSON.stringify(body),
        signal,
      });
    } catch (e) {
      if (signal.aborted) throw e;
      throw new ChatError(0, `Cannot reach 9AIHub at ${conn.base_url}`);
    }
  }

  if (!res.ok) {
    let msg = `${res.status} ${res.statusText}`.trim();
    try {
      const text = await res.text();
      try {
        msg = errorMessage(JSON.parse(text)) ?? (text || msg);
      } catch {
        if (text) msg = text.slice(0, 500);
      }
    } catch {
      /* body unreadable */
    }
    throw new ChatError(res.status, msg);
  }

  const attempts = res.headers.get("x-9aihub-attempts");
  h.onStart?.({ route: res.headers.get("x-9aihub-route"), attempts: attempts ? Number(attempts) : null });

  if (!res.body) throw new ChatError(0, "The proxy returned an empty response.");
  const reader = res.body.pipeThrough(new TextDecoderStream()).getReader();
  let buf = "";
  const handle = (frame: string): boolean => {
    const data: string[] = [];
    for (const line of frame.split(/\r?\n/)) if (line.startsWith("data:")) data.push(line.slice(5).replace(/^ /, ""));
    if (!data.length) return false;
    const payload = data.join("\n");
    if (payload === "[DONE]") return true;
    let j: Chunk;
    try {
      j = JSON.parse(payload) as Chunk;
    } catch {
      return false;
    }
    if (j.error) throw new ChatError(502, errorMessage(j) ?? "upstream stream error");
    const d = j.choices?.[0]?.delta?.content;
    if (d) h.onDelta(d);
    if (j.usage)
      h.onUsage?.({ input_tokens: j.usage.prompt_tokens ?? 0, output_tokens: j.usage.completion_tokens ?? 0 });
    return false;
  };
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      buf += value;
      let idx: number;
      while ((idx = buf.search(/\r?\n\r?\n/)) >= 0) {
        const frame = buf.slice(0, idx);
        buf = buf.slice(idx).replace(/^\r?\n\r?\n/, "");
        if (handle(frame)) return;
      }
    }
    if (buf.trim()) handle(buf);
  } finally {
    void reader.cancel().catch(() => {});
  }
}
