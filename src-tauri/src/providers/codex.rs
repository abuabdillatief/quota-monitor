use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;

use crate::docker::{container_name_from_profile_ref, resolve_docker_binary};
use crate::domain::models::{
    BucketReading, ModelGroupReading, ProviderCapabilities, VerifiedUsageReport, WindowKind,
    CODEX_PROVIDER_ID,
};
use crate::providers::agy::{parse_version, validate_binary_path};
use crate::providers::runner::{CommandRunner, MAX_CLI_OUTPUT_BYTES};
use crate::providers::{AdapterError, ProviderAdapter};

const HOST_VERSION_TIMEOUT: Duration = Duration::from_secs(5);
const HOST_RPC_TIMEOUT: Duration = Duration::from_secs(15);
const DOCKER_VERSION_TIMEOUT: Duration = Duration::from_secs(15);
const DOCKER_RPC_TIMEOUT: Duration = Duration::from_secs(30);

pub const CODEX_RPC_PAYLOAD: &str = concat!(
    r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"quota-monitor","version":"0.1.0"}}}"#,
    "\n",
    r#"{"jsonrpc":"2.0","method":"initialized"}"#,
    "\n",
    r#"{"jsonrpc":"2.0","id":2,"method":"account/read","params":{}}"#,
    "\n",
    r#"{"jsonrpc":"2.0","id":3,"method":"account/rateLimits/read","params":{}}"#,
    "\n"
);

#[derive(Debug, Deserialize)]
struct CodexAccountReadResult {
    account: Option<CodexAccountInfo>,
    #[serde(rename = "userId")]
    user_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CodexAccountInfo {
    email: Option<String>,
    #[serde(rename = "planType")]
    plan_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CodexRateLimitsReadResult {
    #[serde(rename = "rateLimits")]
    rate_limits: Option<CodexRateLimitEntry>,
    #[serde(rename = "rateLimitsByLimitId")]
    rate_limits_by_limit_id: Option<BTreeMap<String, CodexRateLimitEntry>>,
}

#[derive(Debug, Deserialize)]
struct CodexRateLimitEntry {
    #[serde(rename = "limitId")]
    limit_id: Option<String>,
    #[serde(rename = "limitName")]
    limit_name: Option<String>,
    #[serde(rename = "planType")]
    plan_type: Option<String>,
    primary: Option<CodexRateLimitWindow>,
    secondary: Option<CodexRateLimitWindow>,
}

#[derive(Debug, Deserialize)]
struct CodexRateLimitWindow {
    #[serde(rename = "usedPercent")]
    used_percent: f64,
    #[serde(rename = "windowDurationMins")]
    window_duration_mins: Option<i64>,
    #[serde(rename = "resetsAt")]
    resets_at: Option<i64>,
}

pub struct CodexParsedPoll {
    pub verified_account_id: String,
    pub email: Option<String>,
    pub groups: Vec<ModelGroupReading>,
}

/// Returns true once both JSON-RPC responses `id: 2` (`account/read`) and `id: 3` (`account/rateLimits/read`)
/// have been received (in any order). Also returns early if `id: 2` confirms signed-out (`account: null`).
pub fn has_required_codex_responses(stdout: &str) -> bool {
    let mut got_account = false;
    let mut got_limits = false;
    let mut signed_out = false;

    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            match val.get("id").and_then(|v| v.as_i64()) {
                Some(2) => {
                    got_account = true;
                    if val
                        .get("result")
                        .and_then(|r| r.get("account"))
                        .map(|a| a.is_null())
                        .unwrap_or(false)
                    {
                        signed_out = true;
                    }
                }
                Some(3) => {
                    got_limits = true;
                }
                _ => {}
            }
        }
    }

    signed_out || (got_account && got_limits)
}

