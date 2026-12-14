use serde::{Deserialize, Serialize};

pub const DEFAULT_PROVIDER_ID: &str = "agy";
pub const CODEX_PROVIDER_ID: &str = "codex";
pub const AUTH_REQUIRED_PREFIX: &str = "AUTH_REQUIRED:";
pub const DEFAULT_POLLING_INTERVAL_SECS: u64 = 60;
pub const MIN_POLLING_INTERVAL_SECS: u64 = 15;
pub const DEFAULT_STALE_THRESHOLD_SECS: u64 = 300;
pub const SNAPSHOT_RETENTION_DAYS: i64 = 30;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderCapabilities {
    pub provider_id: String,
    pub display_name: String,
    pub supports_native_profiles: bool,
    pub supports_background_multi_account: bool,
    pub limitation_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WindowKind {
    FiveHour,
    Weekly,
    Other(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BucketReading {
    pub bucket_id: String,
    pub bucket_name: String,
    pub window_kind: WindowKind,
    pub remaining_fraction: f64,
    pub reset_time_utc: Option<String>,
    pub reset_time_is_estimated: bool,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelGroupReading {
    pub group_id: String,
    pub group_name: String,
    pub group_description: Option<String>,
    pub buckets: Vec<BucketReading>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VerifiedUsageReport {
    pub provider_id: String,
    pub verified_account_id: String,
    pub email: Option<String>,
    pub profile_ref: Option<String>,
    pub cli_version: Option<String>,
    pub collected_at_utc: String,
    pub groups: Vec<ModelGroupReading>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub provider_id: String,
    pub display_name: String,
    pub verified_account_id: String,
    pub email: Option<String>,
    pub profile_ref: Option<String>,
    pub monitoring_enabled: bool,
    pub is_currently_active: bool,
    pub last_active_at_utc: Option<String>,
    pub last_synced_at_utc: Option<String>,
    pub last_error: Option<String>,
    pub notify_on_5h_reset: bool,
    pub notify_on_weekly_reset: bool,
    pub notify_on_available: bool,
    pub notify_on_low_quota: bool,
    pub notify_on_monitoring_error: bool,
    pub notify_on_stale: bool,
    pub created_at_utc: String,
    pub updated_at_utc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountInput {
    pub id: Option<String>,
    pub provider_id: String,
    pub display_name: String,
    pub verified_account_id: String,
    pub email: Option<String>,
    pub profile_ref: Option<String>,
    pub monitoring_enabled: bool,
    pub notify_on_5h_reset: bool,
    pub notify_on_weekly_reset: bool,
    pub notify_on_available: bool,
    pub notify_on_low_quota: bool,
    pub notify_on_monitoring_error: bool,
    pub notify_on_stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QuotaSnapshot {
    pub id: i64,
    pub account_id: String,
    pub provider_id: String,
    pub model_group: String,
    pub model_group_description: Option<String>,
    pub five_hour_remaining_pct: Option<f64>,
    pub five_hour_reset_at_utc: Option<String>,
    pub weekly_remaining_pct: Option<f64>,
    pub weekly_reset_at_utc: Option<String>,
    pub collected_at_utc: String,
    pub data_source: String,
    pub data_source_version: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum AccountStatus {
    Available,
    NearLimit,
    WaitingForReset,
    Exhausted,
    Stale,
    MonitoringUnavailable,
    NeedsRelogin,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelGroupView {
    pub model_group: String,
    pub model_group_description: Option<String>,
    pub status: AccountStatus,
    pub five_hour_remaining_pct: Option<f64>,
    pub five_hour_reset_at_utc: Option<String>,
    pub five_hour_reset_elapsed: bool,
    pub weekly_remaining_pct: Option<f64>,
    pub weekly_reset_at_utc: Option<String>,
    pub weekly_reset_elapsed: bool,
    pub reset_time_is_estimated: bool,
    pub collected_at_utc: String,
    pub data_source: String,
    pub data_source_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AccountDashboardView {
    pub account: Account,
    pub status: AccountStatus,
    pub is_stale: bool,
    pub needs_relogin: bool,
    pub relogin_reason: Option<String>,
    pub has_elapsed_reset_while_inactive: bool,
    pub model_groups: Vec<ModelGroupView>,
    pub next_reset_at_utc: Option<String>,
    pub next_reset_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NextResetSummary {
    pub account_id: String,
    pub account_name: String,
    pub model_group: String,
    pub window_kind: WindowKind,
    pub reset_at_utc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DashboardSummary {
    pub total_accounts: usize,
    pub monitored_accounts: usize,
    pub available_accounts: usize,
    pub waiting_for_reset_accounts: usize,
    pub near_limit_accounts: usize,
    pub stale_or_unavailable_accounts: usize,
    pub needs_relogin_count: usize,
    pub next_upcoming_reset: Option<NextResetSummary>,
    pub last_successful_sync_utc: Option<String>,
    pub active_cli_account_email: Option<String>,
    pub active_cli_version: Option<String>,
    pub last_poll_error: Option<String>,
    pub is_polling: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DashboardState {
    pub summary: DashboardSummary,
    pub accounts: Vec<AccountDashboardView>,
    pub providers: Vec<ProviderCapabilities>,
    pub generated_at_utc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppSettings {
    pub polling_interval_secs: u64,
    pub stale_threshold_secs: u64,
    pub agy_binary_path: Option<String>,
    #[serde(default)]
    pub codex_binary_path: Option<String>,
    pub theme: String,
    pub start_at_login: bool,
    pub notifications_enabled: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            polling_interval_secs: DEFAULT_POLLING_INTERVAL_SECS,
            stale_threshold_secs: DEFAULT_STALE_THRESHOLD_SECS,
            agy_binary_path: None,
            codex_binary_path: None,
            theme: "system".to_string(),
            start_at_login: false,
            notifications_enabled: true,
        }
    }
}

impl AppSettings {
    pub fn sanitized(mut self) -> Self {
        if self.polling_interval_secs < MIN_POLLING_INTERVAL_SECS {
            self.polling_interval_secs = MIN_POLLING_INTERVAL_SECS;
        }
        if self.stale_threshold_secs < self.polling_interval_secs {
            self.stale_threshold_secs = self.polling_interval_secs.saturating_mul(3).max(60);
        }
        if !matches!(self.theme.as_str(), "system" | "dark" | "light") {
            self.theme = "system".to_string();
        }
        self.agy_binary_path = self
            .agy_binary_path
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self.codex_binary_path = self
            .codex_binary_path
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self
    }

    pub fn effective_stale_threshold_secs(&self) -> i64 {
        let min_dynamic = self.polling_interval_secs.saturating_mul(3);
        self.stale_threshold_secs.max(min_dynamic) as i64
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NotificationTrigger {
    pub account_id: String,
    pub account_name: String,
    pub event_type: String,
    pub dedupe_key: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Default)]
pub struct RuntimePollStatus {
    pub is_polling: bool,
    pub consecutive_errors: u32,
    pub last_poll_error: Option<String>,
    pub last_successful_sync_utc: Option<String>,
    pub active_cli_account_email: Option<String>,
    pub active_cli_version: Option<String>,
}
