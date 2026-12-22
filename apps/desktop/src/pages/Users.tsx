// Users (ADR-008): the owner creates, disables and deletes basic accounts.
// Basic accounts sign in to see their own keys' usage and to chat.
import { useState, type FormEvent, type ReactNode } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { KeyRound, LockOpen, MoreHorizontal, Plus, RefreshCw, ShieldOff, Trash2, UserPlus, Users } from "lucide-react";
import { api } from "@/lib/api";
import { qk, useUsers } from "@/lib/queries";
import type { HubUser, UserPatch } from "@/lib/types";
import { fmtRelative } from "@/lib/format";
import { navigate } from "@/lib/router";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, CopyButton, EmptyState, ErrorState, Field, Input, PageHeader, Skeleton } from "@/components/ui/primitives";
import { ConfirmDialog, Dialog, useToast } from "@/components/ui/overlay";

const errMsg = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** A readable random password (no look-alike characters). */
function generatePassword(): string {
  const a = "abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
  const buf = new Uint32Array(16);
  crypto.getRandomValues(buf);
  const s = Array.from(buf, (n) => a[n % a.length]).join("");
  return `${s.slice(0, 4)}-${s.slice(4, 8)}-${s.slice(8, 12)}-${s.slice(12, 16)}`;
}

function UserStatus({ u }: { u: HubUser }) {
  if (u.disabled) return <Badge tone="bad">Disabled</Badge>;
  if (u.locked_until_ms > Date.now()) return <Badge tone="warn">Locked</Badge>;
  return <Badge tone="good">Active</Badge>;
}

