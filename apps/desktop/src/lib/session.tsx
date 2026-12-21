import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import type { Role } from "./types";
import { currentRole, signOut, UNAUTHORIZED_EVENT } from "./connection";
import { LoginScreen } from "@/components/LoginScreen";

const RoleContext = createContext<Role>("admin");

/** `"viewer"` on a shared read-only link, `"admin"` otherwise. */
export const useRole = () => useContext(RoleContext);
export const useIsViewer = () => useContext(RoleContext) === "viewer";

/**
 * Decides who the UI acts as. Browser sessions without a token (or whose
 * link was revoked) get the sign-in screen; the desktop app is always admin.
 */
export function SessionGate({ children }: { children: ReactNode }) {
  const qc = useQueryClient();
  const [role, setRole] = useState<Role | null>(currentRole);
  const [reason, setReason] = useState<string | null>(null);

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
