import { getStatusMeta } from "../lib/status";
import type { ModelGroupView } from "../types/quota";
import { QuotaRing } from "./QuotaRing";

interface ModelGroupRowProps {
  group: ModelGroupView;
  isAccountActive: boolean;
  nowMs: number;
  compact?: boolean;
}

export function ModelGroupRow({
  group,
  isAccountActive,
  nowMs,
  compact = false,
}: ModelGroupRowProps) {
  const meta = getStatusMeta(group.status);
  const isStale = group.status === "stale";

  const has5h =
    group.five_hour_remaining_pct !== null ||
    group.five_hour_reset_at_utc !== null;
  const has7d =
    group.weekly_remaining_pct !== null ||
    group.weekly_reset_at_utc !== null;
  const singleBucket = (has5h && !has7d) || (!has5h && has7d);

  return (
    <div
      className={
        compact
          ? "rounded-lg border border-zinc-200/70 bg-zinc-50/70 px-3 py-2.5 dark:border-zinc-800/80 dark:bg-zinc-950/50"
          : "rounded-lg bg-zinc-50/70 px-3 py-2.5 dark:bg-zinc-950/45"
      }
      title={group.model_group_description ?? undefined}
    >
      <div className="mb-2 flex items-center justify-between gap-2">
        <span
          className="truncate text-[11px] font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400"
          title={group.model_group_description ?? undefined}
        >
          {group.model_group}
        </span>
        {group.status !== "available" && (
          <span
            className={`inline-flex shrink-0 items-center gap-1 rounded-full px-1.5 py-0.5 text-[10px] font-medium ${meta.badgeClass}`}
          >
            <span className={`h-1.5 w-1.5 rounded-full ${meta.dotClass}`} />
            {meta.label}
          </span>
        )}
      </div>

      <div
        className={
          singleBucket
            ? "flex justify-center"
            : "grid grid-cols-2 gap-3"
        }
      >
        {(has5h || !has7d) && (
          <QuotaRing
            label="5-Hour"
            remainingPct={group.five_hour_remaining_pct}
            resetAtUtc={group.five_hour_reset_at_utc}
            isAccountActive={isAccountActive}
            isStale={isStale}
            nowMs={nowMs}
            size={compact ? 64 : 70}
          />
        )}
        {(has7d || !has5h) && (
          <QuotaRing
            label={has5h ? "7-Day" : "Quota"}
            remainingPct={group.weekly_remaining_pct}
            resetAtUtc={group.weekly_reset_at_utc}
            isAccountActive={isAccountActive}
            isStale={isStale}
            nowMs={nowMs}
            size={compact ? 64 : 70}
          />
        )}
      </div>
    </div>
  );
}
