import { useState, type FormEvent } from "react";
import { ArrowRight, Eye, EyeOff, KeyRound, LockKeyhole, Moon, ShieldCheck, Sun } from "lucide-react";
import { isLocalOrigin, signIn, SignInError } from "@/lib/connection";
import type { Role } from "@/lib/types";
import { useTheme } from "@/lib/theme";
import { Button, Input } from "./ui/primitives";
import { Logo } from "./Logo";

const SEES = ["Live request flow", "Spend & savings", "Provider health"];
const NEVER = ["API keys", "Prompts & replies", "Settings"];

/**
 * Sign-in for the browser dashboard. A share link (`#/?view=…`) skips this
 * screen; here a viewer token (or, on the hub's own computer, the admin token)
 * can be pasted.
 */
export function LoginScreen({ reason, onSignedIn }: { reason: string | null; onSignedIn: (r: Role) => void }) {
  const [token, setToken] = useState("");
  const [show, setShow] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { resolved, toggle } = useTheme();
  const local = isLocalOrigin();

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!token.trim()) return;
    setBusy(true);
    setError(null);
    try {
      onSignedIn(await signIn(token));
    } catch (err) {
      setError(err instanceof SignInError ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="relative flex min-h-full items-center justify-center overflow-hidden px-4 py-10">
      {/* Soft backdrop: accent glow + faint dot grid. */}
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0 bg-[radial-gradient(60%_50%_at_50%_0%,var(--c-accent-soft),transparent_70%)]"
      />
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0 opacity-[0.35] [background-image:radial-gradient(var(--c-line)_1px,transparent_1px)] [background-size:22px_22px] [mask-image:radial-gradient(70%_60%_at_50%_30%,black,transparent)]"
      />
      <button
        onClick={toggle}
        aria-label={`Switch to ${resolved === "dark" ? "light" : "dark"} mode`}
        className="absolute top-4 right-4 grid size-8 place-items-center rounded-lg text-faint transition-colors hover:bg-surface-2 hover:text-fg"
      >
        {resolved === "dark" ? <Sun className="size-4" /> : <Moon className="size-4" />}
      </button>

      <main className="relative w-full max-w-[400px] animate-pop-in">
        <div className="mb-6 flex flex-col items-center text-center">
          <Logo className="size-11 rounded-[12px] shadow-[0_6px_24px_-6px_rgb(109_85_240/0.7)]" />
          <h1 className="mt-4 text-[20px] font-semibold tracking-[-0.015em] text-fg">Open the 9AIHub dashboard</h1>
          <p className="mt-1.5 text-[13px] text-muted">Paste the view-only link or token you were given.</p>
        </div>

        <form onSubmit={submit} className="rounded-2xl border border-line bg-surface/90 p-5 shadow-pop backdrop-blur">
          {reason && (
            <p role="status" className="mb-4 rounded-lg border border-warn/30 bg-warn/8 px-3 py-2 text-[12.5px] text-fg">
              {reason}
            </p>
          )}
          <label htmlFor="token" className="text-[12.5px] font-medium text-fg">
            Link or token
          </label>
          <div className="relative mt-1.5">
            <KeyRound className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-faint" aria-hidden />
            <Input
              id="token"
              autoFocus
              autoComplete="off"
              spellCheck={false}
              type={show ? "text" : "password"}
              placeholder="sk-hub-view-…"
              value={token}
              onChange={(e) => setToken(e.target.value)}
              aria-invalid={!!error}
              aria-describedby={error ? "token-error" : "token-help"}
              className="h-10 pr-10 pl-9 font-mono text-[12.5px]"
            />
            <button
              type="button"
              onClick={() => setShow((s) => !s)}
              aria-label={show ? "Hide token" : "Show token"}
              className="absolute top-1/2 right-1.5 grid size-7 -translate-y-1/2 place-items-center rounded-md text-faint hover:bg-surface-2 hover:text-fg"
            >
              {show ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
            </button>
          </div>
          {error ? (
            <p id="token-error" role="alert" className="mt-2 text-[12.5px] text-bad">
              {error}
            </p>
          ) : (
            <p id="token-help" className="mt-2 text-[12px] text-faint">
              The person running the hub creates one with <code className="font-mono text-muted">9aihub share</code>.
              {local && (
                <>
                  {" "}
                  On this computer the admin token works too (<code className="font-mono text-muted">9aihub key --show</code>).
                </>
              )}
            </p>
          )}
          <Button type="submit" variant="primary" className="mt-4 h-10 w-full" loading={busy} disabled={!token.trim()}>
            Open dashboard <ArrowRight />
          </Button>
        </form>

        <div className="mt-4 grid grid-cols-2 gap-2.5 text-[12px]">
          <div className="rounded-xl border border-line bg-surface/60 p-3">
            <p className="flex items-center gap-1.5 font-medium text-fg">
              <Eye className="size-3.5 text-accent" aria-hidden /> Viewers see
            </p>
            <ul className="mt-1.5 space-y-0.5 text-faint">
              {SEES.map((s) => (
                <li key={s}>{s}</li>
              ))}
            </ul>
          </div>
          <div className="rounded-xl border border-line bg-surface/60 p-3">
            <p className="flex items-center gap-1.5 font-medium text-fg">
              <LockKeyhole className="size-3.5 text-good" aria-hidden /> Never shared
            </p>
            <ul className="mt-1.5 space-y-0.5 text-faint">
              {NEVER.map((s) => (
                <li key={s}>{s}</li>
              ))}
            </ul>
          </div>
        </div>
        <p className="mt-4 flex items-center justify-center gap-1.5 text-[11.5px] text-faint">
          <ShieldCheck className="size-3.5" aria-hidden /> Your token stays in this tab and is never sent to anyone but the hub.
        </p>
      </main>
    </div>
  );
}
