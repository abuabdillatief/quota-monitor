use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::Utc;
use tokio::sync::{Mutex, Notify};

use crate::docker::{
    container_name_from_profile_ref, ensure_container_started, resolve_docker_binary,
    DOCKER_PROFILE_PREFIX,
};
use crate::domain::models::{
    DashboardState, NotificationTrigger, RuntimePollStatus, AUTH_REQUIRED_PREFIX,
    CODEX_PROVIDER_ID, DEFAULT_PROVIDER_ID, SNAPSHOT_RETENTION_DAYS,
};
use crate::domain::quota_engine::{build_dashboard_state, evaluate_notifications};
use crate::providers::{AdapterError, ProviderRegistry};
use crate::storage::sqlite::Database;

pub const MAX_BACKOFF_SECS: u64 = 15 * 60;

/// Exponential backoff capped at 15 minutes (900 seconds).
pub fn compute_backoff_secs(base_interval_secs: u64, consecutive_errors: u32) -> u64 {
    let base = base_interval_secs.max(15);
    if consecutive_errors == 0 {
        return base;
    }
    let exp = consecutive_errors.min(6);
    let factor = 1u64 << exp;
    base.saturating_mul(factor).min(MAX_BACKOFF_SECS)
}

pub struct PollOutcome {
    pub state: DashboardState,
    pub notifications: Vec<NotificationTrigger>,
}

pub struct MonitorCore {
    pub db: Arc<Database>,
    pub registry: Arc<ProviderRegistry>,
    pub runtime: RwLock<RuntimePollStatus>,
    poll_lock: Mutex<()>,
    wakeup: Notify,
}

impl MonitorCore {
    pub fn new(db: Arc<Database>, registry: Arc<ProviderRegistry>) -> Self {
        Self {
            db,
            registry,
            runtime: RwLock::new(RuntimePollStatus::default()),
            poll_lock: Mutex::new(()),
            wakeup: Notify::new(),
        }
    }

    pub fn notify_wakeup(&self) {
        self.wakeup.notify_one();
    }

    pub async fn wait_for_next_tick(&self, delay: Duration) {
        let _ = tokio::time::timeout(delay, self.wakeup.notified()).await;
    }

    pub fn current_delay_secs(&self) -> u64 {
        let base = self
            .db
            .get_settings()
            .map(|s| s.polling_interval_secs)
            .unwrap_or(60);
        let errors = self
            .runtime
            .read()
            .map(|r| r.consecutive_errors)
            .unwrap_or(0);
        compute_backoff_secs(base, errors)
    }

    pub fn get_dashboard_state(&self) -> Result<DashboardState, String> {
        let settings = self.db.get_settings().map_err(|e| e.to_string())?;
        let accounts = self.db.list_accounts().map_err(|e| e.to_string())?;
        let mut latest_by_account = HashMap::new();
        for acct in &accounts {
            let (latest, _) = self
                .db
                .latest_and_previous_snapshots_for_account(&acct.id)
                .map_err(|e| e.to_string())?;
            latest_by_account.insert(acct.id.clone(), latest);
        }
        let runtime = self
            .runtime
            .read()
            .map(|r| r.clone())
            .unwrap_or_default();
        Ok(build_dashboard_state(
            accounts,
            &latest_by_account,
            self.registry.list_capabilities(),
            &settings,
            &runtime,
            Utc::now(),
        ))
    }

