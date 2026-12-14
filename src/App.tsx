import { useCallback, useEffect, useState } from "react";
import {
  AlertCircle,
  Gauge,
  LayoutDashboard,
  Plus,
  RefreshCw,
  Settings,
  Users,
} from "lucide-react";

import { AccountCard } from "./components/AccountCard";
import { AccountsView } from "./components/AccountsView";
import { AddContainerAccountModal } from "./components/AddContainerAccountModal";
import { LimitationBanner } from "./components/LimitationBanner";
import { SettingsView } from "./components/SettingsView";
import { SummaryBar } from "./components/SummaryBar";
import {
  deleteAccount,
  getDashboardState,
  getSettings,
  listenDashboardUpdates,
  refreshNow,
  updateSettings,
  upsertAccount,
} from "./lib/tauri";
import type { AccountInput, AppSettings, DashboardState } from "./types/quota";

type Tab = "dashboard" | "accounts" | "settings";

const DEFAULT_SETTINGS: AppSettings = {
  polling_interval_secs: 60,
  stale_threshold_secs: 300,
  agy_binary_path: null,
  theme: "system",
  start_at_login: false,
  notifications_enabled: true,
};

export function App() {
  const [tab, setTab] = useState<Tab>("dashboard");
  const [dashboard, setDashboard] = useState<DashboardState | null>(null);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [refreshing, setRefreshing] = useState(false);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [bannerDismissed, setBannerDismissed] = useState(false);
  const [addModalOpen, setAddModalOpen] = useState(false);

  // Local 1-second tick for live monospaced countdowns without polling the CLI
  useEffect(() => {
    const id = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, []);

  // Apply Dark / Light / System theme
  useEffect(() => {
    const root = document.documentElement;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const dark =
        settings.theme === "dark" || (settings.theme === "system" && mq.matches);
      root.classList.toggle("dark", dark);
    };
    apply();
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [settings.theme]);

  // Initial load + subscribe to Tauri push events
  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;

    Promise.all([getDashboardState(), getSettings()])
      .then(([dash, cfg]) => {
        if (!active) return;
        setDashboard(dash);
        setSettings(cfg);
      })
      .catch(() => {});

    listenDashboardUpdates((state) => {
      if (active) setDashboard(state);
    }).then((fn) => {
      if (active) unlisten = fn;
      else fn();
    });

    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, []);

  const handleRefresh = useCallback(async () => {
    setRefreshing(true);
    try {
      const updated = await refreshNow();
      setDashboard(updated);
    } finally {
      setRefreshing(false);
    }
  }, []);

  const handleSaveAccount = useCallback(async (input: AccountInput) => {
    await upsertAccount(input);
    const dash = await getDashboardState();
    setDashboard(dash);
  }, []);

  const handleDeleteAccount = useCallback(async (accountId: string) => {
    await deleteAccount(accountId);
    const dash = await getDashboardState();
    setDashboard(dash);
  }, []);

  const handleSaveSettings = useCallback(async (next: AppSettings) => {
    const saved = await updateSettings(next);
    setSettings(saved);
    return saved;
  }, []);

  return (
    <div className="flex min-h-screen flex-col bg-zinc-50 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
      <header className="sticky top-0 z-10 border-b border-zinc-200/80 bg-white/85 backdrop-blur-md dark:border-zinc-800/80 dark:bg-zinc-950/85">
        <div className="mx-auto flex max-w-6xl items-center justify-between gap-4 px-5 py-3">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-sky-500/15 text-sky-600 ring-1 ring-sky-500/30 dark:text-sky-400">
              <Gauge className="h-4.5 w-4.5" />
            </div>
            <div>
              <h1 className="text-sm font-semibold leading-tight text-zinc-900 dark:text-zinc-50">
                Quota Monitor
              </h1>
              <p className="text-[11px] text-zinc-500 dark:text-zinc-400">
                {dashboard?.summary.active_cli_account_email
                  ? `Active: ${dashboard.summary.active_cli_account_email}`
                  : "Local-first AI CLI quota monitor"}
              </p>
            </div>
          </div>

          <nav
            aria-label="Primary navigation"
            className="flex items-center gap-1 rounded-lg border border-zinc-200/90 bg-zinc-100/80 p-0.5 dark:border-zinc-800 dark:bg-zinc-900"
          >
            {(
              [
                ["dashboard", "Dashboard", LayoutDashboard],
                ["accounts", "Accounts", Users],
                ["settings", "Settings", Settings],
              ] as const
            ).map(([id, label, Icon]) => (
              <button
                key={id}
                type="button"
                onClick={() => setTab(id)}
                className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
                  tab === id
                    ? "bg-white text-zinc-900 shadow-xs dark:bg-zinc-800 dark:text-zinc-50"
                    : "text-zinc-600 hover:text-zinc-900 dark:text-zinc-400 dark:hover:text-zinc-100"
                }`}
              >
                <Icon className="h-3.5 w-3.5" />
                {label}
              </button>
            ))}
          </nav>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setAddModalOpen(true)}
              className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-3 py-1.5 text-xs font-medium text-white shadow-xs transition-colors hover:bg-sky-500"
            >
              <Plus className="h-3.5 w-3.5" />
              Add Account
            </button>

            <button
              type="button"
              onClick={handleRefresh}
              disabled={refreshing || dashboard?.summary.is_polling}
              className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 bg-white px-3 py-1.5 text-xs font-medium text-zinc-800 shadow-xs transition-colors hover:bg-zinc-100 disabled:opacity-60 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-100 dark:hover:bg-zinc-800"
            >
              <RefreshCw
                className={`h-3.5 w-3.5 ${refreshing || dashboard?.summary.is_polling ? "animate-spin text-sky-500" : ""}`}
              />
              Refresh
            </button>
          </div>
        </div>
      </header>

      <main className="mx-auto w-full max-w-6xl flex-1 space-y-4 px-5 py-5">
        {dashboard?.summary.last_poll_error && (
          <div className="flex items-start gap-2.5 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-2.5 text-xs text-rose-800 dark:text-rose-200">
            <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-rose-500" />
            <div className="min-w-0 flex-1">
              <span className="font-semibold">CLI sync notice:</span>{" "}
              {dashboard.summary.last_poll_error}
            </div>
          </div>
        )}

        {tab === "dashboard" && dashboard && (
          <>
            <SummaryBar
              summary={dashboard.summary}
              accounts={dashboard.accounts}
              nowMs={nowMs}
            />

            {!bannerDismissed && (
              <LimitationBanner
                compact
                onDismiss={() => setBannerDismissed(true)}
              />
            )}

            {dashboard.accounts.length === 0 ? (
              <div className="rounded-xl border border-dashed border-zinc-300 bg-white/60 px-6 py-12 text-center dark:border-zinc-800 dark:bg-zinc-900/40">
                <p className="text-sm font-medium text-zinc-800 dark:text-zinc-200">
                  No accounts monitored yet
                </p>
                <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                  Sign into Antigravity CLI (<code className="font-mono">agy login</code>)
                  and click <strong>Refresh</strong>, or register accounts in the{" "}
                  <strong>Accounts</strong> tab.
                </p>
              </div>
            ) : (
              <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
                {dashboard.accounts.map((view) => (
                  <AccountCard
                    key={view.account.id}
                    view={view}
                    nowMs={nowMs}
                  />
                ))}
              </div>
            )}
          </>
        )}

        {tab === "accounts" && dashboard && (
          <AccountsView
            accounts={dashboard.accounts}
            providers={dashboard.providers}
            onSave={handleSaveAccount}
            onDelete={handleDeleteAccount}
            onOpenAddContainer={() => setAddModalOpen(true)}
          />
        )}

        {tab === "settings" && (
          <SettingsView settings={settings} onSave={handleSaveSettings} />
        )}
      </main>

      <AddContainerAccountModal
        open={addModalOpen}
        onClose={() => setAddModalOpen(false)}
        onCompleted={(updated) => setDashboard(updated)}
      />
    </div>
  );
}

export default App;
