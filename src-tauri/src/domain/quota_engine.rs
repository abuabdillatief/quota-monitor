use std::collections::HashMap;

use chrono::{DateTime, Utc};

use crate::domain::models::{
    Account, AccountDashboardView, AccountStatus, AppSettings, DashboardState, DashboardSummary,
    ModelGroupView, NextResetSummary, NotificationTrigger, ProviderCapabilities, QuotaSnapshot,
    RuntimePollStatus, WindowKind, AUTH_REQUIRED_PREFIX,
};

pub const EXHAUSTED_THRESHOLD_PCT: f64 = 0.5;
pub const LOW_QUOTA_THRESHOLD_PCT: f64 = 20.0;

pub fn parse_utc(ts: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

pub fn is_timestamp_elapsed(ts: Option<&str>, now: DateTime<Utc>) -> bool {
    ts.and_then(parse_utc).map(|dt| dt <= now).unwrap_or(false)
}

pub fn classify_group_snapshot(
    snapshot: &QuotaSnapshot,
    is_account_active: bool,
    stale_threshold_secs: i64,
    now: DateTime<Utc>,
) -> ModelGroupView {
    let collected_dt = parse_utc(&snapshot.collected_at_utc);
    let age_secs = collected_dt
        .map(|dt| now.signed_duration_since(dt).num_seconds())
        .unwrap_or(i64::MAX);

    let is_stale = age_secs > stale_threshold_secs;

    let five_hour_elapsed =
        !is_account_active && is_timestamp_elapsed(snapshot.five_hour_reset_at_utc.as_deref(), now);
    let weekly_elapsed =
        !is_account_active && is_timestamp_elapsed(snapshot.weekly_reset_at_utc.as_deref(), now);

    let status = if is_stale || five_hour_elapsed || weekly_elapsed {
        AccountStatus::Stale
    } else {
        classify_quota_levels(
            snapshot.five_hour_remaining_pct,
            snapshot.five_hour_reset_at_utc.as_deref(),
            snapshot.weekly_remaining_pct,
            snapshot.weekly_reset_at_utc.as_deref(),
            now,
        )
    };

    ModelGroupView {
        model_group: snapshot.model_group.clone(),
        model_group_description: snapshot.model_group_description.clone(),
        status,
        five_hour_remaining_pct: snapshot.five_hour_remaining_pct,
        five_hour_reset_at_utc: snapshot.five_hour_reset_at_utc.clone(),
        five_hour_reset_elapsed: five_hour_elapsed,
        weekly_remaining_pct: snapshot.weekly_remaining_pct,
        weekly_reset_at_utc: snapshot.weekly_reset_at_utc.clone(),
        weekly_reset_elapsed: weekly_elapsed,
        reset_time_is_estimated: false,
        collected_at_utc: snapshot.collected_at_utc.clone(),
        data_source: snapshot.data_source.clone(),
        data_source_version: snapshot.data_source_version.clone(),
    }
}

pub fn classify_quota_levels(
    five_hour_pct: Option<f64>,
    five_hour_reset_utc: Option<&str>,
    weekly_pct: Option<f64>,
    weekly_reset_utc: Option<&str>,
    now: DateTime<Utc>,
) -> AccountStatus {
    let mut min_pct: Option<f64> = None;
    let mut exhausted_with_future_reset = false;
    let mut exhausted_without_reset = false;

    for (pct_opt, reset_opt) in [
        (five_hour_pct, five_hour_reset_utc),
        (weekly_pct, weekly_reset_utc),
    ] {
        if let Some(pct) = pct_opt {
            min_pct = Some(min_pct.map_or(pct, |m| m.min(pct)));
            if pct <= EXHAUSTED_THRESHOLD_PCT {
                let has_future_reset = reset_opt
                    .and_then(parse_utc)
                    .map(|dt| dt > now)
                    .unwrap_or(false);
                if has_future_reset {
                    exhausted_with_future_reset = true;
                } else {
                    exhausted_without_reset = true;
                }
            }
        }
    }

    if exhausted_with_future_reset {
        return AccountStatus::WaitingForReset;
    }
    if exhausted_without_reset {
        return AccountStatus::Exhausted;
    }

    match min_pct {
        None => AccountStatus::MonitoringUnavailable,
        Some(pct) if pct < LOW_QUOTA_THRESHOLD_PCT => AccountStatus::NearLimit,
        Some(_) => AccountStatus::Available,
    }
}

pub fn detect_relogin_reason(account: &Account) -> Option<String> {
    let err = account.last_error.as_deref()?.trim();
    if err.is_empty() {
        return None;
    }
    if let Some(stripped) = err.strip_prefix(AUTH_REQUIRED_PREFIX) {
        let msg = stripped.trim();
        return Some(if msg.is_empty() {
            "Session expired or signed out".to_string()
        } else {
            msg.to_string()
        });
    }
    let lower = err.to_lowercase();
    if lower.contains("not signed in")
        || lower.contains("signed out")
        || lower.contains("re-login")
        || lower.contains("token expired")
        || lower.contains("unauthorized")
    {
        return Some(err.to_string());
    }
    None
}

pub fn rollup_account_status(account: &Account, groups: &[ModelGroupView]) -> AccountStatus {
    if !account.monitoring_enabled {
        return AccountStatus::MonitoringUnavailable;
    }
    // Priority: NeedsRelogin is NEVER silently hidden as Stale or MonitoringUnavailable
    if detect_relogin_reason(account).is_some() {
        return AccountStatus::NeedsRelogin;
    }
    if groups.is_empty() {
        return AccountStatus::MonitoringUnavailable;
    }
    if account.is_currently_active && account.last_error.is_some() {
        if groups.iter().all(|g| g.status == AccountStatus::Stale) {
            return AccountStatus::Stale;
        }
        return AccountStatus::MonitoringUnavailable;
    }

    // Most restrictive status across independent model groups
    groups
        .iter()
        .map(|g| g.status)
        .max()
        .unwrap_or(AccountStatus::MonitoringUnavailable)
}

pub fn build_dashboard_state(
    accounts: Vec<Account>,
    latest_snapshots: &HashMap<String, Vec<QuotaSnapshot>>,
    providers: Vec<ProviderCapabilities>,
    settings: &AppSettings,
    runtime: &RuntimePollStatus,
    now: DateTime<Utc>,
) -> DashboardState {
    let stale_threshold_secs = settings.effective_stale_threshold_secs();
    let mut account_views = Vec::with_capacity(accounts.len());

    let mut next_global_reset: Option<(DateTime<Utc>, NextResetSummary)> = None;
    let mut monitored_accounts = 0usize;
    let mut available_accounts = 0usize;
    let mut waiting_for_reset_accounts = 0usize;
    let mut near_limit_accounts = 0usize;
    let mut stale_or_unavailable_accounts = 0usize;
    let mut needs_relogin_count = 0usize;

    for account in accounts {
        if account.monitoring_enabled {
            monitored_accounts += 1;
        }

        let snapshots = latest_snapshots
            .get(&account.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        let mut group_views = Vec::with_capacity(snapshots.len());
        let mut next_account_reset: Option<(DateTime<Utc>, String, String)> = None;

        for snap in snapshots {
            let gv = classify_group_snapshot(
                snap,
                account.is_currently_active,
                stale_threshold_secs,
                now,
            );

            // Track earliest future reset timestamp across 5h and weekly windows
            for (reset_opt, kind, label) in [
                (
                    gv.five_hour_reset_at_utc.as_deref(),
                    WindowKind::FiveHour,
                    format!("{} (5h)", gv.model_group),
                ),
                (
                    gv.weekly_reset_at_utc.as_deref(),
                    WindowKind::Weekly,
                    format!("{} (7d)", gv.model_group),
                ),
            ] {
                if let Some(ts_str) = reset_opt {
                    if let Some(dt) = parse_utc(ts_str) {
                        if dt > now {
                            let replace_acct = next_account_reset
                                .as_ref()
                                .map(|(cur, _, _)| dt < *cur)
                                .unwrap_or(true);
                            if replace_acct {
                                next_account_reset =
                                    Some((dt, ts_str.to_string(), label.clone()));
                            }

                            if account.monitoring_enabled {
                                let replace_global = next_global_reset
                                    .as_ref()
                                    .map(|(cur, _)| dt < *cur)
                                    .unwrap_or(true);
                                if replace_global {
                                    next_global_reset = Some((
                                        dt,
                                        NextResetSummary {
                                            account_id: account.id.clone(),
                                            account_name: account.display_name.clone(),
                                            model_group: gv.model_group.clone(),
                                            window_kind: kind,
                                            reset_at_utc: ts_str.to_string(),
                                        },
                                    ));
                                }
                            }
                        }
                    }
                }
            }

            group_views.push(gv);
        }

        let status = rollup_account_status(&account, &group_views);
        let relogin_reason = detect_relogin_reason(&account);
        let needs_relogin = status == AccountStatus::NeedsRelogin || relogin_reason.is_some();
        let is_stale = status == AccountStatus::Stale
            || group_views.iter().any(|g| g.status == AccountStatus::Stale);
        let has_elapsed_reset_while_inactive = !account.is_currently_active
            && group_views
                .iter()
                .any(|g| g.five_hour_reset_elapsed || g.weekly_reset_elapsed);

        if account.monitoring_enabled {
            match status {
                AccountStatus::Available => available_accounts += 1,
                AccountStatus::NearLimit => {
                    available_accounts += 1;
                    near_limit_accounts += 1;
                }
                AccountStatus::WaitingForReset | AccountStatus::Exhausted => {
                    waiting_for_reset_accounts += 1;
                }
                AccountStatus::NeedsRelogin => {
                    needs_relogin_count += 1;
                }
                AccountStatus::Stale | AccountStatus::MonitoringUnavailable => {
                    stale_or_unavailable_accounts += 1;
                }
            }
        }

        let (next_reset_at_utc, next_reset_label) = match next_account_reset {
            Some((_, ts, label)) => (Some(ts), Some(label)),
            None => (None, None),
        };

        account_views.push(AccountDashboardView {
            account,
            status,
            is_stale,
            needs_relogin,
            relogin_reason,
            has_elapsed_reset_while_inactive,
            model_groups: group_views,
            next_reset_at_utc,
            next_reset_label,
        });
    }

    let last_successful_sync_utc = runtime.last_successful_sync_utc.clone().or_else(|| {
        account_views
            .iter()
            .filter_map(|a| a.account.last_synced_at_utc.as_deref())
            .filter_map(|s| parse_utc(s).map(|dt| (dt, s.to_string())))
            .max_by_key(|(dt, _)| *dt)
            .map(|(_, s)| s)
    });

    DashboardState {
        summary: DashboardSummary {
            total_accounts: account_views.len(),
            monitored_accounts,
            available_accounts,
            waiting_for_reset_accounts,
            near_limit_accounts,
            stale_or_unavailable_accounts,
            needs_relogin_count,
            next_upcoming_reset: next_global_reset.map(|(_, s)| s),
            last_successful_sync_utc,
            active_cli_account_email: runtime.active_cli_account_email.clone(),
            active_cli_version: runtime.active_cli_version.clone(),
            last_poll_error: runtime.last_poll_error.clone(),
            is_polling: runtime.is_polling,
        },
        accounts: account_views,
        providers,
        generated_at_utc: now.to_rfc3339(),
    }
}

/// Evaluates all 6 notification event types for one account.
/// Callers check SQLite `notification_events` by `dedupe_key` before dispatching so alerts never spam.
pub fn evaluate_notifications(
    account: &Account,
    previous_by_group: &HashMap<String, QuotaSnapshot>,
    current_snapshots: &[QuotaSnapshot],
    current_group_views: &[ModelGroupView],
    account_status: AccountStatus,
    settings: &AppSettings,
    now: DateTime<Utc>,
) -> Vec<NotificationTrigger> {
    if !settings.notifications_enabled || !account.monitoring_enabled {
        return Vec::new();
    }

    let mut triggers = Vec::new();

    for (snap, gv) in current_snapshots.iter().zip(current_group_views.iter()) {
        let prev = previous_by_group.get(&snap.model_group);

        // 1. Five-hour quota reset
        if account.notify_on_5h_reset {
            if let (Some(p), Some(cur_pct)) = (prev, snap.five_hour_remaining_pct) {
                let prev_pct = p.five_hour_remaining_pct.unwrap_or(100.0);
                let jumped_up = prev_pct < 99.0 && (cur_pct - prev_pct) >= 10.0;
                let window_rolled = p.five_hour_reset_at_utc.is_some()
                    && p.five_hour_reset_at_utc != snap.five_hour_reset_at_utc
                    && cur_pct > prev_pct;
                if jumped_up || window_rolled {
                    let key_suffix = p
                        .five_hour_reset_at_utc
                        .as_deref()
                        .unwrap_or(&snap.collected_at_utc);
                    triggers.push(NotificationTrigger {
                        account_id: account.id.clone(),
                        account_name: account.display_name.clone(),
                        event_type: "reset_5h".to_string(),
                        dedupe_key: format!("{}:{}:reset_5h:{}", account.id, snap.model_group, key_suffix),
                        title: format!("5-hour quota reset — {}", account.display_name),
                        body: format!(
                            "{} 5-hour quota is now {:.0}% remaining.",
                            snap.model_group, cur_pct
                        ),
                    });
                }
            }
        }

        // 2. Weekly quota reset
        if account.notify_on_weekly_reset {
            if let (Some(p), Some(cur_pct)) = (prev, snap.weekly_remaining_pct) {
                let prev_pct = p.weekly_remaining_pct.unwrap_or(100.0);
                let jumped_up = prev_pct < 99.0 && (cur_pct - prev_pct) >= 10.0;
                let window_rolled = p.weekly_reset_at_utc.is_some()
                    && p.weekly_reset_at_utc != snap.weekly_reset_at_utc
                    && cur_pct > prev_pct;
                if jumped_up || window_rolled {
                    let key_suffix = p
                        .weekly_reset_at_utc
                        .as_deref()
                        .unwrap_or(&snap.collected_at_utc);
                    triggers.push(NotificationTrigger {
                        account_id: account.id.clone(),
                        account_name: account.display_name.clone(),
                        event_type: "reset_weekly".to_string(),
                        dedupe_key: format!(
                            "{}:{}:reset_weekly:{}",
                            account.id, snap.model_group, key_suffix
                        ),
                        title: format!("Weekly quota reset — {}", account.display_name),
                        body: format!(
                            "{} weekly quota is now {:.0}% remaining.",
                            snap.model_group, cur_pct
                        ),
                    });
                }
            }
        }

        // 3. Account/group becomes available again after exhaustion
        if account.notify_on_available {
            if let Some(p) = prev {
                let prev_status = classify_quota_levels(
                    p.five_hour_remaining_pct,
                    p.five_hour_reset_at_utc.as_deref(),
                    p.weekly_remaining_pct,
                    p.weekly_reset_at_utc.as_deref(),
                    now,
                );
                let was_unavailable = matches!(
                    prev_status,
                    AccountStatus::Exhausted | AccountStatus::WaitingForReset
                );
                let now_available =
                    matches!(gv.status, AccountStatus::Available | AccountStatus::NearLimit);
                if was_unavailable && now_available {
                    let key_suffix = p
                        .five_hour_reset_at_utc
                        .as_deref()
                        .or(p.weekly_reset_at_utc.as_deref())
                        .unwrap_or(&snap.collected_at_utc);
                    triggers.push(NotificationTrigger {
                        account_id: account.id.clone(),
                        account_name: account.display_name.clone(),
                        event_type: "available".to_string(),
                        dedupe_key: format!("{}:{}:available:{}", account.id, snap.model_group, key_suffix),
                        title: format!("Account available — {}", account.display_name),
                        body: format!("{} is available to use again.", snap.model_group),
                    });
                }
            }
        }

        // 4. Quota falls below 20%
        if account.notify_on_low_quota {
            let cur_min = min_option(snap.five_hour_remaining_pct, snap.weekly_remaining_pct);
            let prev_min =
                prev.and_then(|p| min_option(p.five_hour_remaining_pct, p.weekly_remaining_pct));
            if let Some(cur) = cur_min {
                let crossed_below = cur < LOW_QUOTA_THRESHOLD_PCT
                    && cur > EXHAUSTED_THRESHOLD_PCT
                    && prev_min.map(|p| p >= LOW_QUOTA_THRESHOLD_PCT).unwrap_or(true);
                if crossed_below {
                    let window_key = snap
                        .five_hour_reset_at_utc
                        .as_deref()
                        .or(snap.weekly_reset_at_utc.as_deref())
                        .unwrap_or("unknown");
                    triggers.push(NotificationTrigger {
                        account_id: account.id.clone(),
                        account_name: account.display_name.clone(),
                        event_type: "low_quota".to_string(),
                        dedupe_key: format!("{}:{}:low_quota:{}", account.id, snap.model_group, window_key),
                        title: format!("Low quota warning — {}", account.display_name),
                        body: format!(
                            "{} dropped to {:.0}% remaining.",
                            snap.model_group, cur
                        ),
                    });
                }
            }
        }
    }

    // 5. Monitoring error
    if account.notify_on_monitoring_error {
        if let Some(ref err) = account.last_error {
            let hour_bucket = now.format("%Y-%m-%dT%H").to_string();
            triggers.push(NotificationTrigger {
                account_id: account.id.clone(),
                account_name: account.display_name.clone(),
                event_type: "error".to_string(),
                dedupe_key: format!("{}:error:{}:{}", account.id, hour_bucket, err),
                title: format!("Monitoring error — {}", account.display_name),
                body: err.clone(),
            });
        }
    }

    // 6. Data becomes stale
    if account.notify_on_stale && account_status == AccountStatus::Stale {
        let sync_marker = account
            .last_synced_at_utc
            .as_deref()
            .unwrap_or("never");
        triggers.push(NotificationTrigger {
            account_id: account.id.clone(),
            account_name: account.display_name.clone(),
            event_type: "stale".to_string(),
            dedupe_key: format!("{}:stale:{}", account.id, sync_marker),
            title: format!("Stale quota data — {}", account.display_name),
            body: format!(
                "Quota data for {} has not been refreshed recently.",
                account.display_name
            ),
        });
    }

    triggers
}

fn min_option(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y),
        (None, None) => None,
    }
}
