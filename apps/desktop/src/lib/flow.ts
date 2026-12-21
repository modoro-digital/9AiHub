// In-process fan-out of `flow` SSE events (one per finished request) for
// animations. The global `useHubEvents` subscription feeds it; views subscribe
// with `useFlow` and unsubscribe on unmount.
import { useEffect, useRef } from "react";
import type { FlowEvent } from "./types";

type Listener = (e: FlowEvent) => void;
const listeners = new Set<Listener>();

export function emitFlow(e: FlowEvent) {
  for (const l of listeners) l(e);
}

export function onFlow(l: Listener): () => void {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
}

/** Calls the latest `cb` for every flow event while mounted. */
export function useFlow(cb: Listener) {
  const ref = useRef(cb);
  useEffect(() => {
    ref.current = cb;
  });
  useEffect(() => onFlow((e) => ref.current(e)), []);
}
