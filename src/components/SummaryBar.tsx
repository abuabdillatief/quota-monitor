import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  Clock,
  RefreshCw,
  Timer,
} from "lucide-react";

import {
  formatDurationMs,
  formatLocalResetTime,
  formatRelativeAge,
} from "../lib/countdown";
import { formatWindowKind, selectNextUpcomingReset } from "../lib/status";
import type { AccountDashboardView, DashboardSummary } from "../types/quota";

interface SummaryBarProps {
  summary: DashboardSummary;
  accounts: AccountDashboardView[];
  nowMs: number;
  onClickNeedsRelogin?: () => void;
}

export function SummaryBar({
  summary,
  accounts,
  nowMs,
  onClickNeedsRelogin,
}: SummaryBarProps) {
  const nextReset =
    selectNextUpcomingReset(accounts, nowMs) ?? summary.next_upcoming_reset;

  const nextResetDiffMs = nextReset
    ? Date.parse(nextReset.reset_at_utc) - nowMs
    : null;
  const nextResetCountdown =
    nextResetDiffMs !== null && nextResetDiffMs > 0
      ? formatDurationMs(nextResetDiffMs)
      : nextReset
        ? "Resetting…"
        : "None";

  const nextResetLocal = nextReset
    ? formatLocalResetTime(nextReset.reset_at_utc)
    : null;

  return (
    <section
      aria-label="Quota summary"
      className="grid grid-cols-2 gap-2.5 lg:grid-cols-5"
    >
      <div className="rounded-xl border border-zinc-200/80 bg-white px-3 py-2.5 shadow-xs dark:border-zinc-800 dark:bg-zinc-900/70">
        <div className="flex items-center justify-between text-[11px] font-medium text-zinc-500 dark:text-zinc-400">
          <span>Monitored</span>
          <Activity className="h-3.5 w-3.5 text-sky-500" />
        </div>
        <div className="mt-1 font-mono text-xl font-semibold tabular-nums text-zinc-900 dark:text-zinc-50">
          {summary.monitored_accounts}
          <span className="ml-1 text-xs font-normal text-zinc-400">
            / {summary.total_accounts} total
          </span>
        </div>
      </div>

      <div className="rounded-xl border border-zinc-200/80 bg-white px-3 py-2.5 shadow-xs dark:border-zinc-800 dark:bg-zinc-900/70">
        <div className="flex items-center justify-between text-[11px] font-medium text-zinc-500 dark:text-zinc-400">
          <span>Available</span>
          <CheckCircle2 className="h-3.5 w-3.5 text-emerald-500" />
        </div>
        <div className="mt-1 font-mono text-xl font-semibold tabular-nums text-emerald-600 dark:text-emerald-400">
          {summary.available_accounts}
          {summary.near_limit_accounts > 0 && (
            <span className="ml-1.5 text-xs font-normal text-amber-600 dark:text-amber-400">
              ({summary.near_limit_accounts} near limit)
            </span>
          )}
        </div>
      </div>

      <div className="rounded-xl border border-zinc-200/80 bg-white px-3 py-2.5 shadow-xs dark:border-zinc-800 dark:bg-zinc-900/70">
        <div className="flex items-center justify-between text-[11px] font-medium text-zinc-500 dark:text-zinc-400">
          <span>Waiting for reset</span>
          <Timer className="h-3.5 w-3.5 text-rose-500" />
        </div>
        <div className="mt-1 font-mono text-xl font-semibold tabular-nums text-rose-600 dark:text-rose-400">
          {summary.waiting_for_reset_accounts}
          {summary.stale_or_unavailable_accounts > 0 && (
            <span className="ml-1.5 text-xs font-normal text-zinc-500 dark:text-zinc-400">
              · {summary.stale_or_unavailable_accounts} stale/off
            </span>
          )}
        </div>
        {summary.needs_relogin_count > 0 && (
          <button
            type="button"
            onClick={onClickNeedsRelogin}
            className="mt-1 inline-flex items-center gap-1 rounded-full bg-rose-500/15 px-2 py-0.5 text-[10px] font-medium text-rose-700 ring-1 ring-rose-500/30 hover:bg-rose-500/25 dark:text-rose-300"
          >
            <AlertTriangle className="h-3 w-3" />
            {summary.needs_relogin_count} need re-login
          </button>
        )}
      </div>

      <div className="rounded-xl border border-zinc-200/80 bg-white px-3 py-2.5 shadow-xs dark:border-zinc-800 dark:bg-zinc-900/70">
        <div className="flex items-center justify-between text-[11px] font-medium text-zinc-500 dark:text-zinc-400">
          <span>Next upcoming reset</span>
          <Clock className="h-3.5 w-3.5 text-sky-500" />
        </div>
        <div className="mt-1 font-mono text-base font-semibold tabular-nums text-zinc-900 dark:text-zinc-50">
          {nextResetCountdown}
        </div>
        {nextReset ? (
          <div className="mt-0.5 truncate text-[10px] text-zinc-500 dark:text-zinc-400">
            {nextReset.account_name} · {nextReset.model_group} (
            {formatWindowKind(nextReset.window_kind)})
            {nextResetLocal ? ` · ${nextResetLocal}` : ""}
          </div>
        ) : (
          <div className="mt-0.5 text-[10px] text-zinc-400">
            No active reset timers
          </div>
        )}
      </div>

      <div className="col-span-2 rounded-xl border border-zinc-200/80 bg-white px-3 py-2.5 shadow-xs lg:col-span-1 dark:border-zinc-800 dark:bg-zinc-900/70">
        <div className="flex items-center justify-between text-[11px] font-medium text-zinc-500 dark:text-zinc-400">
          <span>Last sync</span>
          <RefreshCw
            className={`h-3.5 w-3.5 text-zinc-400 ${summary.is_polling ? "animate-spin text-sky-500" : ""}`}
          />
        </div>
        <div className="mt-1 font-mono text-base font-semibold tabular-nums text-zinc-900 dark:text-zinc-50">
          {formatRelativeAge(summary.last_successful_sync_utc, nowMs)}
        </div>
        <div className="mt-0.5 truncate text-[10px] text-zinc-500 dark:text-zinc-400">
          {summary.active_cli_version
            ? `agy v${summary.active_cli_version}`
            : "Waiting for CLI"}
        </div>
      </div>
    </section>
  );
}