/// Parses newline-delimited JSON-RPC output from `codex app-server --stdio`.
/// Handles out-of-order response IDs and ignores JSON-RPC notification lines.
pub fn parse_codex_rpc_output(stdout: &str) -> Result<CodexParsedPoll, AdapterError> {
    let mut resp_account: Option<Value> = None;
    let mut resp_limits: Option<Value> = None;

    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        // Ignore JSON-RPC notifications (lines without an `id`)
        let Some(id) = val.get("id").and_then(|v| v.as_i64()) else {
            continue;
        };
        match id {
            2 => resp_account = Some(val),
            3 => resp_limits = Some(val),
            _ => {}
        }
    }

    let acct_val = resp_account.ok_or_else(|| {
        AdapterError::ParseError("Missing JSON-RPC response for account/read (id=2)".to_string())
    })?;
    if let Some(err) = acct_val.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("account/read error");
        if msg.to_lowercase().contains("auth") || msg.to_lowercase().contains("login") {
            return Err(AdapterError::SignedOut);
        }
        return Err(AdapterError::CommandFailed {
            exit_code: 1,
            message: msg.to_string(),
        });
    }

    let acct_result_val = acct_val
        .get("result")
        .cloned()
        .ok_or_else(|| AdapterError::ParseError("Missing result in account/read".to_string()))?;
    let acct_res: CodexAccountReadResult = serde_json::from_value(acct_result_val)
        .map_err(|e| AdapterError::ParseError(format!("Invalid account/read result: {e}")))?;

    let Some(acct_info) = acct_res.account else {
        return Err(AdapterError::SignedOut);
    };

    let email = acct_info
        .email
        .map(|e| e.trim().to_lowercase())
        .filter(|e| !e.is_empty());
    let verified_account_id = email
        .clone()
        .or_else(|| {
            acct_res
                .user_id
                .map(|u| u.trim().to_lowercase())
                .filter(|u| !u.is_empty())
        })
        .ok_or_else(|| {
            AdapterError::ParseError("Codex account/read returned neither email nor userId".into())
        })?;

    let limits_val = resp_limits.ok_or_else(|| {
        AdapterError::ParseError(
            "Missing JSON-RPC response for account/rateLimits/read (id=3)".to_string(),
        )
    })?;
    if let Some(err) = limits_val.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("account/rateLimits/read error");
        if msg.to_lowercase().contains("auth") || msg.to_lowercase().contains("login") {
            return Err(AdapterError::SignedOut);
        }
        return Err(AdapterError::CommandFailed {
            exit_code: 1,
            message: msg.to_string(),
        });
    }

    let limits_result_val = limits_val.get("result").cloned().ok_or_else(|| {
        AdapterError::ParseError("Missing result in account/rateLimits/read".to_string())
    })?;
    let limits_res: CodexRateLimitsReadResult = serde_json::from_value(limits_result_val)
        .map_err(|e| {
            AdapterError::ParseError(format!("Invalid account/rateLimits/read result: {e}"))
        })?;

    let mut entries: Vec<(String, CodexRateLimitEntry)> = Vec::new();
    if let Some(map) = limits_res.rate_limits_by_limit_id {
        if !map.is_empty() {
            for (k, v) in map {
                entries.push((k, v));
            }
        }
    }
    if entries.is_empty() {
        if let Some(single) = limits_res.rate_limits {
            let key = single
                .limit_id
                .clone()
                .unwrap_or_else(|| "codex".to_string());
            entries.push((key, single));
        }
    }

    let mut groups = Vec::with_capacity(entries.len());
    for (key, entry) in entries {
        let group_name = entry
            .limit_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| humanize_limit_id(&key));

        let plan = entry
            .plan_type
            .as_deref()
            .or(acct_info.plan_type.as_deref())
            .unwrap_or("unknown");

        let mut buckets = Vec::new();
        let mut window_labels = Vec::new();

        for (slot_name, win_opt) in [("primary", entry.primary), ("secondary", entry.secondary)] {
            if let Some(win) = win_opt {
                let mins = win.window_duration_mins.unwrap_or(10080);
                let window_kind = if mins <= 360 {
                    WindowKind::FiveHour
                } else {
                    WindowKind::Weekly
                };
                let duration_label = format_window_mins(mins);
                window_labels.push(duration_label.clone());

                let remaining_fraction = ((100.0 - win.used_percent) / 100.0).clamp(0.0, 1.0);
                let reset_time_utc = win
                    .resets_at
                    .and_then(|ts| DateTime::from_timestamp(ts, 0).map(|dt| dt.to_rfc3339()));

                buckets.push(BucketReading {
                    bucket_id: format!("{key}-{slot_name}"),
                    bucket_name: format!("{duration_label} Limit Remaining"),
                    window_kind,
                    remaining_fraction,
                    reset_time_utc,
                    reset_time_is_estimated: false,
                    description: Some(format!("Window: {duration_label}")),
                });
            }
        }

        let desc = if window_labels.is_empty() {
            format!("Plan: {plan}")
        } else if window_labels.len() == 1 {
            format!("Plan: {plan} · Primary window: {}", window_labels[0])
        } else {
            format!("Plan: {plan} · Windows: {}", window_labels.join(" + "))
        };

        groups.push(ModelGroupReading {
            group_id: key.to_lowercase(),
            group_name,
            group_description: Some(desc),
            buckets,
        });
    }

    Ok(CodexParsedPoll {
        verified_account_id,
        email,
        groups,
    })
}

