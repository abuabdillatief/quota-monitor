import type {
  AccountDashboardView,
  AccountStatus,
  NextResetSummary,
  WindowKind,
} from "../types/quota";

export interface StatusMeta {
  label: string;
  badgeClass: string;
  dotClass: string;
}

export function getStatusMeta(status: AccountStatus): StatusMeta {
  switch (status) {
    case "available":
      return {
        label: "Available",
        badgeClass:
          "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 ring-1 ring-emerald-500/30",
        dotClass: "bg-emerald-500",
      };
    case "near_limit":
      return {
        label: "Near limit",
        badgeClass:
          "bg-amber-500/15 text-amber-700 dark:text-amber-300 ring-1 ring-amber-500/30",
        dotClass: "bg-amber-500",
      };
    case "waiting_for_reset":
      return {
        label: "Waiting for reset",
        badgeClass:
          "bg-rose-500/15 text-rose-700 dark:text-rose-300 ring-1 ring-rose-500/30",
        dotClass: "bg-rose-500",
      };
    case "exhausted":
      return {
        label: "Exhausted",
        badgeClass:
          "bg-red-500/15 text-red-700 dark:text-red-300 ring-1 ring-red-500/30",
        dotClass: "bg-red-500",
      };
    case "stale":
      return {
        label: "Stale data",
        badgeClass:
          "bg-zinc-500/15 text-zinc-700 dark:text-zinc-300 ring-1 ring-zinc-500/30",
        dotClass: "bg-zinc-400",
      };
    case "monitoring_unavailable":
      return {
        label: "Monitoring unavailable",
        badgeClass:
          "bg-slate-500/15 text-slate-700 dark:text-slate-300 ring-1 ring-slate-500/30",
        dotClass: "bg-slate-400",
      };
    case "needs_relogin":
      return {
        label: "Needs Re-login",
        badgeClass:
          "bg-rose-500/20 text-rose-700 dark:text-rose-200 ring-1 ring-rose-500/40",
        dotClass: "bg-rose-500",
      };
  }
}

export function getProviderLabel(providerId: string): string {
  switch (providerId) {
    case "agy":
      return "Antigravity";
    case "codex":
      return "Codex";
    default:
      return providerId;
  }
}

export function getProgressBarColor(
  remainingPct: number | null | undefined,
  isStale: boolean,
): string {
  if (isStale || remainingPct === null || remainingPct === undefined) {
    return "bg-zinc-400 dark:bg-zinc-600";
  }
  if (remainingPct <= 0.5) return "bg-rose-500";
  if (remainingPct < 20) return "bg-amber-500";
  if (remainingPct < 50) return "bg-sky-500";
  return "bg-emerald-500";
}

export function formatWindowKind(kind: WindowKind): string {
  if (kind === "five_hour") return "5h";
  if (kind === "weekly") return "7d";
  return kind.other;
}

/**
 * Pure selector that finds the earliest upcoming future reset across monitored accounts and model groups.
 */
export function selectNextUpcomingReset(
  accounts: AccountDashboardView[],
  nowMs: number,
): NextResetSummary | null {
  let best: { ms: number; summary: NextResetSummary } | null = null;

  for (const view of accounts) {
    if (!view.account.monitoring_enabled) continue;
    for (const group of view.model_groups) {
      const candidates: Array<{ ts: string | null; kind: WindowKind }> = [
        { ts: group.five_hour_reset_at_utc, kind: "five_hour" },
        { ts: group.weekly_reset_at_utc, kind: "weekly" },
      ];
      for (const c of candidates) {
        if (!c.ts) continue;
        const ms = Date.parse(c.ts);
        if (Number.isNaN(ms) || ms <= nowMs) continue;
        if (!best || ms < best.ms) {
          best = {
            ms,
            summary: {
              account_id: view.account.id,
              account_name: view.account.display_name,
              model_group: group.model_group,
              window_kind: c.kind,
              reset_at_utc: c.ts,
            },
          };
        }
      }
    }
  }

  return best ? best.summary : null;
}
