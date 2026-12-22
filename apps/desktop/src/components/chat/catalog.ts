// Joins /api/models, /api/profiles and /api/providers into what the Chat screen needs:
// the model picker groups, per-model prices for cost, and vision support.
import { useMemo } from "react";
import { currentRole } from "@/lib/connection";
import { useModels, useProfiles, useProviders } from "@/lib/queries";
import type { Capability, ModelEntry } from "@/lib/types";

export interface PickerModel {
  id: string;
  provider: string;
  providerName: string;
  label: string;
  /** Secondary line: the model id, or a profile's description. */
  sub: string;
  context: number;
  input_per_mtok: number;
  output_per_mtok: number;
  /** undefined: server did not say (older hub). */
  caps?: Capability[];
  isProfile: boolean;
  isDefault?: boolean;
  available: boolean;
}

export interface PickerGroup {
  key: string;
  label: string;
  provider: string;
  items: PickerModel[];
}

const titleCase = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

export function useCatalog() {
  const models = useModels();
  const profiles = useProfiles();
  const providers = useProviders();

  return useMemo(() => {
    const entries = models.data ?? [];
    const byEntry = new Map<string, ModelEntry>(entries.map((e) => [e.id, e]));
    const provName = new Map((providers.data ?? []).map((p) => [p.id, p.name]));
    const all = new Map<string, PickerModel>();

    const profileItems: PickerModel[] = [];
    const profileIds = profiles.data?.profiles.map((p) => p.id) ??
      entries.filter((e) => e.provider === "hub").map((e) => e.id.slice(4));
    for (const pid of profileIds) {
      const e = byEntry.get(`hub/${pid}`);
      const desc = profiles.data?.profiles.find((p) => p.id === pid)?.description ?? e?.name ?? "";
      const item: PickerModel = {
        id: `hub/${pid}`,
        provider: "hub",
        providerName: "9AIHub",
        label: titleCase(pid),
        sub: desc || "Routing profile",
        context: 0,
        input_per_mtok: 0,
        output_per_mtok: 0,
        caps: e?.caps,
        isProfile: true,
        isDefault: profiles.data?.default_profile === pid,
        available: e?.available ?? true,
      };
      profileItems.push(item);
      all.set(item.id, item);
    }

    const groupsByProv = new Map<string, PickerGroup>();
    const comboItems: PickerModel[] = [];
    for (const e of entries) {
      if (e.provider === "hub") continue;
      if (e.provider === "combo") {
        // ADR-012: user-named models are called by their bare name.
        const item: PickerModel = {
          id: e.id,
          provider: "hub",
          providerName: "Combo",
          label: e.id,
          sub: e.name ?? "Combo model",
          context: e.context,
          input_per_mtok: 0,
          output_per_mtok: 0,
          caps: e.caps,
          isProfile: true,
          available: e.available,
        };
        all.set(item.id, item);
        comboItems.push(item);
        continue;
      }
      const modelId = e.id.slice(e.provider.length + 1);
      const item: PickerModel = {
        id: e.id,
        provider: e.provider,
        providerName: provName.get(e.provider) ?? e.provider,
        label: e.name ?? modelId,
        sub: modelId,
        context: e.context,
        input_per_mtok: e.input_per_mtok,
        output_per_mtok: e.output_per_mtok,
        caps: e.caps,
        isProfile: false,
        available: e.available,
      };
      all.set(item.id, item);
      if (!e.available) continue;
      let g = groupsByProv.get(e.provider);
      if (!g) {
        g = { key: e.provider, label: item.providerName, provider: e.provider, items: [] };
        groupsByProv.set(e.provider, g);
      }
      g.items.push(item);
    }

    const groups: PickerGroup[] = [];
    if (profileItems.length) groups.push({ key: "hub", label: "Profiles", provider: "hub", items: profileItems });
    if (comboItems.length) groups.push({ key: "combo", label: "Combos", provider: "hub", items: comboItems });
    groups.push(...[...groupsByProv.values()].sort((a, b) => a.label.localeCompare(b.label)));

    return {
      groups,
      get: (id: string | null | undefined) => (id ? all.get(id) : undefined),
      /** Some provider has an enabled account. */
      hasProviders:
        groupsByProv.size > 0 || (currentRole() === "user" && profileItems.some((p) => p.available)),
      loading: models.isLoading,
      error: models.error,
      refetch: models.refetch,
    };
  }, [models.data, models.isLoading, models.error, models.refetch, profiles.data, providers.data]);
}

export type Catalog = ReturnType<typeof useCatalog>;

/** Whether the model accepts images. Unknown caps (older server) are treated as yes. */
export const supportsVision = (m: PickerModel | undefined) => !m || !m.caps || m.caps.includes("vision");

export function fmtPrice(n: number): string {
  if (n === 0) return "0";
  if (n < 1) return `$${n.toFixed(2).replace(/0$/, "")}`;
  return `$${Number.isInteger(n) ? n : n.toFixed(2).replace(/0$/, "")}`;
}

/** USD for a served route, from the catalog's per-1M prices. */
export function costOf(m: PickerModel | undefined, inTok: number, outTok: number): number | undefined {
  if (!m || m.isProfile) return undefined;
  return (inTok * m.input_per_mtok + outTok * m.output_per_mtok) / 1e6;
}
