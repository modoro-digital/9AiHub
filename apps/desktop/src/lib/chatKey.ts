// Which of the signed-in account's hub keys the browser Chat sends requests
// with (`X-9AIHub-Key-Id`). Only the id is stored; the key itself never
// reaches the browser (ADR-008).
import { useEffect, useState } from "react";

const KEY = "9aihub.chat.keyId";
const EVENT = "9aihub:chat-key";

export function getChatKeyId(): string {
  try {
    return window.localStorage.getItem(KEY) ?? "";
  } catch {
    return "";
  }
}

export function setChatKeyId(id: string) {
  try {
    window.localStorage.setItem(KEY, id);
  } catch {
    /* storage off: the picker still works for this page */
  }
  window.dispatchEvent(new CustomEvent(EVENT, { detail: id }));
}

export function useChatKeyId(): [string, (id: string) => void] {
  const [id, setId] = useState(getChatKeyId);
  useEffect(() => {
    const on = (e: Event) => setId((e as CustomEvent<string>).detail);
    window.addEventListener(EVENT, on);
    return () => window.removeEventListener(EVENT, on);
  }, []);
  return [id, setChatKeyId];
}
