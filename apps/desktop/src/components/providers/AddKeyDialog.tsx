import { useEffect, useId, useState, type FormEvent } from "react";
import { Eye, EyeOff, ExternalLink } from "lucide-react";
import { useAccountMutations } from "@/lib/queries";
import type { ProviderView } from "@/lib/types";
import { Button, Field, Input } from "@/components/ui/primitives";
import { Dialog, useToast } from "@/components/ui/overlay";

/** Quick "add a key" dialog (header button and the command palette's add-key action). */
export function AddKeyDialog({
  open,
  onClose,
  providers,
  initialProvider,
}: {
  open: boolean;
  onClose: () => void;
  providers: ProviderView[];
  initialProvider: string | null;
}) {
  const id = useId();
  const { add } = useAccountMutations();
  const toast = useToast();
  const [provider, setProvider] = useState("");
  const [label, setLabel] = useState("");
  const [key, setKey] = useState("");
  const [baseUrl, setBaseUrl] = useState("");
  const [show, setShow] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      const first = initialProvider ?? providers.find((p) => p.accounts.length === 0)?.id ?? providers[0]?.id ?? "";
      setProvider(first);
      setLabel("");
      setKey("");
      setBaseUrl("");
      setShow(false);
      setErr(null);
      add.reset();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, initialProvider]);

  const p = providers.find((x) => x.id === provider);
  const needsKey = p?.auth_kind !== "none";
  const defaultLabel = p ? (p.accounts.length ? `${p.name} #${p.accounts.length + 1}` : "Default") : "";

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!p) return;
    if (needsKey && !key.trim()) {
      setErr("Paste an API key");
      return;
    }
    if (baseUrl && !/^https?:\/\//.test(baseUrl)) {
      setErr("Base URL must start with http:// or https://");
      return;
    }
    setErr(null);
    add.mutate(
      { provider: p.id, label: label.trim() || defaultLabel, api_key: needsKey ? key.trim() : undefined, base_url: baseUrl.trim() || undefined },
      {
        onSuccess: (acc) => {
          toast({ tone: "success", title: `${p.name} added`, description: `“${acc.label}” is ready to route.` });
          onClose();
        },
      },
    );
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Add provider key"
      description="Stored in your OS keychain. Never written to logs or the database."
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" form={`${id}-form`} loading={add.isPending}>
            Save key
          </Button>
        </>
      }
    >
      <form id={`${id}-form`} onSubmit={submit} className="space-y-4">
        <Field label="Provider" htmlFor={`${id}-prov`}>
          <select
            id={`${id}-prov`}
            value={provider}
            onChange={(e) => setProvider(e.target.value)}
            className="h-8.5 w-full rounded-lg border border-line bg-bg/60 px-2.5 text-[13px] text-fg outline-none focus:border-accent focus:ring-3 focus:ring-accent/20"
          >
            {providers.map((x) => (
              <option key={x.id} value={x.id}>
                {x.name}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Label" htmlFor={`${id}-label`} hint="Helps you tell accounts apart, e.g. “Work” or “Personal”.">
          <Input id={`${id}-label`} value={label} onChange={(e) => setLabel(e.target.value)} placeholder={defaultLabel} autoComplete="off" />
        </Field>
        {needsKey && (
          <Field
            label={
              <span className="flex items-center justify-between">
                API key
                {p?.key_url && (
                  <a href={p.key_url} target="_blank" rel="noreferrer" className="flex items-center gap-1 text-[12px] font-normal text-accent hover:underline">
                    Get a {p.name} key <ExternalLink className="size-3" />
                  </a>
                )}
              </span>
            }
            htmlFor={`${id}-key`}
            error={err && err.includes("key") ? err : null}
          >
            <div className="relative">
              <Input
                id={`${id}-key`}
                type={show ? "text" : "password"}
                value={key}
                onChange={(e) => setKey(e.target.value)}
                placeholder="sk-…"
                autoComplete="off"
                spellCheck={false}
                className="pr-9 font-mono"
                aria-invalid={!!err && err.includes("key")}
                autoFocus
              />
              <button
                type="button"
                onClick={() => setShow((s) => !s)}
                className="absolute top-1/2 right-1.5 grid size-6 -translate-y-1/2 place-items-center rounded text-faint hover:text-fg"
                aria-label={show ? "Hide key" : "Show key"}
              >
                {show ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
              </button>
            </div>
          </Field>
        )}
        <Field
          label={
            <>
              Base URL <span className="font-normal text-faint">(optional)</span>
            </>
          }
          htmlFor={`${id}-url`}
          hint="Override for proxies, Azure-style gateways or a remote Ollama."
          error={err && err.includes("URL") ? err : null}
        >
          <Input id={`${id}-url`} value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} placeholder={p?.base_url} className="font-mono" spellCheck={false} />
        </Field>
        {add.isError && (
          <p role="alert" className="rounded-lg border border-bad/30 bg-bad/6 px-3 py-2 text-[12.5px] text-bad">
            {add.error instanceof Error ? add.error.message : String(add.error)}
          </p>
        )}
      </form>
    </Dialog>
  );
}
