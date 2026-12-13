import { describe, expect, it } from "vitest";

import {
  computeBucketCountdown,
  formatDurationMs,
  formatLocalResetTime,
  formatRelativeAge,
} from "../lib/countdown";

describe("formatDurationMs", () => {
  it("formats multi-day durations cleanly", () => {
    const ms = (6 * 86400 + 19 * 3600 + 4 * 60 + 30) * 1000;
    expect(formatDurationMs(ms)).toBe("6d 19h 04m");
  });

  it("formats hour-level durations with seconds", () => {
    const ms = (4 * 3600 + 38 * 60 + 9) * 1000;
    expect(formatDurationMs(ms)).toBe("04h 38m 09s");
  });

  it("formats sub-hour durations", () => {
    const ms = (12 * 60 + 5) * 1000;
    expect(formatDurationMs(ms)).toBe("12m 05s");
  });

  it("clamps zero and negative durations", () => {
    expect(formatDurationMs(0)).toBe("00m 00s");
    expect(formatDurationMs(-5000)).toBe("00m 00s");
  });
});

describe("formatLocalResetTime across IANA timezones", () => {
  const utcIso = "2026-12-13T11:55:55Z";

  it("renders UTC correctly", () => {
    const rendered = formatLocalResetTime(utcIso, "UTC", "en-US");
    expect(rendered).toContain("11:55");
    expect(rendered).toContain("Dec 13");
  });

  it("renders Asia/Jakarta (UTC+7) correctly", () => {
    const rendered = formatLocalResetTime(utcIso, "Asia/Jakarta", "en-US");
    expect(rendered).toContain("18:55");
    expect(rendered).toContain("Dec 13");
  });

  it("renders America/New_York (UTC-5 in December) correctly", () => {
    const rendered = formatLocalResetTime(utcIso, "America/New_York", "en-US");
    expect(rendered).toContain("06:55");
    expect(rendered).toContain("Dec 13");
  });

  it("returns null for missing or invalid timestamps", () => {
    expect(formatLocalResetTime(null)).toBeNull();
    expect(formatLocalResetTime("not-a-date")).toBeNull();
  });
});

describe("computeBucketCountdown", () => {
  const nowMs = Date.parse("2026-12-13T11:17:43Z");

  it("returns Full when resetAtUtc is omitted and quota is 100%", () => {
    const res = computeBucketCountdown(null, 100, true, nowMs, "UTC");
    expect(res.countdownText).toBe("Full");
    expect(res.isFullNoTimer).toBe(true);
    expect(res.isUnknown).toBe(false);
    expect(res.localTimeText).toBeNull();
  });

  it("returns Unknown when resetAtUtc is omitted and quota is below 100%", () => {
    const res = computeBucketCountdown(null, 62.5, true, nowMs, "UTC");
    expect(res.countdownText).toBe("Unknown");
    expect(res.isUnknown).toBe(true);
    expect(res.isFullNoTimer).toBe(false);
  });

  it("computes live countdown and local time for future UTC timestamp", () => {
    const res = computeBucketCountdown(
      "2026-12-13T11:55:55Z",
      75.1,
      true,
      nowMs,
      "Asia/Jakarta",
    );
    expect(res.countdownText).toBe("38m 12s");
    expect(res.localTimeText).toContain("18:55");
    expect(res.isElapsed).toBe(false);
  });

  it("shows honest verification prompt for elapsed inactive reset (never fabricates 100%)", () => {
    const res = computeBucketCountdown(
      "2026-12-13T11:00:00Z",
      0,
      false,
      nowMs,
      "UTC",
    );
    expect(res.isElapsed).toBe(true);
    expect(res.countdownText).toBe("Reset passed — switch to verify");
  });

  it("shows resetting prompt for elapsed active reset", () => {
    const res = computeBucketCountdown(
      "2026-12-13T11:00:00Z",
      0,
      true,
      nowMs,
      "UTC",
    );
    expect(res.isElapsed).toBe(true);
    expect(res.countdownText).toBe("Resetting now…");
  });
});

describe("formatRelativeAge", () => {
  const nowMs = Date.parse("2026-12-13T12:00:00Z");

  it("formats seconds, minutes, hours, and Never", () => {
    expect(formatRelativeAge(null, nowMs)).toBe("Never");
    expect(formatRelativeAge("2026-12-13T11:59:30Z", nowMs)).toBe("30s ago");
    expect(formatRelativeAge("2026-12-13T11:45:00Z", nowMs)).toBe("15m ago");
    expect(formatRelativeAge("2026-12-13T09:30:00Z", nowMs)).toBe("2h 30m ago");
  });
});
