import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import type { Role } from "./types";
import { restoreSession, signOut, UNAUTHORIZED_EVENT } from "./connection";
import { LoginScreen } from "@/components/LoginScreen";

const RoleContext = createContext<Role>("admin");

/** `"admin"` (owner / desktop), `"viewer"` (local read-only link) or `"user"` (basic account). */
export const useRole = () => useContext(RoleContext);
export const useIsViewer = () => useContext(RoleContext) === "viewer";

/**
 * Decides who the UI acts as. A browser without a token or account session
 * (or whose session ended) gets the sign-in screen; nothing else renders
 * until then (ADR-008). The desktop app is always admin.
 */
export function SessionGate({ children }: { children: ReactNode }) {
  const qc = useQueryClient();
  const [role, setRole] = useState<Role | null | undefined>(undefined);
  const [reason, setReason] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    void restoreSession().then((r) => alive && setRole(r));
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    const on = (e: Event) => {
      signOut();
      qc.clear();
      setReason((e as CustomEvent<string>).detail ?? null);
      setRole(null);
    };
    window.addEventListener(UNAUTHORIZED_EVENT, on);
    return () => window.removeEventListener(UNAUTHORIZED_EVENT, on);
  }, [qc]);

  // Checking for an existing session: render nothing rather than flash a page.
  if (role === undefined) return null;
  if (!role) {
    return (
      <LoginScreen
        reason={reason}
        onSignedIn={(r) => {
          qc.clear();
          setReason(null);
          setRole(r);
        }}
      />
    );
  }
  return <RoleContext.Provider value={role}>{children}</RoleContext.Provider>;
}

/** Leave a browser session (shows the sign-in screen again). */
export function useSignOut() {
  const qc = useQueryClient();
  return () => {
    signOut();
    qc.clear();
    window.dispatchEvent(new CustomEvent(UNAUTHORIZED_EVENT, { detail: null }));
  };
}
