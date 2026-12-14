import { describe, expect, it } from "vitest";

import {
  filterAndSortAccounts,
  getReadyToUseAccounts,
} from "../lib/sort";
import { getProviderLabel, getStatusMeta } from "../lib/status";
import type { AccountDashboardView, AccountStatus } from "../types/quota";

function makeAccount(
  id: string,
  name: string,
  providerId: "agy" | "codex",
  status: AccountStatus,
  pct5h: number | null,
  pct7d: number | null,
  reset5hUtc: string | null,
  needsRelogin = false,
): AccountDashboardView {
  return {
    account: {
      id,
      provider_id: providerId,
      display_name: name,
      verified_account_id: `${id}@example.com`,
      email: `${id}@example.com`,
      profile_ref: `docker:qm-${providerId}-${id}00000`,
      monitoring_enabled: true,
      is_currently_active: !needsRelogin,
      last_active_at_utc: "2026-12-14T10:00:00Z",
      last_synced_at_utc: "2026-12-14T10:00:00Z",
      last_error: needsRelogin ? "AUTH_REQUIRED: Session expired" : null,
      notify_on_5h_reset: true,
      notify_on_weekly_reset: true,
      notify_on_available: true,
      notify_on_low_quota: true,
      notify_on_monitoring_error: true,
      notify_on_stale: false,
      created_at_utc: "2026-12-14T09:00:00Z",
      updated_at_utc: "2026-12-14T10:00:00Z",
    },
    status,
    is_stale: status === "stale",
    needs_relogin: needsRelogin,
    relogin_reason: needsRelogin ? "Session expired" : null,
    has_elapsed_reset_while_inactive: false,
    model_groups: [
      {
        model_group: providerId === "codex" ? "Codex" : "Gemini Models",
        model_group_description: null,
        status,
        five_hour_remaining_pct: pct5h,
        five_hour_reset_at_utc: reset5hUtc,
        five_hour_reset_elapsed: false,
        weekly_remaining_pct: pct7d,
        weekly_reset_at_utc: "2026-12-20T00:00:00Z",
        weekly_reset_elapsed: false,
        reset_time_is_estimated: false,
        collected_at_utc: "2026-12-14T10:00:00Z",
        data_source: `${providerId}-cli`,
        data_source_version: "1.0.0",
      },
    ],
    next_reset_at_utc: reset5hUtc,
    next_reset_label: null,
  };
}

describe("dashboard sorting and filtering", () => {
  const nowMs = Date.parse("2026-12-14T10:00:00Z");

  const accounts: AccountDashboardView[] = [
    makeAccount("low", "Beta Low", "agy", "near_limit", 15, 70, "2026-12-14T11:00:00Z"),
    makeAccount("relogin", "Gamma Expired", "codex", "needs_relogin", 100, 100, null, true),
    makeAccount("high", "Alpha High", "agy", "available", 92, 85, "2026-12-14T14:00:00Z"),
    makeAccount("codexfree", "Delta Codex", "codex", "available", null, 88, null),
    makeAccount("wait", "Epsilon Empty", "agy", "waiting_for_reset", 0, 50, "2026-12-14T10:25:00Z"),
  ];

  it("sorts by most_available (Available highest % first, Needs Re-login last)", () => {
    const sorted = filterAndSortAccounts(accounts, {
      sortBy: "most_available",
      statusFilter: "all",
      providerFilter: "all",
      nowMs,
    });
    expect(sorted.map((a) => a.account.id)).toEqual([
      "high",
      "codexfree",
      "low",
      "wait",
      "relogin",
    ]);
  });

  it("sorts by next_reset soonest first", () => {
    const sorted = filterAndSortAccounts(accounts, {
      sortBy: "next_reset",
      statusFilter: "all",
      providerFilter: "all",
      nowMs,
    });
    expect(sorted[0].account.id).toBe("wait");
    expect(sorted[1].account.id).toBe("low");
    expect(sorted[2].account.id).toBe("high");
  });

  it("sorts by name A-Z and by provider", () => {
    const byName = filterAndSortAccounts(accounts, {
      sortBy: "name",
      statusFilter: "all",
      providerFilter: "all",
      nowMs,
    });
    expect(byName.map((a) => a.account.display_name)).toEqual([
      "Alpha High",
      "Beta Low",
      "Delta Codex",
      "Epsilon Empty",
      "Gamma Expired",
    ]);

    const byProvider = filterAndSortAccounts(accounts, {
      sortBy: "provider",
      statusFilter: "all",
      providerFilter: "all",
      nowMs,
    });
    expect(byProvider.slice(0, 3).every((a) => a.account.provider_id === "agy")).toBe(true);
    expect(byProvider.slice(3).every((a) => a.account.provider_id === "codex")).toBe(true);
  });

  it("filters by status and provider cleanly", () => {
    expect(
      filterAndSortAccounts(accounts, {
        sortBy: "most_available",
        statusFilter: "needs_relogin",
        providerFilter: "all",
        nowMs,
      }).map((a) => a.account.id),
    ).toEqual(["relogin"]);

    expect(
      filterAndSortAccounts(accounts, {
        sortBy: "most_available",
        statusFilter: "waiting_or_low",
        providerFilter: "all",
        nowMs,
      }).map((a) => a.account.id),
    ).toEqual(["low", "wait"]);

    expect(
      filterAndSortAccounts(accounts, {
        sortBy: "most_available",
        statusFilter: "all",
        providerFilter: "codex",
        nowMs,
      }).map((a) => a.account.id),
    ).toEqual(["codexfree", "relogin"]);
  });

  it("builds Ready-to-Use strip ranked highest quota first and excluding needs_relogin", () => {
    const ready = getReadyToUseAccounts(accounts);
    expect(ready.map((a) => a.account.id)).toEqual(["high", "codexfree", "low"]);
  });

  it("maps needs_relogin status meta and provider labels", () => {
    expect(getStatusMeta("needs_relogin").label).toBe("Needs Re-login");
    expect(getProviderLabel("agy")).toBe("Antigravity");
    expect(getProviderLabel("codex")).toBe("Codex");
  });
});
