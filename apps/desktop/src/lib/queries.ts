import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { emitFlow } from "./flow";
import { currentRole } from "./connection";
import {
  api,
  subscribeEvents,
  type AccountHealth,
  type AccountPatch,
  type BridgePatch,
  type Dimension,
  type NewCustomProvider,
  type ProviderView,
  type Range,
  type RequestLog,
} from "./api";

export const qk = {
  status: ["status"] as const,
  stats: (r: Range) => ["stats", r] as const,
  requests: ["requests"] as const,
  providers: ["providers"] as const,
  profiles: ["profiles"] as const,
  settings: ["settings"] as const,
  clients: ["clients"] as const,
  client: (id: string) => ["clients", id] as const,
  models: ["models"] as const,
  breakdown: (r: Range, by: Dimension) => ["breakdown", r, by] as const,
  topology: (w: string) => ["topology", w] as const,
  bridges: ["bridges"] as const,
  users: ["users"] as const,
  keys: ["keys"] as const,
  audit: ["audit"] as const,
  public: ["public"] as const,
  myKeys: ["me", "keys"] as const,
  myUsage: (days: number) => ["me", "usage", days] as const,
  usageByKey: (r: Range) => ["usage-keys", r] as const,
  quota: ["quota"] as const,
  combos: ["combos"] as const,
  catalog: ["catalog"] as const,
  guard: ["guard"] as const,
  decision: ["decision"] as const,
};

/** Hub-wide endpoints are not for basic accounts (they only reach `/api/me*`). */
const hubWide = () => currentRole() !== "user";
/** Admin-only endpoints are never called from a viewer link or a basic account. */
const adminOnly = () => currentRole() === "admin";

export const useStatus = () =>
  useQuery({ queryKey: qk.status, queryFn: api.status, refetchInterval: 15_000, enabled: hubWide() });
/** The hub runs in server mode (ADR-010): local-only features are hidden. */
export const useServerMode = () => useStatus().data?.server_mode === true;
export const useStats = (r: Range) =>
  useQuery({ queryKey: qk.stats(r), queryFn: () => api.stats(r), refetchInterval: 30_000, enabled: hubWide() });
export const useProviders = () => useQuery({ queryKey: qk.providers, queryFn: api.providers, enabled: hubWide() });

export const useProfiles = () => useQuery({ queryKey: qk.profiles, queryFn: api.profiles, enabled: adminOnly() });
export const useSettings = () => useQuery({ queryKey: qk.settings, queryFn: api.settings, enabled: adminOnly() });
export const useClients = () => useQuery({ queryKey: qk.clients, queryFn: api.clients, enabled: adminOnly() });
export const useClientDetails = (id: string | null) =>
  useQuery({ queryKey: qk.client(id ?? ""), queryFn: () => api.clientDetails(id!), enabled: !!id });
export const useBreakdown = (r: Range, by: Dimension) =>
  useQuery({
    queryKey: qk.breakdown(r, by),
    queryFn: () => api.breakdown(r, by),
    refetchInterval: 30_000,
    placeholderData: (prev) => prev,
    enabled: hubWide(),
  });
export const useTopology = (w = "15m") =>
  useQuery({ queryKey: qk.topology(w), queryFn: () => api.topology(w), refetchInterval: 10_000, enabled: hubWide() });
/** Owner: every model; basic account: what its keys allow (`/api/me/models`). */
export const useModels = () =>
  useQuery({ queryKey: qk.models, queryFn: api.models, staleTime: 60_000, enabled: currentRole() !== "viewer" });
export const useShare = () => useQuery({ queryKey: ["share"] as const, queryFn: api.share, enabled: adminOnly() });

// ---- ADR-011 quota (every role; the API picks the right subset), ADR-012 combos (owner)
export const useQuota = () => useQuery({ queryKey: qk.quota, queryFn: api.quota, refetchInterval: 15_000 });
export const useCatalog = () => useQuery({ queryKey: qk.catalog, queryFn: api.catalog, staleTime: 30_000, enabled: adminOnly() });
/** Decision router settings and counters (ADR-017; owner only). */
export const useDecision = () => useQuery({ queryKey: qk.decision, queryFn: api.decision, enabled: adminOnly() });
export const useCombos = () => useQuery({ queryKey: qk.combos, queryFn: api.combos, enabled: adminOnly() });

// ---- ADR-008: accounts, hub keys, audit log, public access
export const useUsers = () => useQuery({ queryKey: qk.users, queryFn: api.users, enabled: adminOnly() });
export const useKeys = () =>
  useQuery({ queryKey: qk.keys, queryFn: () => api.keys(), refetchInterval: 15_000, enabled: adminOnly() });
export const useAudit = () =>
  useQuery({ queryKey: qk.audit, queryFn: () => api.audit(300), refetchInterval: 30_000, enabled: adminOnly() });
export const usePublic = () =>
  useQuery({ queryKey: qk.public, queryFn: api.publicState, refetchInterval: 10_000, enabled: adminOnly() });