export function UsersPage() {
  const users = useUsers();
  const qc = useQueryClient();
  const toast = useToast();
  const [adding, setAdding] = useState(false);
  const [resetting, setResetting] = useState<HubUser | null>(null);
  const [deleting, setDeleting] = useState<HubUser | null>(null);
  const [menu, setMenu] = useState<string | null>(null);

  const refresh = () => qc.invalidateQueries({ queryKey: qk.users });
  const patch = useMutation({
    mutationFn: ({ id, ...b }: UserPatch & { id: string }) => api.patchUser(id, b),
    onSuccess: (u, v) => {
      void refresh();
      setMenu(null);
      const what =
        v.disabled === true
          ? `${u.username} is disabled and signed out`
          : v.disabled === false
            ? `${u.username} can sign in again`
            : v.unlock
              ? `${u.username} is unlocked`
              : v.reset_totp
                ? `2FA removed for ${u.username}`
                : `Password changed for ${u.username}`;
      toast({ tone: "success", title: what });
    },
    onError: (e) => toast({ tone: "error", title: "Couldn’t update the account", description: errMsg(e) }),
  });
  const remove = useMutation({
    mutationFn: (id: string) => api.deleteUser(id),
    onSuccess: () => {
      void refresh();
      void qc.invalidateQueries({ queryKey: qk.keys });
      setDeleting(null);
      toast({ tone: "success", title: "Account deleted", description: "Its keys stopped working." });
    },
    onError: (e) => toast({ tone: "error", title: "Couldn’t delete", description: errMsg(e) }),
  });

  const list = users.data ?? [];

  return (
    <>
      <PageHeader
        title="Users"
        description="Accounts that can sign in. Basic accounts see only their own keys and usage, and chat through their keys."
        actions={
          <Button variant="primary" size="sm" onClick={() => setAdding(true)}>
            <UserPlus /> Add user
          </Button>
        }
      />

      {users.isLoading ? (
        <Skeleton className="h-60 rounded-xl" />
      ) : users.isError ? (
        <ErrorState error={users.error} onRetry={() => users.refetch()} />
      ) : !list.length ? (
        <Card>
          <EmptyState
            icon={<Users />}
            title="No accounts yet"
            description="The owner account is created when you turn on public access (Settings › Public access), or with `9aihub user add --owner`."
          />
        </Card>
      ) : (
        <Card className="overflow-visible">
          <div className="overflow-x-auto">
            <table className="w-full text-[13px]">
              <thead>
                <tr className="border-b border-line text-left text-[11.5px] text-faint">
                  <th className="px-4 py-2.5 font-medium">User</th>
                  <th className="px-2 py-2.5 font-medium">Status</th>
                  <th className="px-2 py-2.5 font-medium">2FA</th>
                  <th className="px-2 py-2.5 text-right font-medium">Keys</th>
                  <th className="hidden px-2 py-2.5 text-right font-medium sm:table-cell">Sessions</th>
                  <th className="hidden px-2 py-2.5 font-medium md:table-cell">Last sign-in</th>
                  <th className="px-4 py-2.5" />
                </tr>
              </thead>
              <tbody>
                {list.map((u) => {
                  const owner = u.role === "owner";
                  const locked = u.locked_until_ms > Date.now();
                  return (
                    <tr key={u.id} className={cn("border-b border-line/60 last:border-0", u.disabled && "text-faint")}>
                      <td className="px-4 py-2.5">
                        <span className="flex items-center gap-2">
                          <span className="grid size-7 shrink-0 place-items-center rounded-full bg-surface-2 text-[12px] font-semibold text-muted uppercase">
                            {u.username.slice(0, 1)}
                          </span>
                          <span className="min-w-0">
                            <span className="block truncate font-medium">{u.username}</span>
                            <span className="block text-[11px] text-faint">{owner ? "Owner" : "Basic"} · since {new Date(u.created_at_ms).toLocaleDateString()}</span>
                          </span>
                        </span>
                      </td>
                      <td className="px-2 py-2.5">
                        <UserStatus u={u} />
                      </td>
                      <td className="px-2 py-2.5">{u.totp_enabled ? <Badge tone="accent">On</Badge> : <Badge tone="outline">Off</Badge>}</td>
                      <td className="px-2 py-2.5 text-right tabular">
                        <button className="hover:text-accent" onClick={() => navigate("keys")} title="Manage keys">
                          {u.keys ?? 0}
                        </button>
                      </td>
                      <td className="hidden px-2 py-2.5 text-right text-muted tabular sm:table-cell">{u.sessions ?? 0}</td>
                      <td className="hidden px-2 py-2.5 text-muted md:table-cell">{u.last_login_ms ? fmtRelative(u.last_login_ms) : "never"}</td>
                      <td className="relative px-4 py-2.5 text-right">
                        <Button
                          size="icon-sm"
                          variant="ghost"
                          aria-label={`Actions for ${u.username}`}
                          aria-expanded={menu === u.id}
                          onClick={() => setMenu(menu === u.id ? null : u.id)}
                        >
                          <MoreHorizontal />
                        </Button>
                        {menu === u.id && (
                          <div
                            role="menu"
                            className="absolute top-10 right-4 z-20 w-52 rounded-lg border border-line bg-elevated p-1 text-left shadow-pop"
                            onMouseLeave={() => setMenu(null)}
                          >
                            {!owner && (
                              <MenuItem
                                icon={u.disabled ? <RefreshCw /> : <ShieldOff />}
                                onClick={() => patch.mutate({ id: u.id, disabled: !u.disabled })}
                              >
                                {u.disabled ? "Enable account" : "Disable account"}
                              </MenuItem>
                            )}
                            <MenuItem icon={<KeyRound />} onClick={() => {
                                setResetting(u);
                                setMenu(null);
                              }}>
                              Set a new password
                            </MenuItem>
                            {locked && (
                              <MenuItem icon={<LockOpen />} onClick={() => patch.mutate({ id: u.id, unlock: true })}>
                                Unlock now
                              </MenuItem>
                            )}
                            {u.totp_enabled && (
                              <MenuItem icon={<ShieldOff />} onClick={() => patch.mutate({ id: u.id, reset_totp: true })}>
                                Remove 2FA
                              </MenuItem>
                            )}
                            {!owner && (
                              <MenuItem icon={<Trash2 />} danger onClick={() => {
                                  setDeleting(u);
                                  setMenu(null);
                                }}>
                                Delete account
                              </MenuItem>
                            )}
                          </div>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </Card>
      )}
      <p className="mt-4 text-[12px] text-faint">
        Disabling an account or setting a new password signs it out everywhere. Lost the owner password? On the hub’s computer run{" "}
        <code className="font-mono text-muted">9aihub user reset-password &lt;owner&gt; --reset-totp</code>.
      </p>

      <AddUserDialog open={adding} onClose={() => setAdding(false)} />
      <PasswordDialog
        user={resetting}
        onClose={() => setResetting(null)}
        busy={patch.isPending}
        onSave={(password) => resetting && patch.mutate({ id: resetting.id, password }, { onSuccess: () => setResetting(null) })}
      />
      <ConfirmDialog
        open={!!deleting}
        onClose={() => setDeleting(null)}
        onConfirm={() => deleting && remove.mutate(deleting.id)}
        loading={remove.isPending}
        title={`Delete ${deleting?.username}?`}
        description="The account, its sessions and its keys are removed. Request history stays in Usage."
        confirmLabel="Delete account"
      />
    </>
  );
}

function MenuItem({ icon, children, onClick, danger }: { icon: ReactNode; children: ReactNode; onClick: () => void; danger?: boolean }) {
  return (
    <button
      role="menuitem"
      onClick={onClick}
      className={cn(
        "flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-[12.5px] hover:bg-surface-2 [&_svg]:size-3.5",
        danger ? "text-bad" : "text-fg",
      )}
    >
      {icon}
      {children}
    </button>
  );
}

function AddUserDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const qc = useQueryClient();
  const toast = useToast();
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState(generatePassword);
  const create = useMutation({
    mutationFn: () => api.createUser({ username: username.trim(), password }),
    onSuccess: (u) => {
      void qc.invalidateQueries({ queryKey: qk.users });
      toast({ tone: "success", title: `${u.username} can sign in now`, description: "Create a key for them on the Keys page." });
      setUsername("");
      setPassword(generatePassword());
      onClose();
    },
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    create.mutate();
  };
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Add a basic account"
      description="They can see their own keys’ usage and chat with their keys. They can’t change providers, settings or other accounts."
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" form="add-user" loading={create.isPending} disabled={!username.trim() || password.length < 10}>
            <Plus /> Add user
          </Button>
        </>
      }
    >
      <form id="add-user" onSubmit={submit} className="space-y-3">
        <Field label="Username" htmlFor="u-name" hint="2–32 letters, digits, “.”, “_” or “-”.">
          <Input id="u-name" autoFocus autoCapitalize="none" spellCheck={false} value={username} onChange={(e) => setUsername(e.target.value)} />
        </Field>
        <Field label="Password" htmlFor="u-pass" hint="At least 10 characters. Send it to them privately; they can change it after signing in.">
          <div className="flex gap-2">
            <Input id="u-pass" className="font-mono" value={password} onChange={(e) => setPassword(e.target.value)} />
            <CopyButton value={password} />
            <Button size="icon" variant="outline" aria-label="Generate another password" onClick={() => setPassword(generatePassword())}>
              <RefreshCw />
            </Button>
          </div>
        </Field>
        {create.error && (
          <p role="alert" className="text-[12.5px] text-bad">
            {errMsg(create.error)}
          </p>
        )}
      </form>
    </Dialog>
  );
}

function PasswordDialog({ user, onClose, onSave, busy }: { user: HubUser | null; onClose: () => void; onSave: (p: string) => void; busy: boolean }) {
  const [password, setPassword] = useState(generatePassword);
  return (
    <Dialog
      open={!!user}
      onClose={onClose}
      title={`New password for ${user?.username}`}
      description="Their sessions end now; they sign in again with this password."
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" loading={busy} disabled={password.length < 10} onClick={() => onSave(password)}>
            Set password
          </Button>
        </>
      }
    >
      <div className="flex gap-2">
        <Input aria-label="New password" className="font-mono" value={password} onChange={(e) => setPassword(e.target.value)} />
        <CopyButton value={password} />
        <Button size="icon" variant="outline" aria-label="Generate another password" onClick={() => setPassword(generatePassword())}>
          <RefreshCw />
        </Button>
      </div>
    </Dialog>
  );
}
