// Tiny app-wide action bus so the command palette can trigger UI on other screens.
export type AppAction = { type: "add-key"; provider?: string } | { type: "focus-search" } | { type: "new-chat" };

const EVT = "9aihub:action";
let pending: AppAction | null = null;

export function dispatchAction(a: AppAction) {
  pending = a;
  window.dispatchEvent(new CustomEvent<AppAction>(EVT, { detail: a }));
}

/** Consume an action that was dispatched before the listening screen mounted. */
export function takePending(type: AppAction["type"]): AppAction | null {
  if (pending?.type === type) {
    const p = pending;
    pending = null;
    return p;
  }
  return null;
}

export function onAction(fn: (a: AppAction) => void): () => void {
  const h = (e: Event) => {
    pending = null;
    fn((e as CustomEvent<AppAction>).detail);
  };
  window.addEventListener(EVT, h);
  return () => window.removeEventListener(EVT, h);
}
