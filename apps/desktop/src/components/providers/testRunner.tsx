// "Test all": runs POST /api/accounts/{id}/test with bounded concurrency and keeps
// per-account results so cards and the drawer can show them inline.
import { createContext, useCallback, useContext, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api } from "@/lib/api";
import { qk } from "@/lib/queries";
import type { TestMap, TestState } from "./status";

export const TEST_CONCURRENCY = 4;

export interface SectionRun {
  total: number;
  done: number;
  ok: number;
  failed: number;
  running: boolean;
}

export interface TestRunner {
  tests: TestMap;
  runs: Record<string, SectionRun | undefined>;
  /** Test `accountIds` (concurrency 4) and track progress under `section`. */
  runAll: (section: string, accountIds: string[]) => Promise<void>;
  /** Test a single account (drawer button). */
  runOne: (accountId: string) => Promise<TestState>;
}

const Ctx = createContext<TestRunner | null>(null);
export const TestRunnerProvider = Ctx.Provider;

export function useTestRunnerCtx(): TestRunner {
  const v = useContext(Ctx);
  if (!v) throw new Error("TestRunnerProvider missing");
  return v;
}

export function useTestRunner(): TestRunner {
  const qc = useQueryClient();
  const [tests, setTests] = useState<TestMap>({});
  const [runs, setRuns] = useState<Record<string, SectionRun | undefined>>({});
  const active = useRef(new Set<string>());

  const set = useCallback((id: string, t: TestState) => setTests((m) => ({ ...m, [id]: t })), []);

  const testOne = useCallback(
    async (id: string): Promise<TestState> => {
      set(id, { status: "running" });
      let result: TestState;
      try {
        const r = await api.testAccount(id);
        result = r.ok
          ? { status: "ok", latency_ms: r.latency_ms, model: r.model }
          : { status: "fail", error: r.error ?? "Unknown error", latency_ms: r.latency_ms };
      } catch (e) {
        result = { status: "fail", error: e instanceof Error ? e.message : String(e), latency_ms: 0 };
      }
      set(id, result);
      return result;
    },
    [set],
  );

  const runAll = useCallback(
    async (section: string, accountIds: string[]) => {
      const ids = accountIds.filter((id) => !active.current.has(id));
      if (ids.length === 0) return;
      ids.forEach((id) => active.current.add(id));
      setTests((m) => {
        const next = { ...m };
        for (const id of ids) next[id] = { status: "queued" };
        return next;
      });
      const run: SectionRun = { total: ids.length, done: 0, ok: 0, failed: 0, running: true };
      setRuns((r) => ({ ...r, [section]: { ...run } }));
      const queue = [...ids];
      const worker = async () => {
        for (let id = queue.shift(); id !== undefined; id = queue.shift()) {
          const res = await testOne(id);
          active.current.delete(id);
          run.done++;
          if (res.status === "ok") run.ok++;
          else run.failed++;
          setRuns((r) => ({ ...r, [section]: { ...run } }));
        }
      };
      await Promise.all(Array.from({ length: Math.min(TEST_CONCURRENCY, ids.length) }, worker));
      run.running = false;
      setRuns((r) => ({ ...r, [section]: { ...run } }));
      void qc.invalidateQueries({ queryKey: qk.providers });
    },
    [qc, testOne],
  );

  const runOne = useCallback(
    async (id: string) => {
      const r = await testOne(id);
      void qc.invalidateQueries({ queryKey: qk.providers });
      return r;
    },
    [qc, testOne],
  );

  return { tests, runs, runAll, runOne };
}
