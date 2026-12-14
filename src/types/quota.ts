export type AccountStatus =
  | "available"
  | "near_limit"
  | "waiting_for_reset"
  | "exhausted"
  | "stale"
  | "monitoring_unavailable"
  | "needs_relogin";

export type WindowKind = "five_hour" | "weekly" | { other: string };

export interface ProviderCapabilities {
  provider_id: string;
  display_name: string;
  supports_native_profiles: boolean;
  supports_background_multi_account: boolean;
  limitation_note: string | null;
}

export interface Account {
  id: string;
  provider_id: string;
  display_name: string;
  verified_account_id: string;
  email: string | null;
  profile_ref: string | null;
  monitoring_enabled: boolean;
  is_currently_active: boolean;
  last_active_at_utc: string | null;
  last_synced_at_utc: string | null;
  last_error: string | null;
  notify_on_5h_reset: boolean;
  notify_on_weekly_reset: boolean;
  notify_on_available: boolean;
  notify_on_low_quota: boolean;
  notify_on_monitoring_error: boolean;
  notify_on_stale: boolean;
  created_at_utc: string;
  updated_at_utc: string;
}

export interface AccountInput {
  id: string | null;
  provider_id: string;
  display_name: string;
  verified_account_id: string;
  email: string | null;
  profile_ref: string | null;
  monitoring_enabled: boolean;
  notify_on_5h_reset: boolean;
  notify_on_weekly_reset: boolean;
  notify_on_available: boolean;
  notify_on_low_quota: boolean;
  notify_on_monitoring_error: boolean;
  notify_on_stale: boolean;
}

export interface ModelGroupView {
  model_group: string;
  model_group_description: string | null;
  status: AccountStatus;
  five_hour_remaining_pct: number | null;
  five_hour_reset_at_utc: string | null;
  five_hour_reset_elapsed: boolean;
  weekly_remaining_pct: number | null;
  weekly_reset_at_utc: string | null;
  weekly_reset_elapsed: boolean;
  reset_time_is_estimated: boolean;
  collected_at_utc: string;
  data_source: string;
  data_source_version: string | null;
}

export interface AccountDashboardView {
  account: Account;
  status: AccountStatus;
  is_stale: boolean;
  needs_relogin: boolean;
  relogin_reason: string | null;
  has_elapsed_reset_while_inactive: boolean;
  model_groups: ModelGroupView[];
  next_reset_at_utc: string | null;
  next_reset_label: string | null;
}

export interface NextResetSummary {
  account_id: string;
  account_name: string;
  model_group: string;
  window_kind: WindowKind;
  reset_at_utc: string;
}

export interface DashboardSummary {
  total_accounts: number;
  monitored_accounts: number;
  available_accounts: number;
  waiting_for_reset_accounts: number;
  near_limit_accounts: number;
  stale_or_unavailable_accounts: number;
  needs_relogin_count: number;
  next_upcoming_reset: NextResetSummary | null;
  last_successful_sync_utc: string | null;
  active_cli_account_email: string | null;
  active_cli_version: string | null;
  last_poll_error: string | null;
  is_polling: boolean;
}

export interface DashboardState {
  summary: DashboardSummary;
  accounts: AccountDashboardView[];
  providers: ProviderCapabilities[];
  generated_at_utc: string;
}

export interface AppSettings {
  polling_interval_secs: number;
  stale_threshold_secs: number;
  agy_binary_path: string | null;
  codex_binary_path: string | null;
  theme: "system" | "dark" | "light";
  start_at_login: boolean;
  notifications_enabled: boolean;
}

export interface DockerStatus {
  available: boolean;
  image_ready: boolean;
  codex_image_ready: boolean;
  runtime_info: string | null;
  error: string | null;
}

export interface StartedContainerLogin {
  session_id: string;
  provider_id: string;
  container_name: string;
  auth_url: string;
  device_code: string | null;
  is_relogin: boolean;
}

export function isContainerProfile(profileRef: string | null | undefined): boolean {
  return Boolean(profileRef && profileRef.startsWith("docker:"));
}

