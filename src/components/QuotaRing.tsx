import { computeBucketCountdown } from "../lib/countdown";

export interface QuotaRingProps {
  label: string;
  remainingPct: number | null;
  resetAtUtc: string | null;
  isAccountActive: boolean;
  isStale: boolean;
  nowMs: number;
  size?: number;
}

export function getRingStrokeColor(
  remainingPct: number | null | undefined,
  isStale: boolean,
): string {
  if (isStale || remainingPct === null || remainingPct === undefined) {
    return "stroke-zinc-400 dark:stroke-zinc-600";
  }
  if (remainingPct < 5) return "stroke-rose-500";
  if (remainingPct < 20) return "stroke-amber-500";
  if (remainingPct < 50) return "stroke-sky-500";
  return "stroke-emerald-500";
}

function formatCompactResetTime(resetAtUtc: string | null | undefined): string | null {
  if (!resetAtUtc) return null;
  const date = new Date(resetAtUtc);
  if (Number.isNaN(date.getTime())) return null;

  const now = new Date();
  const sameDay =
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate();

  if (sameDay) {
    return new Intl.DateTimeFormat("en-US", {
      hour: "2-digit",
      minute: "2-digit",
      hour12: false,
    }).format(date);
  }

  return new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  }).format(date);
}

export function QuotaRing({
  label,
  remainingPct,
  resetAtUtc,
  isAccountActive,
  isStale,
  nowMs,
  size = 70,
}: QuotaRingProps) {
  const pct =
    remainingPct !== null ? Math.max(0, Math.min(100, remainingPct)) : null;
  const cd = computeBucketCountdown(
    resetAtUtc,
    remainingPct,
    isAccountActive,
    nowMs,
  );
  const strokeColor = getRingStrokeColor(
    remainingPct,
    isStale || cd.isElapsed,
  );

  const strokeWidth = 6;
  const radius = (size - strokeWidth) / 2;
  const circumference = 2 * Math.PI * radius;
  const progress = pct !== null ? pct / 100 : 0;
  const dashOffset = circumference * (1 - progress);
  const compactReset = formatCompactResetTime(resetAtUtc);

  return (
    <div className="flex flex-col items-center text-center">
      <div
        className="relative flex items-center justify-center"
        style={{ width: size, height: size }}
      >
        <svg
          width={size}
          height={size}
          viewBox={`0 0 ${size} ${size}`}
          className="-rotate-90"
          aria-hidden="true"
        >
          <circle
            cx={size / 2}
            cy={size / 2}
            r={radius}
            fill="none"
            strokeWidth={strokeWidth}
            className="stroke-zinc-200/90 dark:stroke-zinc-800"
          />
          <circle
            cx={size / 2}
            cy={size / 2}
            r={radius}
            fill="none"
            strokeWidth={strokeWidth}
            strokeLinecap="round"
            strokeDasharray={circumference}
            strokeDashoffset={dashOffset}
            className={`transition-[stroke-dashoffset] duration-300 ${strokeColor}`}
          />
        </svg>
        <span className="absolute font-mono text-sm font-bold tabular-nums text-zinc-900 dark:text-zinc-50">
          {pct !== null ? `${Math.round(pct)}%` : "—"}
        </span>
      </div>

      <div className="mt-1.5 text-[11px] font-semibold text-zinc-700 dark:text-zinc-300">
        {label}
      </div>
      <div
        className={`font-mono text-[11px] font-semibold tabular-nums leading-tight ${
          cd.isElapsed && !isAccountActive
            ? "text-amber-600 dark:text-amber-400"
            : "text-zinc-900 dark:text-zinc-100"
        }`}
        title={cd.localTimeText ? `Resets ${cd.localTimeText}` : undefined}
      >
        {cd.isElapsed && !isAccountActive ? "Switch to verify" : cd.countdownText}
      </div>
      <div className="text-[10px] leading-tight text-zinc-500 dark:text-zinc-400">
        {compactReset
          ? compactReset
          : cd.isFullNoTimer
            ? "No timer"
            : "Unknown"}
      </div>
    </div>
  );
}
