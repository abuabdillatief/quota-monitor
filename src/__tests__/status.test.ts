import { describe, expect, it } from "vitest";

import {
  formatWindowKind,
  getProgressBarColor,
  getStatusMeta,
  selectNextUpcomingReset,
} from "../lib/status";
import {
  isContainerProfile,
  type AccountDashboardView,
} from "../types/quota";

function makeView(
  id: string,
  name: string,
  monitoringEnabled: boolean,
  groups: AccountDashboardView["model_groups"],
): AccountDashboardView {
  return {
    account: {
      id,
      provider_id: "agy",
      display_name: name,
      verified_account_id: `${id}@example.com`,
      email: `${id}@example.com`,
      profile_ref: null,
      monitoring_enabled: monitoringEnabled,
      is_currently_active: true,
      last_active_at_utc: "2026-12-13T11:00:00Z",
      last_synced_at_utc: "2026-12-13T11:00:00Z",
      last_error: null,
      notify_on_5h_reset: true,
      notify_on_weekly_reset: true,
      notify_on_available: true,
      notify_on_low_quota: true,
      notify_on_monitoring_error: true,
      notify_on_stale: false,
      created_at_utc: "2026-12-13T10:00:00Z",
      updated_at_utc: "2026-12-13T11:00:00Z",
    },
    status: "available",
    is_stale: false,
    needs_relogin: false,
    relogin_reason: null,
    has_elapsed_reset_while_inactive: false,
    model_groups: groups,
    next_reset_at_utc: null,
    next_reset_label: null,
  };
}

describe("status helpers", () => {
  it("maps every status to a clear label", () => {
    expect(getStatusMeta("available").label).toBe("Available");
    expect(getStatusMeta("near_limit").label).toBe("Near limit");
    expect(getStatusMeta("waiting_for_reset").label).toBe("Waiting for reset");
    expect(getStatusMeta("exhausted").label).toBe("Exhausted");
    expect(getStatusMeta("stale").label).toBe("Stale data");
    expect(getStatusMeta("monitoring_unavailable").label).toBe(
      "Monitoring unavailable",
    );
  });

  it("picks appropriate progress bar colors", () => {
    expect(getProgressBarColor(80, false)).toContain("emerald");
    expect(getProgressBarColor(15, false)).toContain("amber");
    expect(getProgressBarColor(0, false)).toContain("rose");
    expect(getProgressBarColor(80, true)).toContain("zinc");
  });

  it("formats window kinds", () => {
    expect(formatWindowKind("five_hour")).toBe("5h");
    expect(formatWindowKind("weekly")).toBe("7d");
    expect(formatWindowKind({ other: "daily" })).toBe("daily");
  });

  it("detects Docker container profile references", () => {
    expect(isContainerProfile("docker:qm-agy-a1b2c3d4e5")).toBe(true);
    expect(isContainerProfile(null)).toBe(false);
    expect(isContainerProfile(undefined)).toBe(false);
    expect(isContainerProfile("local")).toBe(false);
  });
});

describe("selectNextUpcomingReset", () => {
  const nowMs = Date.parse("2026-12-13T11:00:00Z");

  it("picks the earliest future reset across monitored accounts and groups", () => {
    const accounts: AccountDashboardView[] = [
      makeView("a", "Account A", true, [
        {
          model_group: "Gemini Models",
          model_group_description: null,
          status: "available",
          five_hour_remaining_pct: 50,
          five_hour_reset_at_utc: "2026-12-13T13:00:00Z",
          five_hour_reset_elapsed: false,
          weekly_remaining_pct: 80,
          weekly_reset_at_utc: "2026-12-20T06:00:00Z",
          weekly_reset_elapsed: false,
          reset_time_is_estimated: false,
          collected_at_utc: "2026-12-13T11:00:00Z",
          data_source: "agy-cli",
          data_source_version: "1.5.30",
        },
      ]),
      makeView("b", "Account B", true, [
        {
          model_group: "Claude and GPT models",
          model_group_description: null,
          status: "waiting_for_reset",
          five_hour_remaining_pct: 0,
          five_hour_reset_at_utc: "2026-12-13T11:40:00Z",
          five_hour_reset_elapsed: false,
          weekly_remaining_pct: 70,
          weekly_reset_at_utc: "2026-12-19T00:00:00Z",
          weekly_reset_elapsed: false,
          reset_time_is_estimated: false,
          collected_at_utc: "2026-12-13T11:00:00Z",
          data_source: "agy-cli",
          data_source_version: "1.5.30",
        },
      ]),
      // Paused account with earlier reset should be skipped
      makeView("c", "Paused Account", false, [
        {
          model_group: "Gemini Models",
          model_group_description: null,
          status: "monitoring_unavailable",
          five_hour_remaining_pct: 10,
          five_hour_reset_at_utc: "2026-12-13T11:05:00Z",
          five_hour_reset_elapsed: false,
          weekly_remaining_pct: 90,
          weekly_reset_at_utc: null,
          weekly_reset_elapsed: false,
          reset_time_is_estimated: false,
          collected_at_utc: "2026-12-13T11:00:00Z",
          data_source: "agy-cli",
          data_source_version: "1.5.30",
        },
      ]),
    ];

    const next = selectNextUpcomingReset(accounts, nowMs);
    expect(next).not.toBeNull();
    expect(next?.account_name).toBe("Account B");
    expect(next?.model_group).toBe("Claude and GPT models");
    expect(next?.window_kind).toBe("five_hour");
    expect(next?.reset_at_utc).toBe("2026-12-13T11:40:00Z");
  });

  it("ignores past timestamps", () => {
    const accounts: AccountDashboardView[] = [
      makeView("a", "Account A", true, [
        {
          model_group: "Gemini Models",
          model_group_description: null,
          status: "stale",
          five_hour_remaining_pct: 0,
          five_hour_reset_at_utc: "2026-12-13T10:30:00Z",
          five_hour_reset_elapsed: true,
          weekly_remaining_pct: 100,
          weekly_reset_at_utc: null,
          weekly_reset_elapsed: false,
          reset_time_is_estimated: false,
          collected_at_utc: "2026-12-13T10:00:00Z",
          data_source: "agy-cli",
          data_source_version: "1.5.30",
        },
      ]),
    ];

    expect(selectNextUpcomingReset(accounts, nowMs)).toBeNull();
  });
});
