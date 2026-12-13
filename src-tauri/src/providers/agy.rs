use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use regex::Regex;
use serde::Deserialize;

use crate::domain::models::{
    BucketReading, ModelGroupReading, ProviderCapabilities, VerifiedUsageReport, WindowKind,
};
use crate::providers::runner::{CommandRunner, MAX_CLI_OUTPUT_BYTES};
use crate::providers::{AdapterError, ProviderAdapter};

const STATUS_TIMEOUT: Duration = Duration::from_secs(5);
const USAGE_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Deserialize)]
struct AgyUsageEnvelope {
    #[serde(default)]
    status: String,
    #[serde(default)]
    num_turns: u64,
    command: Option<AgyCommandPayload>,
}

#[derive(Debug, Deserialize)]
struct AgyCommandPayload {
    #[serde(default)]
    name: String,
    data: Option<AgyUsageData>,
}

#[derive(Debug, Deserialize)]
struct AgyUsageData {
    #[serde(default)]
    groups: Vec<AgyGroup>,
}

#[derive(Debug, Deserialize)]
struct AgyGroup {
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    buckets: Vec<AgyBucket>,
}

#[derive(Debug, Deserialize)]
struct AgyBucket {
    id: String,
    name: String,
    #[serde(default)]
    description: Option<String>,
    window: String,
    remaining_fraction: f64,
    #[serde(default)]
    reset_time: Option<String>,
}

pub struct AgyAdapter<R: CommandRunner> {
    runner: Arc<R>,
    custom_binary_path: RwLock<Option<String>>,
    cached_version: RwLock<Option<String>>,
}

impl<R: CommandRunner> AgyAdapter<R> {
    pub fn new(runner: Arc<R>, custom_binary_path: Option<String>) -> Self {
        Self {
            runner,
            custom_binary_path: RwLock::new(custom_binary_path),
            cached_version: RwLock::new(None),
        }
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
            let local_bin: PathBuf = home.join(".local").join("bin").join("agy");
            if local_bin.is_file() {
                return Ok(local_bin.to_string_lossy().to_string());
            }
        }

        Ok("agy".to_string())
    }

    async fn read_login_status_email(&self, binary: &str) -> Result<String, AdapterError> {
        let output = self
            .runner
            .run(binary, &["login", "--status"], STATUS_TIMEOUT, MAX_CLI_OUTPUT_BYTES)
            .await?;

        if output.exit_code != 0 {
            let combined = format!("{} {}", output.stdout, output.stderr).to_lowercase();
            if combined.contains("not signed in")
                || combined.contains("logged out")
                || output.exit_code == 1
            {
                return Err(AdapterError::SignedOut);
            }
            return Err(AdapterError::CommandFailed {
                exit_code: output.exit_code,
                message: first_non_empty(&output.stderr, &output.stdout),
            });
        }

        parse_login_status_email(&output.stdout).ok_or_else(|| {
            AdapterError::ParseError(format!(
                "Could not parse signed-in email from `agy login --status`: {}",
                output.stdout.trim()
            ))
        })
    }

    async fn get_or_fetch_version(&self, binary: &str) -> Option<String> {
        if let Ok(guard) = self.cached_version.read() {
            if guard.is_some() {
                return guard.clone();
            }
        }
        let ver = match self
            .runner
            .run(binary, &["--version"], STATUS_TIMEOUT, MAX_CLI_OUTPUT_BYTES)
            .await
        {
            Ok(out) if out.exit_code == 0 => parse_version(&out.stdout),
            _ => None,
        };
        if let Some(ref v) = ver {
            if let Ok(mut guard) = self.cached_version.write() {
                *guard = Some(v.clone());
            }
        }
        ver
    }
}

pub fn validate_binary_path(path: &str) -> Result<(), AdapterError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(AdapterError::InvalidBinaryPath("Path is empty".to_string()));
    }
    let forbidden = ['\n', '\r', '\0', ';', '|', '&', '`', '$'];
    if trimmed.chars().any(|c| forbidden.contains(&c)) {
        return Err(AdapterError::InvalidBinaryPath(
            "Binary path contains forbidden shell characters".to_string(),
        ));
    }
    Ok(())
}

pub fn parse_login_status_email(stdout: &str) -> Option<String> {
    // Expected format: "Signed in as user@example.com (Google OAuth)."
    let re = Regex::new(r"(?i)signed in as\s+([^\s()]+)").ok()?;
    let caps = re.captures(stdout)?;
    let raw = caps.get(1)?.as_str().trim_end_matches('.');
    if raw.is_empty() {
        None
    } else {
        Some(raw.to_lowercase())
    }
}

pub fn parse_version(stdout: &str) -> Option<String> {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Extract semantic version if prefixed (e.g. "agy 1.5.30" or "1.5.30")
    let re = Regex::new(r"(\d+\.\d+\.\d+[^\s]*)").ok()?;
    if let Some(caps) = re.captures(trimmed) {
        Some(caps.get(1)?.as_str().to_string())
    } else {
        Some(trimmed.to_string())
    }
}

