import { useState } from "react";
import { Bell, Box, Pencil, Plus, Terminal, Trash2, UserCheck, X } from "lucide-react";

import {
  isContainerProfile,
  type Account,
  type AccountDashboardView,
  type AccountInput,
  type ProviderCapabilities,
} from "../types/quota";
import { LimitationBanner } from "./LimitationBanner";

interface AccountsViewProps {
  accounts: AccountDashboardView[];
  providers: ProviderCapabilities[];
  onSave: (input: AccountInput) => Promise<void>;
  onDelete: (accountId: string) => Promise<void>;
  onOpenAddContainer: () => void;
}

function emptyInput(defaultProvider: string): AccountInput {
  return {
    id: null,
    provider_id: defaultProvider,
    display_name: "",
    verified_account_id: "",
    email: null,
    profile_ref: null,
    monitoring_enabled: true,
    notify_on_5h_reset: true,
    notify_on_weekly_reset: true,
    notify_on_available: true,
    notify_on_low_quota: true,
    notify_on_monitoring_error: true,
    notify_on_stale: false,
  };
}

function fromAccount(acct: Account): AccountInput {
  return {
    id: acct.id,
    provider_id: acct.provider_id,
    display_name: acct.display_name,
    verified_account_id: acct.verified_account_id,
    email: acct.email,
    profile_ref: acct.profile_ref,
    monitoring_enabled: acct.monitoring_enabled,
    notify_on_5h_reset: acct.notify_on_5h_reset,
    notify_on_weekly_reset: acct.notify_on_weekly_reset,
    notify_on_available: acct.notify_on_available,
    notify_on_low_quota: acct.notify_on_low_quota,
    notify_on_monitoring_error: acct.notify_on_monitoring_error,
    notify_on_stale: acct.notify_on_stale,
  };
}

