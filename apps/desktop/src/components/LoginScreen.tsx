import { useRef, useState, type FormEvent } from "react";
import { ArrowLeft, ArrowRight, Eye, EyeOff, KeyRound, LockKeyhole, Moon, ShieldCheck, Smartphone, Sun, UserRound } from "lucide-react";
import { isLocalOrigin, signIn, signInPassword, signInTotp, SignInError } from "@/lib/connection";
import type { Role } from "@/lib/types";
import { useTheme } from "@/lib/theme";
import { Button, Input } from "./ui/primitives";
import { Logo } from "./Logo";

type Step = "account" | "totp" | "token";

const errText = (err: unknown) => (err instanceof SignInError ? err.message : err instanceof Error ? err.message : String(err));

/**
 * Sign-in for the browser dashboard (ADR-008). Accounts sign in with a
 * username and password, then a 6-digit code when 2FA is on. A view-only link
 * (local network) or, on the hub's own computer, the admin token can be
 * pasted on the token tab.
 */
export function LoginScreen({ reason, onSignedIn }: { reason: string | null; onSignedIn: (r: Role) => void }) {
  const [step, setStep] = useState<Step>("account");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [challenge, setChallenge] = useState("");
  const [token, setToken] = useState("");
  const [show, setShow] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { resolved, toggle } = useTheme();
  const local = isLocalOrigin();
  const codeRef = useRef<HTMLInputElement>(null);

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await fn();
    } catch (err) {
      setError(errText(err));
    } finally {
      setBusy(false);
    }
  };

  const submitAccount = (e: FormEvent) => {
    e.preventDefault();
    if (!username.trim() || !password) return;
    void run(async () => {
      const r = await signInPassword(username, password);
      if ("challenge" in r) {
        setChallenge(r.challenge);
        setPassword("");
        setCode("");
        setStep("totp");
        setTimeout(() => codeRef.current?.focus(), 0);
      } else onSignedIn(r.role);
    });
  };
  const submitTotp = (e: FormEvent) => {
    e.preventDefault();
    if (code.replace(/\s+/g, "").length < 6) return;
    void run(async () => onSignedIn(await signInTotp(challenge, code)));
  };
  const submitToken = (e: FormEvent) => {
    e.preventDefault();
    if (!token.trim()) return;
    void run(async () => onSignedIn(await signIn(token)));
  };
  const go = (s: Step) => {
    setError(null);
    setStep(s);
  };

  const errorBox = error && (
    <p id="login-error" role="alert" className="mt-3 text-[12.5px] text-bad">
      {error}
    </p>
  );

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
          <h1 className="mt-4 text-[20px] font-semibold tracking-[-0.015em] text-fg">
            {step === "totp" ? "Two-step verification" : "Sign in to 9AIHub"}
          </h1>
          <p className="mt-1.5 text-[13px] text-muted">
            {step === "totp"
              ? "Enter the 6-digit code from your authenticator app."
              : step === "token"
                ? "Paste the view-only link or token you were given."
                : "Use the account the hub owner gave you."}
          </p>
        </div>

        <div className="rounded-2xl border border-line bg-surface/90 p-5 shadow-pop backdrop-blur">
          {reason && (
            <p role="status" className="mb-4 rounded-lg border border-warn/30 bg-warn/8 px-3 py-2 text-[12.5px] text-fg">
              {reason}
            </p>
          )}

          {step === "account" && (
            <form onSubmit={submitAccount} aria-describedby={error ? "login-error" : undefined}>
              <label htmlFor="username" className="text-[12.5px] font-medium text-fg">
                Username
              </label>
              <div className="relative mt-1.5">
                <UserRound className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-faint" aria-hidden />
                <Input
                  id="username"
                  autoFocus
                  autoComplete="username"
                  autoCapitalize="none"
                  spellCheck={false}
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                  aria-invalid={!!error}
                  className="h-10 pl-9"
                />
              </div>
              <label htmlFor="password" className="mt-3 block text-[12.5px] font-medium text-fg">
                Password
              </label>
              <div className="relative mt-1.5">
                <LockKeyhole className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-faint" aria-hidden />
                <Input
                  id="password"
                  type={show ? "text" : "password"}
                  autoComplete="current-password"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  aria-invalid={!!error}
                  className="h-10 pr-10 pl-9"
                />
                <button
                  type="button"
                  onClick={() => setShow((s) => !s)}
                  aria-label={show ? "Hide password" : "Show password"}
                  className="absolute top-1/2 right-1.5 grid size-7 -translate-y-1/2 place-items-center rounded-md text-faint hover:bg-surface-2 hover:text-fg"
                >
                  {show ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
                </button>
              </div>
              {errorBox}
              <Button
                type="submit"
                variant="primary"
                className="mt-4 h-10 w-full"
                loading={busy}
                disabled={!username.trim() || !password}
              >
                Sign in <ArrowRight />
              </Button>
            </form>
          )}

          {step === "totp" && (
            <form onSubmit={submitTotp}>
              <label htmlFor="code" className="flex items-center gap-1.5 text-[12.5px] font-medium text-fg">
                <Smartphone className="size-3.5 text-accent" aria-hidden /> Authentication code
              </label>
              <Input
                ref={codeRef}
                id="code"
                inputMode="numeric"
                autoComplete="one-time-code"
                pattern="[0-9 ]*"
                maxLength={7}
                placeholder="123 456"
                value={code}
                onChange={(e) => setCode(e.target.value.replace(/[^0-9 ]/g, ""))}
                aria-invalid={!!error}
                aria-describedby={error ? "login-error" : undefined}
                className="mt-1.5 h-12 text-center font-mono text-[22px] tracking-[0.35em]"
              />
              {errorBox}
              <Button
                type="submit"
                variant="primary"
                className="mt-4 h-10 w-full"
                loading={busy}
                disabled={code.replace(/\s+/g, "").length < 6}
              >
                Verify <ArrowRight />
              </Button>
              <button
                type="button"
                onClick={() => go("account")}
                className="mt-3 flex w-full items-center justify-center gap-1 text-[12px] text-faint hover:text-fg"
              >
                <ArrowLeft className="size-3.5" aria-hidden /> Use a different account
              </button>
            </form>
          )}

          {step === "token" && (
            <form onSubmit={submitToken}>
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
                  aria-describedby={error ? "login-error" : "token-help"}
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
              {errorBox ?? (
                <p id="token-help" className="mt-2 text-[12px] text-faint">
                  View-only links work on the hub’s own network only.
                  {local && (
                    <>
                      {" "}
                      On this computer the admin token works too (
                      <code className="font-mono text-muted">9aihub key --show</code>).
                    </>
                  )}
                </p>
              )}
              <Button type="submit" variant="primary" className="mt-4 h-10 w-full" loading={busy} disabled={!token.trim()}>
                Open dashboard <ArrowRight />
              </Button>
            </form>
          )}

          {step !== "totp" && (
            <p className="mt-4 border-t border-line pt-3 text-center text-[12px] text-faint">
              {step === "account" ? (
                <button type="button" onClick={() => go("token")} className="hover:text-fg">
                  Have a view-only link or admin token?
                </button>
              ) : (
                <button type="button" onClick={() => go("account")} className="hover:text-fg">
                  Sign in with an account instead
                </button>
              )}
            </p>
          )}
        </div>

        <p className="mt-4 flex items-center justify-center gap-1.5 text-center text-[11.5px] text-faint">
          <ShieldCheck className="size-3.5 shrink-0" aria-hidden /> Nothing on this hub is visible without signing in.
        </p>
      </main>
    </div>
  );
}
