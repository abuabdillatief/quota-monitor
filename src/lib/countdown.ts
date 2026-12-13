export interface CountdownDisplay {
  countdownText: string;
  localTimeText: string | null;
  isElapsed: boolean;
  isFullNoTimer: boolean;
  isUnknown: boolean;
}

/**
 * Formats a positive millisecond duration as a compact monospaced countdown.
 * Examples: "6d 19h 04m", "04h 38m 12s", "00m 42s".
 */
export function formatDurationMs(diffMs: number): string {
  if (diffMs <= 0) {
    return "00m 00s";
  }
  const totalSeconds = Math.floor(diffMs / 1000);
  const days = Math.floor(totalSeconds / 86400);
  const hours = Math.floor((totalSeconds % 86400) / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;

  const pad = (n: number) => String(n).padStart(2, "0");

  if (days > 0) {
    return `${days}d ${pad(hours)}h ${pad(minutes)}m`;
  }
  if (hours > 0) {
    return `${pad(hours)}h ${pad(minutes)}m ${pad(seconds)}s`;
  }
  return `${pad(minutes)}m ${pad(seconds)}s`;
}

/**
 * Renders a UTC RFC 3339 timestamp in the specified IANA timezone (or OS local timezone when omitted).
 */
export function formatLocalResetTime(
  resetAtUtc: string | null | undefined,
  timeZone?: string,
  locale = "en-US",
): string | null {
  if (!resetAtUtc) return null;
  const date = new Date(resetAtUtc);
  if (Number.isNaN(date.getTime())) return null;

  const formatter = new Intl.DateTimeFormat(locale, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
    timeZone,
    timeZoneName: "short",
  });
  return formatter.format(date);
}

/**
 * Computes honest countdown + local timestamp display for a quota bucket.
 * - If resetAtUtc is null and remainingPct >= 99.9 -> "Full" (no active timer).
 * - If resetAtUtc is null and remainingPct < 99.9 -> "Unknown" (never invent a countdown).
 * - If resetAtUtc <= nowMs and account is inactive -> "Reset passed — switch to verify" (never fabricate 100%).
 * - If resetAtUtc <= nowMs and account is active -> "Resetting now…".
 */
export function computeBucketCountdown(
  resetAtUtc: string | null | undefined,
  remainingPct: number | null | undefined,
  isAccountActive: boolean,
  nowMs: number,
  timeZone?: string,
): CountdownDisplay {
  if (!resetAtUtc) {
    if (remainingPct !== null && remainingPct !== undefined && remainingPct >= 99.9) {
      return {
        countdownText: "Full",
        localTimeText: null,
        isElapsed: false,
        isFullNoTimer: true,
        isUnknown: false,
      };
    }
    return {
      countdownText: "Unknown",
      localTimeText: null,
      isElapsed: false,
      isFullNoTimer: false,
      isUnknown: true,
    };
  }

  const targetMs = Date.parse(resetAtUtc);
  if (Number.isNaN(targetMs)) {
    return {
      countdownText: "Unknown",
      localTimeText: null,
      isElapsed: false,
      isFullNoTimer: false,
      isUnknown: true,
    };
  }

  const localTimeText = formatLocalResetTime(resetAtUtc, timeZone);
  const diffMs = targetMs - nowMs;

  if (diffMs <= 0) {
    return {
      countdownText: isAccountActive
        ? "Resetting now…"
        : "Reset passed — switch to verify",
      localTimeText,
      isElapsed: true,
      isFullNoTimer: false,
      isUnknown: false,
    };
  }

  return {
    countdownText: formatDurationMs(diffMs),
    localTimeText,
    isElapsed: false,
    isFullNoTimer: false,
    isUnknown: false,
  };
}

/**
 * Formats a relative age like "12s ago", "4m ago", "2h ago".
 */
export function formatRelativeAge(
  isoUtc: string | null | undefined,
  nowMs: number,
): string {
  if (!isoUtc) return "Never";
  const ts = Date.parse(isoUtc);
  if (Number.isNaN(ts)) return "Unknown";
  const diffSecs = Math.max(0, Math.floor((nowMs - ts) / 1000));
  if (diffSecs < 60) return `${diffSecs}s ago`;
  const mins = Math.floor(diffSecs / 60);
  if (mins < 60) return `${mins}m ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours}h ${mins % 60}m ago`;
  const days = Math.floor(hours / 24);
  return `${days}d ${hours % 24}h ago`;
}
