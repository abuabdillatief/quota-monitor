import { partitionModelGroups } from "./modelGroups";
import type { AccountDashboardView, AccountStatus } from "../types/quota";

export type SortOption = "most_available" | "next_reset" | "name" | "provider";
export type StatusFilter = "all" | "available" | "waiting_or_low" | "needs_relogin";
export type ProviderFilter = "all" | "agy" | "codex";

export interface AccountQuotaMetrics {
  minFiveHourPct: number | null;
  minWeeklyPct: number | null;
  primaryRemainingPct: number | null;
}

export function getAccountQuotaMetrics(
  view: AccountDashboardView,
): AccountQuotaMetrics {
  const { primary } = partitionModelGroups(
    view.account.provider_id,
    view.model_groups,
  );
  const targetGroups = primary ? [primary] : view.model_groups;

  let min5h: number | null = null;
  let min7d: number | null = null;

  for (const g of targetGroups) {
    if (g.five_hour_remaining_pct !== null) {
      min5h =
        min5h === null
          ? g.five_hour_remaining_pct
          : Math.min(min5h, g.five_hour_remaining_pct);
    }
    if (g.weekly_remaining_pct !== null) {
      min7d =
        min7d === null
          ? g.weekly_remaining_pct
          : Math.min(min7d, g.weekly_remaining_pct);
    }
  }

  const primaryRemainingPct = min5h !== null ? min5h : min7d;
  return {
    minFiveHourPct: min5h,
    minWeeklyPct: min7d,
    primaryRemainingPct,
  };
}

function statusSortRank(status: AccountStatus): number {
  switch (status) {
    case "available":
      return 0;
    case "near_limit":
      return 1;
    case "waiting_for_reset":
      return 2;
    case "exhausted":
      return 3;
    case "stale":
      return 4;
    case "monitoring_unavailable":
      return 5;
    case "needs_relogin":
      return 6;
  }
}

export function matchesStatusFilter(
  view: AccountDashboardView,
  filter: StatusFilter,
): boolean {
  switch (filter) {
    case "all":
      return true;
    case "available":
      return view.status === "available" || view.status === "near_limit";
    case "waiting_or_low":
      return (
        view.status === "near_limit" ||
        view.status === "waiting_for_reset" ||
        view.status === "exhausted"
      );
    case "needs_relogin":
      return view.needs_relogin || view.status === "needs_relogin";
  }
}

export function matchesProviderFilter(
  view: AccountDashboardView,
  providerFilter: ProviderFilter,
): boolean {
  if (providerFilter === "all") return true;
  return view.account.provider_id === providerFilter;
}

export function filterAndSortAccounts(
  accounts: AccountDashboardView[],
  options: {
    sortBy: SortOption;
    statusFilter: StatusFilter;
    providerFilter: ProviderFilter;
    nowMs: number;
  },
): AccountDashboardView[] {
  const { sortBy, statusFilter, providerFilter, nowMs } = options;

  const filtered = accounts.filter(
    (v) =>
      matchesStatusFilter(v, statusFilter) &&
      matchesProviderFilter(v, providerFilter),
  );

  return [...filtered].sort((a, b) => {
    switch (sortBy) {
      case "most_available": {
        const rankDiff = statusSortRank(a.status) - statusSortRank(b.status);
        if (rankDiff !== 0) return rankDiff;
        const ma = getAccountQuotaMetrics(a);
        const mb = getAccountQuotaMetrics(b);
        const p5Diff =
          (mb.primaryRemainingPct ?? -1) - (ma.primaryRemainingPct ?? -1);
        if (Math.abs(p5Diff) > 0.01) return p5Diff;
        const p7Diff = (mb.minWeeklyPct ?? -1) - (ma.minWeeklyPct ?? -1);
        if (Math.abs(p7Diff) > 0.01) return p7Diff;
        return a.account.display_name.localeCompare(b.account.display_name);
      }
      case "next_reset": {
        const ra = earliestFutureResetMs(a, nowMs);
        const rb = earliestFutureResetMs(b, nowMs);
        if (ra !== rb) return ra - rb;
        return a.account.display_name.localeCompare(b.account.display_name);
      }
      case "name":
        return a.account.display_name.localeCompare(b.account.display_name);
      case "provider": {
        const pDiff = a.account.provider_id.localeCompare(b.account.provider_id);
        if (pDiff !== 0) return pDiff;
        const rankDiff = statusSortRank(a.status) - statusSortRank(b.status);
        if (rankDiff !== 0) return rankDiff;
        return a.account.display_name.localeCompare(b.account.display_name);
      }
    }
  });
}

function earliestFutureResetMs(view: AccountDashboardView, nowMs: number): number {
  let best = Number.POSITIVE_INFINITY;
  for (const g of view.model_groups) {
    for (const ts of [g.five_hour_reset_at_utc, g.weekly_reset_at_utc]) {
      if (!ts) continue;
      const ms = Date.parse(ts);
      if (!Number.isNaN(ms) && ms > nowMs && ms < best) {
        best = ms;
      }
    }
  }
  return best;
}

/**
 * Returns currently available accounts ranked from highest remaining quota to lowest
 * for the "Ready to Use Now" quick-pick strip.
 */
export function getReadyToUseAccounts(
  accounts: AccountDashboardView[],
): AccountDashboardView[] {
  return filterAndSortAccounts(accounts, {
    sortBy: "most_available",
    statusFilter: "available",
    providerFilter: "all",
    nowMs: Date.now(),
  }).filter((v) => v.account.monitoring_enabled && !v.needs_relogin);
}
