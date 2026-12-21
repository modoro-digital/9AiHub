import { useState } from "react";
import { CircleCheck, CircleX, FlaskConical, Loader2 } from "lucide-react";
import { streamChat } from "@/components/chat/stream";
import { fmtMs } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Button, Card, CardHeader } from "@/components/ui/primitives";

type Result =
  | { model: string; state: "running" }
  | { model: string; state: "ok"; ms: number; route: string | null; reply: string }
  | { model: string; state: "fail"; ms: number; error: string };

/** Sends a tiny request per model through the proxy, exactly as the tool would be routed. */
export function TestPanel({ models }: { models: string[] }) {
  const [results, setResults] = useState<Result[]>([]);
  const [running, setRunning] = useState(false);

  const run = async () => {
    setRunning(true);
    setResults(models.map((model) => ({ model, state: "running" })));
    for (const model of models) {
      const t0 = performance.now();
      let route: string | null = null;
      let reply = "";
      const ctl = new AbortController();
      const timer = setTimeout(() => ctl.abort(), 45_000);
      let r: Result;
      try {
        await streamChat(
          { model, max_tokens: 16, messages: [{ role: "user", content: "Reply with the single word: pong" }] },
          ctl.signal,
          { onStart: (i) => (route = i.route), onDelta: (d) => (reply += d) },
        );
        r = { model, state: "ok", ms: performance.now() - t0, route, reply: reply.trim() };
      } catch (e) {
        r = {
          model,
          state: "fail",
          ms: performance.now() - t0,
          error: ctl.signal.aborted ? "Timed out after 45 s" : e instanceof Error ? e.message : String(e),
        };
      } finally {
        clearTimeout(timer);
      }
      setResults((rs) => rs.map((x) => (x.model === model ? r : x)));
    }
    setRunning(false);
  };

  return (
    <Card>
      <CardHeader
        title="Test the route"
        description="One tiny request per model, routed like the tool."
        actions={
          <Button size="sm" variant="outline" onClick={run} loading={running} disabled={!models.length}>
            {!running && <FlaskConical />} {results.length ? "Run again" : "Run test"}
          </Button>
        }
      />
      <ul className="mt-3 divide-y divide-line border-t border-line">
        {(results.length ? results : models.map((model) => ({ model, state: "idle" as const }))).map((r) => (
          <li key={r.model} className="flex items-start gap-2.5 px-5 py-2.5">
            <span className="mt-0.5">
              {r.state === "running" ? (
                <Loader2 className="size-3.5 animate-spin text-accent" aria-label="Running" />
              ) : r.state === "ok" ? (
                <CircleCheck className="size-3.5 text-good" aria-label="Passed" />
              ) : r.state === "fail" ? (
                <CircleX className="size-3.5 text-bad" aria-label="Failed" />
              ) : (
                <span className="mt-1 block size-1.5 rounded-full bg-faint/50" aria-hidden />
              )}
            </span>
            <div className="min-w-0 flex-1">
              <div className="flex items-center justify-between gap-2">
                <code className="truncate font-mono text-[12px] text-fg">{r.model}</code>
                {(r.state === "ok" || r.state === "fail") && (
                  <span className={cn("text-[11px] tabular", r.state === "ok" ? "text-faint" : "text-bad")}>{fmtMs(r.ms)}</span>
                )}
              </div>
              {r.state === "ok" && (
                <p className="mt-0.5 truncate text-[11.5px] text-faint">
                  {r.route ? (
                    <>
                      served by <span className="font-mono text-muted">{r.route}</span>
                    </>
                  ) : (
                    "answered"
                  )}
                  {r.reply && <> · “{r.reply.slice(0, 40)}”</>}
                </p>
              )}
              {r.state === "fail" && <p className="mt-0.5 line-clamp-2 text-[11.5px] text-bad/90">{r.error}</p>}
            </div>
          </li>
        ))}
        {!models.length && <li className="px-5 py-3 text-[12px] text-faint">Pick a model to test.</li>}
      </ul>
    </Card>
  );
}