pub fn parse_usage_json(stdout: &str) -> Result<Vec<ModelGroupReading>, AdapterError> {
    let envelope: AgyUsageEnvelope = serde_json::from_str(stdout)
        .map_err(|e| AdapterError::ParseError(format!("Invalid JSON from agy usage: {e}")))?;

    if envelope.status != "SUCCESS" {
        return Err(AdapterError::ParseError(format!(
            "Unexpected agy usage status: '{}'",
            envelope.status
        )));
    }

    if envelope.num_turns != 0 {
        return Err(AdapterError::ParseError(format!(
            "Safety violation: expected num_turns == 0, got {}",
            envelope.num_turns
        )));
    }

    let cmd = envelope
        .command
        .ok_or_else(|| AdapterError::ParseError("Missing `command` field".to_string()))?;
    if cmd.name != "usage" {
        return Err(AdapterError::ParseError(format!(
            "Unexpected command name '{}', expected 'usage'",
            cmd.name
        )));
    }

    let data = cmd
        .data
        .ok_or_else(|| AdapterError::ParseError("Missing `command.data` field".to_string()))?;

    let mut groups = Vec::with_capacity(data.groups.len());
    for g in data.groups {
        let mut buckets = Vec::with_capacity(g.buckets.len());
        for b in g.buckets {
            let window_kind = match b.window.to_lowercase().as_str() {
                "5h" | "five_hour" | "5_hour" => WindowKind::FiveHour,
                "weekly" | "7d" | "7_day" => WindowKind::Weekly,
                other => WindowKind::Other(other.to_string()),
            };
            let clamped_fraction = b.remaining_fraction.clamp(0.0, 1.0);
            let reset_time_utc = b.reset_time.and_then(|ts| {
                let t = ts.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                }
            });
            buckets.push(BucketReading {
                bucket_id: b.id,
                bucket_name: b.name,
                window_kind,
                remaining_fraction: clamped_fraction,
                reset_time_utc,
                reset_time_is_estimated: false,
                description: b.description,
            });
        }
        groups.push(ModelGroupReading {
            group_id: slugify(&g.name),
            group_name: g.name,
            group_description: g.description,
            buckets,
        });
    }

    Ok(groups)
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

fn first_non_empty(a: &str, b: &str) -> String {
    let ta = a.trim();
    if !ta.is_empty() {
        return ta.to_string();
    }
    let tb = b.trim();
    if !tb.is_empty() {
        return tb.to_string();
    }
    "Unknown CLI error".to_string()
}

#[async_trait]
impl<R: CommandRunner + 'static> ProviderAdapter for AgyAdapter<R> {
    fn provider_id(&self) -> &str {
        "agy"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            provider_id: "agy".to_string(),
            display_name: "Antigravity CLI (agy)".to_string(),
            supports_native_profiles: false,
            supports_background_multi_account: false,
            limitation_note: Some(
                "Antigravity CLI (agy 1.5.x) stores one active session in macOS Keychain with no profile flags. Quota Monitor live-polls the currently signed-in account and retains last verified snapshots with live local countdowns for inactive accounts."
                    .to_string(),
            ),
        }
    }

    async fn check_available(&self) -> Result<String, AdapterError> {
        let binary = self.resolve_binary_path()?;
        let out = self
            .runner
            .run(&binary, &["--version"], STATUS_TIMEOUT, MAX_CLI_OUTPUT_BYTES)
            .await?;
        if out.exit_code != 0 {
            return Err(AdapterError::CommandFailed {
                exit_code: out.exit_code,
                message: first_non_empty(&out.stderr, &out.stdout),
            });
        }
        let version = parse_version(&out.stdout)
            .ok_or_else(|| AdapterError::ParseError("Empty --version output".to_string()))?;
        if let Ok(mut guard) = self.cached_version.write() {
            *guard = Some(version.clone());
        }
        Ok(version)
    }

    async fn poll_active(
        &self,
        _profile_ref: Option<&str>,
    ) -> Result<VerifiedUsageReport, AdapterError> {
        let binary = self.resolve_binary_path()?;

        // Step 1: Bracketed identity check BEFORE usage poll
        let email_before = self.read_login_status_email(&binary).await?;

        // Step 2: Read-only quota query (zero AI turns, zero tokens)
        let usage_out = self
            .runner
            .run(&binary, &["usage", "--json"], USAGE_TIMEOUT, MAX_CLI_OUTPUT_BYTES)
            .await?;
        if usage_out.exit_code != 0 {
            let msg = first_non_empty(&usage_out.stderr, &usage_out.stdout);
            if msg.to_lowercase().contains("not signed in") {
                return Err(AdapterError::SignedOut);
            }
            return Err(AdapterError::CommandFailed {
                exit_code: usage_out.exit_code,
                message: msg,
            });
        }
        let groups = parse_usage_json(&usage_out.stdout)?;

        // Step 3: Bracketed identity check AFTER usage poll
        let email_after = self.read_login_status_email(&binary).await?;
        if email_before != email_after {
            return Err(AdapterError::IdentityMismatch {
                before: email_before,
                after: email_after,
            });
        }

        let cli_version = self.get_or_fetch_version(&binary).await;

        Ok(VerifiedUsageReport {
            provider_id: "agy".to_string(),
            verified_account_id: email_before.clone(),
            email: Some(email_before),
            profile_ref: None,
            cli_version,
            collected_at_utc: Utc::now().to_rfc3339(),
            groups,
        })
    }
}