fn humanize_limit_id(limit_id: &str) -> String {
    if limit_id.eq_ignore_ascii_case("codex") {
        return "Codex".to_string();
    }
    limit_id
        .split(['_', '-'])
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_window_mins(mins: i64) -> String {
    if mins <= 0 {
        return "unknown".to_string();
    }
    if mins % 1440 == 0 {
        return format!("{}d", mins / 1440);
    }
    if mins % 60 == 0 {
        return format!("{}h", mins / 60);
    }
    format!("{mins}m")
}

pub struct CodexAdapter<R: CommandRunner> {
    runner: Arc<R>,
    custom_binary_path: RwLock<Option<String>>,
    custom_docker_path: RwLock<Option<String>>,
    cached_version: RwLock<Option<String>>,
}

impl<R: CommandRunner> CodexAdapter<R> {
    pub fn new(runner: Arc<R>, custom_binary_path: Option<String>) -> Self {
        Self {
            runner,
            custom_binary_path: RwLock::new(custom_binary_path),
            custom_docker_path: RwLock::new(None),
            cached_version: RwLock::new(None),
        }
    }

    pub fn with_docker_binary(self, docker_binary_path: Option<String>) -> Self {
        if let Ok(mut guard) = self.custom_docker_path.write() {
            *guard = docker_binary_path;
        }
        self
    }

    pub fn set_custom_binary_path(&self, path: Option<String>) {
        if let Ok(mut guard) = self.custom_binary_path.write() {
            *guard = path.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        }
        if let Ok(mut ver) = self.cached_version.write() {
            *ver = None;
        }
    }

    pub fn resolve_binary_path(&self) -> Result<String, AdapterError> {
        if let Ok(guard) = self.custom_binary_path.read() {
            if let Some(ref custom) = *guard {
                validate_binary_path(custom)?;
                return Ok(custom.clone());
            }
        }

        if let Some(home) = dirs::home_dir() {
            let local_bin: PathBuf = home.join(".local").join("bin").join("codex");
            if local_bin.is_file() {
                return Ok(local_bin.to_string_lossy().to_string());
            }
        }

        Ok("codex".to_string())
    }

    pub fn resolve_docker_path(&self) -> Result<String, AdapterError> {
        let custom = self
            .custom_docker_path
            .read()
            .ok()
            .and_then(|g| g.clone());
        resolve_docker_binary(custom.as_deref()).map_err(AdapterError::InvalidBinaryPath)
    }

    async fn get_or_fetch_version(&self, container_name: Option<&str>) -> Option<String> {
        if container_name.is_none() {
            if let Ok(guard) = self.cached_version.read() {
                if guard.is_some() {
                    return guard.clone();
                }
            }
        }
        let out = match container_name {
            None => {
                let binary = self.resolve_binary_path().ok()?;
                self.runner
                    .run(
                        &binary,
                        &["--version"],
                        HOST_VERSION_TIMEOUT,
                        MAX_CLI_OUTPUT_BYTES,
                    )
                    .await
                    .ok()?
            }
            Some(container) => {
                let docker_bin = self.resolve_docker_path().ok()?;
                self.runner
                    .run(
                        &docker_bin,
                        &["exec", container, "codex", "--version"],
                        DOCKER_VERSION_TIMEOUT,
                        MAX_CLI_OUTPUT_BYTES,
                    )
                    .await
                    .ok()?
            }
        };
        if out.exit_code != 0 {
            return None;
        }
        let ver = parse_version(&out.stdout);
        if container_name.is_none() {
            if let Some(ref v) = ver {
                if let Ok(mut guard) = self.cached_version.write() {
                    *guard = Some(v.clone());
                }
            }
        }
        ver
    }
}

#[async_trait]
impl<R: CommandRunner + 'static> ProviderAdapter for CodexAdapter<R> {
    fn provider_id(&self) -> &str {
        CODEX_PROVIDER_ID
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            provider_id: CODEX_PROVIDER_ID.to_string(),
            display_name: "Codex CLI (codex)".to_string(),
            supports_native_profiles: false,
            supports_background_multi_account: true,
            limitation_note: Some(
                "Local macOS codex tracks the currently signed-in account via official read-only JSON-RPC (`codex app-server --stdio`). Add additional accounts via Isolated Docker Containers (~2 MiB idle RAM each)."
                    .to_string(),
            ),
        }
    }

    async fn check_available(&self) -> Result<String, AdapterError> {
        let binary = self.resolve_binary_path()?;
        let out = self
            .runner
            .run(
                &binary,
                &["--version"],
                HOST_VERSION_TIMEOUT,
                MAX_CLI_OUTPUT_BYTES,
            )
            .await?;
        if out.exit_code != 0 {
            return Err(AdapterError::CommandFailed {
                exit_code: out.exit_code,
                message: out.stderr.trim().to_string(),
            });
        }
        let version = parse_version(&out.stdout)
            .ok_or_else(|| AdapterError::ParseError("Empty codex --version output".to_string()))?;
        if let Ok(mut guard) = self.cached_version.write() {
            *guard = Some(version.clone());
        }
        Ok(version)
    }

    async fn poll_active(
        &self,
        profile_ref: Option<&str>,
    ) -> Result<VerifiedUsageReport, AdapterError> {
        let container_name = match profile_ref {
            None => None,
            Some(pref) => Some(
                container_name_from_profile_ref(pref)
                    .map_err(AdapterError::InvalidBinaryPath)?,
            ),
        };
        let container_ref = container_name.as_deref();

        let out = match container_ref {
            None => {
                let binary = self.resolve_binary_path()?;
                self.runner
                    .run_with_stdin_until(
                        &binary,
                        &["app-server", "--stdio"],
                        CODEX_RPC_PAYLOAD,
                        has_required_codex_responses,
                        HOST_RPC_TIMEOUT,
                        MAX_CLI_OUTPUT_BYTES,
                    )
                    .await?
            }
            Some(container) => {
                let docker_bin = self.resolve_docker_path()?;
                self.runner
                    .run_with_stdin_until(
                        &docker_bin,
                        &["exec", "-i", container, "codex", "app-server", "--stdio"],
                        CODEX_RPC_PAYLOAD,
                        has_required_codex_responses,
                        DOCKER_RPC_TIMEOUT,
                        MAX_CLI_OUTPUT_BYTES,
                    )
                    .await?
            }
        };

        if out.exit_code != 0 && !has_required_codex_responses(&out.stdout) {
            let msg = if !out.stderr.trim().is_empty() {
                out.stderr.trim().to_string()
            } else if !out.stdout.trim().is_empty() {
                out.stdout.trim().to_string()
            } else {
                format!("codex app-server exited with code {}", out.exit_code)
            };
            return Err(AdapterError::CommandFailed {
                exit_code: out.exit_code,
                message: msg,
            });
        }

        let parsed = parse_codex_rpc_output(&out.stdout)?;
        let cli_version = self.get_or_fetch_version(container_ref).await;

        Ok(VerifiedUsageReport {
            provider_id: CODEX_PROVIDER_ID.to_string(),
            verified_account_id: parsed.verified_account_id,
            email: parsed.email,
            profile_ref: profile_ref.map(str::to_string),
            cli_version,
            collected_at_utc: Utc::now().to_rfc3339(),
            groups: parsed.groups,
        })
    }
}
