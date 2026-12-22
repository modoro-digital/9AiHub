import type { RequestLog } from "@/lib/types";
import { fmtCompact, fmtMs, fmtTime, fmtUsd } from "@/lib/format";
import { StatusCode } from "@/components/common";

/** Compact request list (a key's recent requests, a basic account's own). */
export function RequestRows({ rows, empty = "No requests yet." }: { rows: RequestLog[]; empty?: string }) {
  if (!rows.length) return <p className="px-4 py-8 text-center text-[12.5px] text-faint">{empty}</p>;
  return (
    <div className="overflow-x-auto">
      <table className="w-full text-[12.5px]">
        <thead>
          <tr className="border-b border-line text-left text-[11px] text-faint">
            <th className="px-4 py-2 font-medium">Time</th>
            <th className="px-2 py-2 font-medium">Model</th>
            <th className="px-2 py-2 font-medium">Status</th>
            <th className="px-2 py-2 text-right font-medium">Tokens</th>
            <th className="px-2 py-2 text-right font-medium">Cost</th>
            <th className="px-4 py-2 text-right font-medium">Latency</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((r) => (
            <tr key={r.id} className="border-b border-line/60 last:border-0">
              <td className="px-4 py-1.5 whitespace-nowrap text-muted tabular">{fmtTime(r.ts_ms)}</td>
              <td className="max-w-[220px] truncate px-2 py-1.5 font-mono text-[11.5px]" title={r.model ?? r.requested_model}>
                {r.model ?? r.requested_model}
              </td>
              <td className="px-2 py-1.5">
                <StatusCode code={r.status} />
              </td>
              <td className="px-2 py-1.5 text-right text-muted tabular">{fmtCompact(r.input_tokens + r.output_tokens)}</td>
              <td className="px-2 py-1.5 text-right text-muted tabular">{fmtUsd(r.cost_usd, { precise: true })}</td>
              <td className="px-4 py-1.5 text-right text-faint tabular">{fmtMs(r.latency_ms)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
