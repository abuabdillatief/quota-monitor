import { computeBucketCountdown } from "../lib/countdown";
import { getProgressBarColor, getStatusMeta } from "../lib/status";
import type { ModelGroupView } from "../types/quota";

interface ModelGroupRowProps {
  group: ModelGroupView;
  isAccountActive: boolean;
  nowMs: number;
}

interface QuotaBucketBarProps {
  label: string;
  remainingPct: number | null;
  resetAtUtc: string | null;
  isAccountActive: boolean;
  isStale: boolean;
  nowMs: number;
}

function QuotaBucketBar({
  label,
  remainingPct,
  resetAtUtc,
  isAccountActive,
  isStale,
  nowMs,
}: QuotaBucketBarProps) {
  const pct = remainingPct !== null ? Math.max(0, Math.min(100, remainingPct)) : null;
  const cd = computeBucketCountdown(resetAtUtc, remainingPct, isAccountActive, nowMs);
  const barColor = getProgressBarColor(remainingPct, isStale || cd.isElapsed);

  return (
    <div className="space-y-1">
      <div className="flex items-baseline justify-between gap-2 text-xs">
        <span className="font-medium text-zinc-600 dark:text-zinc-400">
          {label}
        </span>
        <div className="flex items-baseline gap-2">
          <span
            className={`font-mono text-xs font-semibold tabular-nums ${
              cd.isElapsed && !isAccountActive
                ? "text-amber-600 dark:text-amber-400"
                : "text-zinc-800 dark:text-zinc-200"
            }`}
          >
            {cd.countdownText}
          </span>
          <span className="font-mono text-sm font-bold tabular-nums text-zinc-900 dark:text-zinc-50">
            {pct !== null ? `${Math.round(pct)}%` : "—"}
          </span>
        </div>
      </div>

      <div className="h-2 w-full overflow-hidden rounded-full bg-zinc-200/80 dark:bg-zinc-800">
        <div
          className={`h-full rounded-full transition-all duration-300 ${barColor}`}
          style={{ width: `${pct ?? 0}%` }}
        />
      </div>

      <div className="flex items-center justify-between text-[11px] text-zinc-500 dark:text-zinc-400">
        <span>
          {cd.localTimeText
            ? `Resets ${cd.localTimeText}`
            : cd.isFullNoTimer
              ? "Full (no active timer)"
              : "Reset time unknown"}
        </span>
        {pct !== null && (
          <span className="font-mono tabular-nums text-[10px] text-zinc-400">
            {pct.toFixed(1)}% left
          </span>
        )}
      </div>
    </div>
  );
}

export function ModelGroupRow({
  group,
  isAccountActive,
  nowMs,
}: ModelGroupRowProps) {
  const meta = getStatusMeta(group.status);
  const isStale = group.status === "stale";

  return (
    <div className="rounded-lg border border-zinc-200/70 bg-zinc-50/70 p-3 dark:border-zinc-800/80 dark:bg-zinc-950/50">
      <div className="mb-2.5 flex items-center justify-between gap-2">
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <h4 className="truncate text-xs font-semibold text-zinc-900 dark:text-zinc-100">
              {group.model_group}
            </h4>
            <span
              className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium ${meta.badgeClass}`}
            >
              <span className={`h-1.5 w-1.5 rounded-full ${meta.dotClass}`} />
              {meta.label}
            </span>
          </div>
          {group.model_group_description && (
            <p className="mt-0.5 truncate text-[11px] text-zinc-500 dark:text-zinc-400">
              {group.model_group_description}
            </p>
          )}
        </div>
      </div>

      {(() => {
        const has5h =
          group.five_hour_remaining_pct !== null ||
          group.five_hour_reset_at_utc !== null;
        const has7d =
          group.weekly_remaining_pct !== null ||
          group.weekly_reset_at_utc !== null;
        const singleBucket = (has5h && !has7d) || (!has5h && has7d);

        return (
          <div
            className={`grid grid-cols-1 gap-3 ${singleBucket ? "" : "sm:grid-cols-2"}`}
          >
            {(has5h || !has7d) && (
              <QuotaBucketBar
                label="5-hour quota"
                remainingPct={group.five_hour_remaining_pct}
                resetAtUtc={group.five_hour_reset_at_utc}
                isAccountActive={isAccountActive}
                isStale={isStale}
                nowMs={nowMs}
              />
            )}
            {(has7d || !has5h) && (
              <QuotaBucketBar
                label={has5h ? "7-day quota" : "Quota window"}
                remainingPct={group.weekly_remaining_pct}
                resetAtUtc={group.weekly_reset_at_utc}
                isAccountActive={isAccountActive}
                isStale={isStale}
                nowMs={nowMs}
              />
            )}
          </div>
        );
      })()}
    </div>
  );
}
