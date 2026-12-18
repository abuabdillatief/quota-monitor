import { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertCircle,
  ArrowUpDown,
  Gauge,
  LayoutDashboard,
  Plus,
  RefreshCw,
  Settings,
  Sparkles,
  Users,
} from "lucide-react";

import { AccountCard } from "./components/AccountCard";
import { AccountsView } from "./components/AccountsView";
import { AddContainerAccountModal } from "./components/AddContainerAccountModal";
import { LimitationBanner } from "./components/LimitationBanner";
import { SettingsView } from "./components/SettingsView";
import { SummaryBar } from "./components/SummaryBar";
import {
  filterAndSortAccounts,
  getAccountQuotaMetrics,
  getReadyToUseAccounts,
  matchesStatusFilter,
  type ProviderFilter,
  type SortOption,
  type StatusFilter,
} from "./lib/sort";
import { getProviderLabel } from "./lib/status";
import {
  deleteAccount,
  getDashboardState,
  getSettings,
  listenDashboardUpdates,
  refreshNow,
  updateSettings,
  upsertAccount,
} from "./lib/tauri";
import type {
  Account,
  AccountInput,
  AppSettings,
  DashboardState,
} from "./types/quota";

type Tab = "dashboard" | "accounts" | "settings";

const DEFAULT_SETTINGS: AppSettings = {
  polling_interval_secs: 60,
  stale_threshold_secs: 300,
  agy_binary_path: null,
  codex_binary_path: null,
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
  const [reloginAccount, setReloginAccount] = useState<Account | null>(null);

  // Dashboard sorting & filtering state
  const [sortBy, setSortBy] = useState<SortOption>("most_available");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");
  const [providerFilter, setProviderFilter] = useState<ProviderFilter>("all");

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
        settings.theme === "dark" ||
        (settings.theme === "system" && mq.matches);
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

  const readyAccounts = useMemo(
    () => (dashboard ? getReadyToUseAccounts(dashboard.accounts) : []),
    [dashboard],
  );

  const visibleAccounts = useMemo(
    () =>
      dashboard
        ? filterAndSortAccounts(dashboard.accounts, {
            sortBy,
            statusFilter,
            providerFilter,
            nowMs,
          })
        : [],
    [dashboard, sortBy, statusFilter, providerFilter, nowMs],
  );

  const filterCounts = useMemo(() => {
    const all = dashboard?.accounts ?? [];
    return {
      all: all.length,
      available: all.filter((a) => matchesStatusFilter(a, "available")).length,
      waiting_or_low: all.filter((a) => matchesStatusFilter(a, "waiting_or_low"))
        .length,
      needs_relogin: all.filter((a) => matchesStatusFilter(a, "needs_relogin"))
        .length,
    };
  }, [dashboard]);

  return (
    <div className="flex min-h-screen flex-col bg-zinc-50 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
      <header className="sticky top-0 z-10 border-b border-zinc-200/80 bg-white/85 backdrop-blur-md dark:border-zinc-800/80 dark:bg-zinc-950/85">
        <div className="mx-auto flex max-w-6xl items-center justify-between gap-4 px-5 py-2.5">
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
              onClick={() => {
                setReloginAccount(null);
                setAddModalOpen(true);
              }}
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

      <main className="mx-auto w-full max-w-6xl flex-1 space-y-3 px-5 py-3.5">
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
              onClickNeedsRelogin={() => setStatusFilter("needs_relogin")}
            />

            {readyAccounts.length > 0 && (
              <section
                aria-label="Ready to use now"
                className="flex items-center gap-2 overflow-x-auto rounded-xl border border-emerald-500/25 bg-emerald-500/8 px-3.5 py-2.5 dark:border-emerald-500/20 dark:bg-emerald-500/10"
              >
                <span className="inline-flex shrink-0 items-center gap-1.5 text-xs font-semibold text-emerald-800 dark:text-emerald-300">
                  <Sparkles className="h-3.5 w-3.5" />
                  Ready to use now:
                </span>
                <div className="flex items-center gap-2">
                  {readyAccounts.map((v) => {
                    const m = getAccountQuotaMetrics(v);
                    return (
                      <span
                        key={v.account.id}
                        className="inline-flex shrink-0 items-center gap-1.5 rounded-full border border-emerald-500/30 bg-white/85 px-2.5 py-1 text-xs text-zinc-900 shadow-2xs dark:bg-zinc-900/85 dark:text-zinc-100"
                      >
                        <span className="font-semibold">
                          {v.account.display_name}
                        </span>
                        <span className="text-[10px] text-zinc-500 dark:text-zinc-400">
                          {getProviderLabel(v.account.provider_id)}
                        </span>
                        {m.minFiveHourPct !== null && (
                          <span className="font-mono text-[11px] font-bold text-emerald-700 dark:text-emerald-400">
                            {Math.round(m.minFiveHourPct)}% 5h
                          </span>
                        )}
                        {m.minWeeklyPct !== null && (
                          <span className="font-mono text-[11px] font-semibold text-zinc-600 dark:text-zinc-300">
                            {Math.round(m.minWeeklyPct)}%{" "}
                            {m.minFiveHourPct !== null ? "7d" : "left"}
                          </span>
                        )}
                      </span>
                    );
                  })}
                </div>
              </section>
            )}

            {!bannerDismissed && (
              <LimitationBanner
                compact
                onDismiss={() => setBannerDismissed(true)}
              />
            )}

            {dashboard.accounts.length > 0 && (
              <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-xl border border-zinc-200/80 bg-white px-3.5 py-2.5 shadow-2xs dark:border-zinc-800 dark:bg-zinc-900/70">
                <div className="flex flex-wrap items-center gap-1.5">
                  {(
                    [
                      ["all", "All", filterCounts.all],
                      ["available", "Available", filterCounts.available],
                      [
                        "waiting_or_low",
                        "Waiting / Low",
                        filterCounts.waiting_or_low,
                      ],
                      [
                        "needs_relogin",
                        "Needs Re-login",
                        filterCounts.needs_relogin,
                      ],
                    ] as const
                  ).map(([id, label, count]) => {
                    const isAlert = id === "needs_relogin" && count > 0;
                    const active = statusFilter === id;
                    return (
                      <button
                        key={id}
                        type="button"
                        onClick={() => setStatusFilter(id)}
                        className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-medium transition-colors ${
                          active
                            ? isAlert
                              ? "bg-rose-600 text-white"
                              : "bg-zinc-900 text-white dark:bg-zinc-100 dark:text-zinc-900"
                            : isAlert
                              ? "bg-rose-500/15 text-rose-700 ring-1 ring-rose-500/35 hover:bg-rose-500/25 dark:text-rose-300"
                              : "bg-zinc-100 text-zinc-600 hover:bg-zinc-200 dark:bg-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-700"
                        }`}
                      >
                        <span>{label}</span>
                        <span className="font-mono text-[10px] opacity-80">
                          {count}
                        </span>
                      </button>
                    );
                  })}
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <div className="inline-flex rounded-lg border border-zinc-200 bg-zinc-100/80 p-0.5 text-xs dark:border-zinc-800 dark:bg-zinc-950">
                    {(
                      [
                        ["all", "All CLIs"],
                        ["agy", "Antigravity"],
                        ["codex", "Codex"],
                      ] as const
                    ).map(([id, label]) => (
                      <button
                        key={id}
                        type="button"
                        onClick={() => setProviderFilter(id)}
                        className={`rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors ${
                          providerFilter === id
                            ? "bg-white text-zinc-900 shadow-2xs dark:bg-zinc-800 dark:text-zinc-50"
                            : "text-zinc-600 hover:text-zinc-900 dark:text-zinc-400 dark:hover:text-zinc-100"
                        }`}
                      >
                        {label}
                      </button>
                    ))}
                  </div>

                  <label className="inline-flex items-center gap-1.5 text-xs text-zinc-500 dark:text-zinc-400">
                    <ArrowUpDown className="h-3.5 w-3.5" />
                    <select
                      aria-label="Sort accounts by"
                      value={sortBy}
                      onChange={(e) => setSortBy(e.target.value as SortOption)}
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1 text-xs font-medium text-zinc-800 dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-100"
                    >
                      <option value="most_available">Most Available</option>
                      <option value="next_reset">Next Reset Soonest</option>
                      <option value="name">Account Name (A–Z)</option>
                      <option value="provider">Provider (agy / codex)</option>
                    </select>
                  </label>
                </div>
              </div>
            )}

            {dashboard.accounts.length === 0 ? (
              <div className="rounded-xl border border-dashed border-zinc-300 bg-white/60 px-6 py-12 text-center dark:border-zinc-800 dark:bg-zinc-900/40">
                <p className="text-sm font-medium text-zinc-800 dark:text-zinc-200">
                  No accounts monitored yet
                </p>
                <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                  Sign into Antigravity (<code className="font-mono">agy login</code>) or Codex (
                  <code className="font-mono">codex login</code>) and click <strong>Refresh</strong>,
                  or click <strong>+ Add Account</strong> for an isolated container.
                </p>
              </div>
            ) : visibleAccounts.length === 0 ? (
              <div className="rounded-xl border border-dashed border-zinc-300 bg-white/60 px-6 py-10 text-center text-xs text-zinc-500 dark:border-zinc-800 dark:bg-zinc-900/40 dark:text-zinc-400">
                No accounts match the current filter.{" "}
                <button
                  type="button"
                  onClick={() => {
                    setStatusFilter("all");
                    setProviderFilter("all");
                  }}
                  className="font-medium text-sky-600 underline hover:text-sky-500 dark:text-sky-400"
                >
                  Clear filters
                </button>
              </div>
            ) : (
              <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
                {visibleAccounts.map((view) => (
                  <AccountCard
                    key={view.account.id}
                    view={view}
                    nowMs={nowMs}
                    onReloginContainer={(acct) => {
                      setReloginAccount(acct);
                      setAddModalOpen(true);
                    }}
                    onRefresh={handleRefresh}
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
            onOpenAddContainer={() => {
              setReloginAccount(null);
              setAddModalOpen(true);
            }}
          />
        )}

        {tab === "settings" && (
          <SettingsView settings={settings} onSave={handleSaveSettings} />
        )}
      </main>

      <AddContainerAccountModal
        open={addModalOpen}
        reloginAccount={reloginAccount}
        onClose={() => {
          setAddModalOpen(false);
          setReloginAccount(null);
        }}
        onCompleted={(updated) => setDashboard(updated)}
      />
    </div>
  );
}

export default App;