export function AccountsView({
  accounts,
  providers,
  onSave,
  onDelete,
  onOpenAddContainer,
}: AccountsViewProps) {
  const defaultProvider = providers[0]?.provider_id ?? "agy";
  const [form, setForm] = useState<AccountInput | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!form) return;
    setError(null);
    setSaving(true);
    try {
      await onSave({
        ...form,
        email: form.verified_account_id.includes("@")
          ? form.verified_account_id.trim().toLowerCase()
          : form.email,
      });
      setForm(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="text-base font-semibold text-zinc-900 dark:text-zinc-50">
            Account Registry
          </h2>
          <p className="text-xs text-zinc-500 dark:text-zinc-400">
            Register accounts you switch between and configure per-account alerts.
            Active CLI accounts are also auto-registered on first verified poll.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={onOpenAddContainer}
            className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-3 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-sky-500"
          >
            <Box className="h-3.5 w-3.5" />
            Add Isolated Account
          </button>
          <button
            type="button"
            onClick={() => {
              setError(null);
              setForm(emptyInput(defaultProvider));
            }}
            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-300 bg-white px-3 py-1.5 text-xs font-medium text-zinc-700 shadow-xs hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800"
          >
            <Plus className="h-3.5 w-3.5" />
            Register manually
          </button>
        </div>
      </div>

      <LimitationBanner />

      {form && (
        <form
          onSubmit={handleSubmit}
          className="rounded-xl border border-zinc-200 bg-white p-4 shadow-xs dark:border-zinc-800 dark:bg-zinc-900/80"
        >
          <div className="mb-3 flex items-center justify-between">
            <h3 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              {form.id ? "Edit account" : "Register account"}
            </h3>
            <button
              type="button"
              onClick={() => setForm(null)}
              className="rounded p-1 text-zinc-400 hover:bg-zinc-100 hover:text-zinc-700 dark:hover:bg-zinc-800"
            >
              <X className="h-4 w-4" />
            </button>
          </div>

          {error && (
            <div className="mb-3 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-700 dark:text-rose-300">
              {error}
            </div>
          )}

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
            <label className="block space-y-1 text-xs">
              <span className="font-medium text-zinc-700 dark:text-zinc-300">
                CLI Provider
              </span>
              <select
                value={form.provider_id}
                onChange={(e) =>
                  setForm({ ...form, provider_id: e.target.value })
                }
                className="w-full rounded-lg border border-zinc-300 bg-white px-2.5 py-1.5 text-xs dark:border-zinc-700 dark:bg-zinc-950"
              >
                {providers.map((p) => (
                  <option key={p.provider_id} value={p.provider_id}>
                    {p.display_name}
                  </option>
                ))}
              </select>
            </label>

            <label className="block space-y-1 text-xs">
              <span className="font-medium text-zinc-700 dark:text-zinc-300">
                Display name
              </span>
              <input
                type="text"
                required
                placeholder="e.g. Personal Pro"
                value={form.display_name}
                onChange={(e) =>
                  setForm({ ...form, display_name: e.target.value })
                }
                className="w-full rounded-lg border border-zinc-300 bg-white px-2.5 py-1.5 text-xs dark:border-zinc-700 dark:bg-zinc-950"
              />
            </label>

            <label className="block space-y-1 text-xs">
              <span className="font-medium text-zinc-700 dark:text-zinc-300">
                Verified email / account ID
              </span>
              <input
                type="email"
                required
                placeholder="you@example.com"
                value={form.verified_account_id}
                onChange={(e) =>
                  setForm({ ...form, verified_account_id: e.target.value })
                }
                className="w-full rounded-lg border border-zinc-300 bg-white px-2.5 py-1.5 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
              />
            </label>
          </div>

          <div className="mt-4 border-t border-zinc-200 pt-3 dark:border-zinc-800">
            <div className="mb-2 flex items-center gap-1.5 text-xs font-medium text-zinc-700 dark:text-zinc-300">
              <Bell className="h-3.5 w-3.5 text-sky-500" />
              Monitoring & per-account notifications
            </div>
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
              {(
                [
                  ["monitoring_enabled", "Enable monitoring"],
                  ["notify_on_5h_reset", "5-hour quota reset"],
                  ["notify_on_weekly_reset", "Weekly quota reset"],
                  ["notify_on_available", "Account becomes available"],
                  ["notify_on_low_quota", "Quota drops below 20%"],
                  ["notify_on_monitoring_error", "Monitoring stops working"],
                  ["notify_on_stale", "Data becomes stale"],
                ] as const
              ).map(([field, label]) => (
                <label
                  key={field}
                  className="flex items-center gap-2 rounded-lg border border-zinc-200/80 px-2.5 py-1.5 text-xs dark:border-zinc-800"
                >
                  <input
                    type="checkbox"
                    checked={form[field]}
                    onChange={(e) =>
                      setForm({ ...form, [field]: e.target.checked })
                    }
                    className="rounded border-zinc-300 text-sky-600 focus:ring-sky-500"
                  />
                  <span className="text-zinc-700 dark:text-zinc-300">
                    {label}
                  </span>
                </label>
              ))}
            </div>
          </div>

          <div className="mt-4 flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setForm(null)}
              className="rounded-lg border border-zinc-300 px-3 py-1.5 text-xs font-medium text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-300 dark:hover:bg-zinc-800"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={saving}
              className="rounded-lg bg-sky-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-sky-500 disabled:opacity-50"
            >
              {saving ? "Saving…" : "Save account"}
            </button>
          </div>
        </form>
      )}

      <div className="space-y-2.5">
        {accounts.length === 0 ? (
          <div className="rounded-xl border border-dashed border-zinc-300 bg-white/50 px-4 py-8 text-center text-xs text-zinc-500 dark:border-zinc-800 dark:bg-zinc-900/30 dark:text-zinc-400">
            No accounts registered yet. Click <strong>Add account</strong> or run
            a refresh while signed into <code className="font-mono">agy</code>.
          </div>
        ) : (
          accounts.map(({ account }) => (
            <div
              key={account.id}
              className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-zinc-200/90 bg-white px-4 py-3 shadow-xs dark:border-zinc-800 dark:bg-zinc-900/70"
            >
              <div className="min-w-0">
                <div className="flex items-center gap-2">
                  <span className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                    {account.display_name}
                  </span>
                  <span className="rounded bg-zinc-100 px-1.5 py-0.5 font-mono text-[10px] uppercase text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300">
                    {account.provider_id}
                  </span>
                  {isContainerProfile(account.profile_ref) ? (
                    <span className="inline-flex items-center gap-1 rounded-full bg-indigo-500/15 px-2 py-0.5 text-[10px] font-medium text-indigo-700 dark:text-indigo-300">
                      <Box className="h-3 w-3" />
                      Container · Live
                    </span>
                  ) : account.is_currently_active ? (
                    <span className="inline-flex items-center gap-1 rounded-full bg-sky-500/15 px-2 py-0.5 text-[10px] font-medium text-sky-700 dark:text-sky-300">
                      <UserCheck className="h-3 w-3" />
                      Local CLI · Active
                    </span>
                  ) : (
                    <span className="inline-flex items-center gap-1 rounded-full bg-zinc-500/10 px-2 py-0.5 text-[10px] font-medium text-zinc-600 dark:text-zinc-400">
                      <Terminal className="h-3 w-3" />
                      Local CLI
                    </span>
                  )}
                  {!account.monitoring_enabled && (
                    <span className="rounded bg-zinc-200 px-1.5 py-0.5 text-[10px] text-zinc-600 dark:bg-zinc-800 dark:text-zinc-400">
                      Monitoring paused
                    </span>
                  )}
                </div>
                <div className="mt-0.5 font-mono text-xs text-zinc-500 dark:text-zinc-400">
                  {account.email ?? account.verified_account_id}
                </div>
              </div>

              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => {
                    setError(null);
                    setForm(fromAccount(account));
                  }}
                  className="inline-flex items-center gap-1 rounded-lg border border-zinc-200 px-2.5 py-1 text-xs font-medium text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-300 dark:hover:bg-zinc-800"
                >
                  <Pencil className="h-3 w-3" />
                  Edit
                </button>

                {confirmDeleteId === account.id ? (
                  <button
                    type="button"
                    onClick={async () => {
                      await onDelete(account.id);
                      setConfirmDeleteId(null);
                    }}
                    className="rounded-lg bg-rose-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-rose-500"
                  >
                    {isContainerProfile(account.profile_ref)
                      ? "Delete account + container"
                      : "Confirm delete"}
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={() => setConfirmDeleteId(account.id)}
                    className="inline-flex items-center gap-1 rounded-lg border border-rose-200 px-2.5 py-1 text-xs font-medium text-rose-700 hover:bg-rose-50 dark:border-rose-900/60 dark:text-rose-400 dark:hover:bg-rose-950/50"
                  >
                    <Trash2 className="h-3 w-3" />
                    Delete
                  </button>
                )}
              </div>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