    /// Runs one single-flight poll cycle:
    /// 1. Poll local host `agy` and local host `codex` (for whichever adapters are registered)
    /// 2. Sequentially (1 at a time) poll every enabled Docker container account (`agy` and `codex`)
    pub async fn poll_once(&self) -> Result<PollOutcome, String> {
        let _guard = self.poll_lock.lock().await;

        if let Ok(mut rt) = self.runtime.write() {
            rt.is_polling = true;
        }

        let now = Utc::now();
        let mut any_success = false;
        let mut host_errors: Vec<String> = Vec::new();

        // 1. Poll local host CLIs (agy and codex)
        for provider_id in [DEFAULT_PROVIDER_ID, CODEX_PROVIDER_ID] {
            let Some(adapter) = self.registry.get(provider_id) else {
                continue;
            };

            match adapter.poll_active(None).await {
                Ok(report) => {
                    any_success = true;
                    let _ = self.db.record_verified_poll(&report);

                    if let Ok(mut rt) = self.runtime.write() {
                        rt.last_successful_sync_utc = Some(report.collected_at_utc.clone());
                        if provider_id == DEFAULT_PROVIDER_ID {
                            rt.active_cli_account_email = report.email.clone();
                            rt.active_cli_version = report.cli_version.clone();
                        }
                    }
                }
                Err(err) => {
                    match &err {
                        AdapterError::SignedOut => {
                            let auth_msg = format!(
                                "{AUTH_REQUIRED_PREFIX} Local {provider_id} CLI is signed out — run `{provider_id} login`"
                            );
                            let _ = self
                                .db
                                .clear_active_for_provider(provider_id, Some(&auth_msg));
                            if provider_id == DEFAULT_PROVIDER_ID {
                                if let Ok(mut rt) = self.runtime.write() {
                                    rt.active_cli_account_email = None;
                                }
                            }
                        }
                        AdapterError::BinaryNotFound(_) => {
                            // If optional secondary CLI (like codex) is not installed on host, don't spam global banner
                            if provider_id == DEFAULT_PROVIDER_ID {
                                let err_msg = err.to_string();
                                let _ = self.db.record_poll_error(provider_id, &err_msg);
                                host_errors.push(err_msg);
                            }
                        }
                        AdapterError::IdentityMismatch { .. } => {
                            // Discard snapshot completely; do not mutate SQLite snapshots
                            host_errors.push(err.to_string());
                        }
                        _ => {
                            let err_msg = err.to_string();
                            let _ = self.db.record_poll_error(provider_id, &err_msg);
                            host_errors.push(format!("{provider_id}: {err_msg}"));
                        }
                    }
                }
            }
        }

        // 2. Sequentially poll every enabled Docker-backed account (1 at a time to keep Colima RAM low)
        let container_accounts: Vec<(String, String, String)> = self
            .db
            .list_accounts()
            .unwrap_or_default()
            .into_iter()
            .filter(|a| a.monitoring_enabled)
            .filter_map(|a| {
                a.profile_ref
                    .filter(|p| p.starts_with(DOCKER_PROFILE_PREFIX))
                    .map(|p| (a.id, a.provider_id, p))
            })
            .collect();

        for (account_id, provider_id, profile_ref) in container_accounts {
            let Some(adapter) = self.registry.get(&provider_id) else {
                continue;
            };

            let mut poll_res = adapter.poll_active(Some(&profile_ref)).await;

            // If container is stopped, attempt `docker start <container>` once and retry
            if let Err(AdapterError::CommandFailed { ref message, .. }) = poll_res {
                let lower = message.to_lowercase();
                if lower.contains("is not running") || lower.contains("is restarting") {
                    if let (Ok(docker_bin), Ok(container_name)) = (
                        resolve_docker_binary(None),
                        container_name_from_profile_ref(&profile_ref),
                    ) {
                        if ensure_container_started(&docker_bin, &container_name)
                            .await
                            .is_ok()
                        {
                            poll_res = adapter.poll_active(Some(&profile_ref)).await;
                        }
                    }
                }
            }

            match poll_res {
                Ok(report) => {
                    any_success = true;
                    let _ = self.db.record_verified_poll(&report);
                    if let Ok(mut rt) = self.runtime.write() {
                        rt.last_successful_sync_utc = Some(report.collected_at_utc.clone());
                        if provider_id == DEFAULT_PROVIDER_ID && rt.active_cli_version.is_none() {
                            rt.active_cli_version = report.cli_version.clone();
                        }
                    }
                }
                Err(AdapterError::SignedOut) => {
                    let auth_msg = format!(
                        "{AUTH_REQUIRED_PREFIX} Session expired or signed out in container"
                    );
                    let _ = self.db.record_account_poll_error(&account_id, &auth_msg);
                }
                Err(AdapterError::IdentityMismatch { .. }) => {
                    let _ = self.db.record_account_poll_error(
                        &account_id,
                        "Account changed during container poll; snapshot discarded",
                    );
                }
                Err(err) => {
                    let _ = self
                        .db
                        .record_account_poll_error(&account_id, &err.to_string());
                }
            }
        }

        if any_success {
            let _ = self.db.prune_old_snapshots(SNAPSHOT_RETENTION_DAYS, now);
        }

        let joined_host_err = if host_errors.is_empty() {
            None
        } else {
            Some(host_errors.join(" · "))
        };

        if let Ok(mut rt) = self.runtime.write() {
            rt.is_polling = false;
            if any_success {
                rt.consecutive_errors = 0;
                rt.last_poll_error = joined_host_err;
            } else {
                rt.consecutive_errors = rt.consecutive_errors.saturating_add(1);
                rt.last_poll_error = joined_host_err;
            }
        }

        let settings = self.db.get_settings().map_err(|e| e.to_string())?;
        let state = self.get_dashboard_state()?;

        // Evaluate notifications across all accounts, deduplicated via SQLite
        let mut to_dispatch = Vec::new();
        for view in &state.accounts {
            if let Ok((latest, prev_map)) = self
                .db
                .latest_and_previous_snapshots_for_account(&view.account.id)
            {
                let candidates = evaluate_notifications(
                    &view.account,
                    &prev_map,
                    &latest,
                    &view.model_groups,
                    view.status,
                    &settings,
                    now,
                );
                for trig in candidates {
                    if let Ok(inserted) = self.db.record_notification_fired(
                        &trig.account_id,
                        &trig.event_type,
                        &trig.dedupe_key,
                        now,
                    ) {
                        if inserted {
                            to_dispatch.push(trig);
                        }
                    }
                }
            }
        }

        Ok(PollOutcome {
            state,
            notifications: to_dispatch,
        })
    }
}