export const useUsageByKey = (r: Range) =>
  useQuery({ queryKey: qk.usageByKey(r), queryFn: () => api.usageByKey(r), refetchInterval: 30_000, enabled: adminOnly() });
/** Keys of the signed-in account (all keys for the owner). Only for account sessions. */
export const useMyKeys = (enabled = true) =>
  useQuery({ queryKey: qk.myKeys, queryFn: api.myKeys, refetchInterval: 15_000, enabled });
export const useMyUsage = (days: number) =>
  useQuery({ queryKey: qk.myUsage(days), queryFn: () => api.myUsage(days), refetchInterval: 30_000 });

/** Request log. Polls only while the SSE stream is down. */
export function useRequests(live: boolean) {
  return useQuery({
    queryKey: qk.requests,
    queryFn: () => api.requests(200),
    refetchInterval: live ? false : 3000,
    enabled: hubWide(),
  });
}

export function useInvalidate() {
  const qc = useQueryClient();
  return (...keys: (readonly unknown[])[]) => Promise.all(keys.map((k) => qc.invalidateQueries({ queryKey: k })));
}

export function useAccountMutations() {
  const inv = useInvalidate();
  const after = () => inv(qk.providers, qk.models);
  return {
    add: useMutation({
      mutationFn: (v: { provider: string; label: string; api_key?: string; base_url?: string }) =>
        api.addAccount(v.provider, { label: v.label, api_key: v.api_key, base_url: v.base_url }),
      onSuccess: after,
    }),
    patch: useMutation({
      mutationFn: ({ id, ...patch }: { id: string } & AccountPatch) => api.patchAccount(id, patch),
      onSuccess: after,
    }),
    remove: useMutation({ mutationFn: (id: string) => api.deleteAccount(id), onSuccess: after }),
    test: useMutation({ mutationFn: (id: string) => api.testAccount(id) }),
  };
}

/** Subscription CLI bridges (admin only; detection runs `<cli> --version` on the hub). */
export const useBridges = () =>
  useQuery({ queryKey: qk.bridges, queryFn: api.bridges, enabled: adminOnly(), refetchInterval: 15_000 });

export function useBridgeMutations() {
  const inv = useInvalidate();
  const after = () => inv(qk.bridges, qk.profiles);
  return {
    patch: useMutation({
      mutationFn: ({ id, ...patch }: { id: string } & BridgePatch) => api.patchBridge(id, patch),
      onSuccess: after,
    }),
  };
}

/** One tiny prompt through a bridge's CLI. Per card, so each keeps its own result. */
export function useBridgeTest(id: string) {
  const inv = useInvalidate();
  return useMutation({ mutationFn: (model?: string) => api.testBridge(id, model), onSuccess: () => inv(qk.bridges) });
}

export function useCustomProviderMutations() {
  const inv = useInvalidate();
  const after = () => inv(qk.providers, qk.models);
  return {
    create: useMutation({ mutationFn: (b: NewCustomProvider) => api.createCustomProvider(b), onSuccess: after }),
    remove: useMutation({ mutationFn: (id: string) => api.deleteCustomProvider(id), onSuccess: after }),
  };
}

function applyHealth(qc: QueryClient, health: AccountHealth[]) {
  qc.setQueryData<ProviderView[]>(qk.providers, (prev) =>
    prev?.map((p) => ({
      ...p,
      accounts: p.accounts.map((a) => {
        const h = health.find((x) => x.account_id === a.id);
        return h ? { ...a, health: h } : a;
      }),
    })),
  );
}

/**
 * Global live subscription: prepends request events into the requests cache and
 * patches account health into the providers cache. Returns whether SSE is up.
 */
export function useHubEvents(enabled = true): { live: boolean; lastEventAt: number | null } {
  const qc = useQueryClient();
  const [live, setLive] = useState(false);
  const [lastEventAt, setLast] = useState<number | null>(null);
  useEffect(() => {
    if (!enabled) return;
    return subscribeEvents(
      (e) => {
        setLast(Date.now());
        if (e.type === "request") {
          qc.setQueryData<RequestLog[]>(qk.requests, (prev) =>
            prev ? [e.data, ...prev.filter((r) => r.id !== e.data.id)].slice(0, 500) : prev,
          );
        } else if (e.type === "health") {
          applyHealth(qc, e.data);
        } else if (e.type === "flow") {
          emitFlow(e.data);
        } else if (e.type === "guard") {
          void qc.invalidateQueries({ queryKey: qk.guard });
        }
      },
      setLive,
    );
  }, [qc, enabled]);
  return { live, lastEventAt };
}

/** Re-renders every `ms` and returns Date.now(). */
export function useNow(ms = 1000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(t);
  }, [ms]);
  return now;
}

/** Runaway Guard sessions + Secret Shield counts (ADR-015; owner only). */
export const useGuard = () =>
  useQuery({ queryKey: qk.guard, queryFn: api.guard, enabled: adminOnly(), refetchInterval: 10_000 });

export function useResumeGuard() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.resumeGuard(id),
    onSuccess: () => void qc.invalidateQueries({ queryKey: qk.guard }),
  });
}
