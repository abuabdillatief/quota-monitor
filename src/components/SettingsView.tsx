import { useEffect, useState } from "react";
import { Check, Shield } from "lucide-react";

import type { AppSettings } from "../types/quota";

interface SettingsViewProps {
  settings: AppSettings;
  onSave: (settings: AppSettings) => Promise<AppSettings>;
}

export function SettingsView({ settings, onSave }: SettingsViewProps) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [saving, setSaving] = useState(false);
  const [savedNotice, setSavedNotice] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setError(null);
    setSavedNotice(false);
    try {
      const updated = await onSave(draft);
      setDraft(updated);
      setSavedNotice(true);
      setTimeout(() => setSavedNotice(false), 2500);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <form onSubmit={handleSubmit} className="space-y-4">
      <div>
        <h2 className="text-base font-semibold text-zinc-900 dark:text-zinc-50">
          Settings
        </h2>
        <p className="text-xs text-zinc-500 dark:text-zinc-400">
          Configure polling cadence, desktop behavior, theme, and CLI binary location.
        </p>
      </div>

      {error && (
        <div className="rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-700 dark:text-rose-300">
          {error}
        </div>
      )}

      <div className="rounded-xl border border-zinc-200/90 bg-white p-4 shadow-xs dark:border-zinc-800 dark:bg-zinc-900/70">
        <h3 className="text-xs font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400">
          Synchronization
        </h3>
        <div className="mt-3 grid grid-cols-1 gap-4 sm:grid-cols-2">
          <label className="block space-y-1 text-xs">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">
              Polling interval (seconds, min 15s)
            </span>
            <input
              type="number"
              min={15}
              max={3600}
              value={draft.polling_interval_secs}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  polling_interval_secs: Number(e.target.value) || 60,
                })
              }
              className="w-full rounded-lg border border-zinc-300 bg-white px-2.5 py-1.5 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
            />
            <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
              Default is 60s. Exponential backoff (up to 15m) applies automatically on errors.
            </span>
          </label>

          <label className="block space-y-1 text-xs">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">
              Stale data threshold (seconds)
            </span>
            <input
              type="number"
              min={60}
              max={86400}
              value={draft.stale_threshold_secs}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  stale_threshold_secs: Number(e.target.value) || 300,
                })
              }
              className="w-full rounded-lg border border-zinc-300 bg-white px-2.5 py-1.5 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
            />
            <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
              Snapshots older than this (or 3× polling interval) are marked stale.
            </span>
          </label>
        </div>

        <div className="mt-4 grid grid-cols-1 gap-4 sm:grid-cols-2">
          <label className="block space-y-1 text-xs">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">
              Custom <code className="font-mono">agy</code> binary path (optional)
            </span>
            <input
              type="text"
              placeholder="Auto-detect (~/.local/bin/agy or PATH)"
              value={draft.agy_binary_path ?? ""}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  agy_binary_path: e.target.value.trim() ? e.target.value : null,
                })
              }
              className="w-full rounded-lg border border-zinc-300 bg-white px-2.5 py-1.5 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
            />
            <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
              Executed directly without a shell. Leave blank to auto-detect.
            </span>
          </label>

          <label className="block space-y-1 text-xs">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">
              Custom <code className="font-mono">codex</code> binary path (optional)
            </span>
            <input
              type="text"
              placeholder="Auto-detect (~/.local/bin/codex or PATH)"
              value={draft.codex_binary_path ?? ""}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  codex_binary_path: e.target.value.trim() ? e.target.value : null,
                })
              }
              className="w-full rounded-lg border border-zinc-300 bg-white px-2.5 py-1.5 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
            />
            <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
              Executed directly without a shell via <code className="font-mono">codex app-server --stdio</code>.
            </span>
          </label>
        </div>
      </div>

      <div className="rounded-xl border border-zinc-200/90 bg-white p-4 shadow-xs dark:border-zinc-800 dark:bg-zinc-900/70">
        <h3 className="text-xs font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400">
          Appearance & Desktop Shell
        </h3>
        <div className="mt-3 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">
              Theme
            </span>
            <div className="inline-flex rounded-lg border border-zinc-200 bg-zinc-100 p-0.5 dark:border-zinc-700 dark:bg-zinc-950">
              {(["system", "dark", "light"] as const).map((t) => (
                <button
                  key={t}
                  type="button"
                  onClick={() => setDraft({ ...draft, theme: t })}
                  className={`rounded-md px-3 py-1 text-xs font-medium capitalize transition-colors ${
                    draft.theme === t
                      ? "bg-white text-zinc-900 shadow-xs dark:bg-zinc-800 dark:text-zinc-50"
                      : "text-zinc-600 hover:text-zinc-900 dark:text-zinc-400 dark:hover:text-zinc-200"
                  }`}
                >
                  {t}
                </button>
              ))}
            </div>
          </div>

          <label className="flex items-center justify-between rounded-lg border border-zinc-200/80 px-3 py-2 text-xs dark:border-zinc-800">
            <div>
              <div className="font-medium text-zinc-800 dark:text-zinc-200">
                Start at login
              </div>
              <div className="text-[11px] text-zinc-500 dark:text-zinc-400">
                Launch Quota Monitor automatically when you sign into macOS.
              </div>
            </div>
            <input
              type="checkbox"
              checked={draft.start_at_login}
              onChange={(e) =>
                setDraft({ ...draft, start_at_login: e.target.checked })
              }
              className="h-4 w-4 rounded border-zinc-300 text-sky-600 focus:ring-sky-500"
            />
          </label>

          <label className="flex items-center justify-between rounded-lg border border-zinc-200/80 px-3 py-2 text-xs dark:border-zinc-800">
            <div>
              <div className="font-medium text-zinc-800 dark:text-zinc-200">
                Native desktop notifications
              </div>
              <div className="text-[11px] text-zinc-500 dark:text-zinc-400">
                Master toggle for macOS notifications (per-account rules live in Accounts).
              </div>
            </div>
            <input
              type="checkbox"
              checked={draft.notifications_enabled}
              onChange={(e) =>
                setDraft({ ...draft, notifications_enabled: e.target.checked })
              }
              className="h-4 w-4 rounded border-zinc-300 text-sky-600 focus:ring-sky-500"
            />
          </label>
        </div>
      </div>

      <div className="flex items-center justify-between rounded-xl border border-emerald-500/25 bg-emerald-500/8 px-3.5 py-2.5 text-xs text-emerald-900 dark:border-emerald-500/20 dark:bg-emerald-500/10 dark:text-emerald-200">
        <div className="flex items-center gap-2">
          <Shield className="h-4 w-4 shrink-0 text-emerald-600 dark:text-emerald-400" />
          <span>
            Local-only security guarantee: zero credentials stored, zero telemetry,
            zero listening network ports, zero AI quota consumed.
          </span>
        </div>
      </div>

      <div className="flex items-center justify-end gap-3">
        {savedNotice && (
          <span className="inline-flex items-center gap-1 text-xs font-medium text-emerald-600 dark:text-emerald-400">
            <Check className="h-3.5 w-3.5" />
            Settings saved
          </span>
        )}
        <button
          type="submit"
          disabled={saving}
          className="rounded-lg bg-sky-600 px-4 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-sky-500 disabled:opacity-50"
        >
          {saving ? "Saving…" : "Save settings"}
        </button>
      </div>
    </form>
  );
}
