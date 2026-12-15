use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use regex::Regex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tokio::time::timeout;
use uuid::Uuid;

use crate::domain::models::{CODEX_PROVIDER_ID, DEFAULT_PROVIDER_ID};
use crate::providers::agy::{parse_login_status_email, validate_binary_path};
use crate::providers::codex::{
    has_required_codex_responses, parse_codex_rpc_output, CODEX_RPC_PAYLOAD,
};
use crate::providers::runner::{CommandRunner, TokioCommandRunner, MAX_CLI_OUTPUT_BYTES};

pub const BASE_IMAGE_NAME: &str = "quota-monitor-agy:latest";
pub const CODEX_BASE_IMAGE_NAME: &str = "quota-monitor-codex:latest";
pub const DOCKER_PROFILE_PREFIX: &str = "docker:";
pub const DOCKERFILE_AGY: &str = include_str!("../../docker/Dockerfile.agy");
pub const DOCKERFILE_CODEX: &str = include_str!("../../docker/Dockerfile.codex");

const DOCKER_QUICK_TIMEOUT: Duration = Duration::from_secs(10);
const DOCKER_BUILD_TIMEOUT: Duration = Duration::from_secs(300);
const LOGIN_URL_TIMEOUT: Duration = Duration::from_secs(15);
const LOGIN_COMPLETE_TIMEOUT: Duration = Duration::from_secs(25);
const CODEX_DEVICE_WAIT_TIMEOUT: Duration = Duration::from_secs(300);
const LOGIN_LOG_CAP_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DockerStatus {
    pub available: bool,
    pub image_ready: bool,
    pub codex_image_ready: bool,
    pub runtime_info: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StartedContainerLogin {
    pub session_id: String,
    pub provider_id: String,
    pub container_name: String,
    pub auth_url: String,
    pub device_code: Option<String>,
    pub is_relogin: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedContainerLogin {
    pub provider_id: String,
    pub container_name: String,
    pub profile_ref: String,
    pub email: String,
    pub existing_account_id: Option<String>,
}

/// Strictly validates container names against `^qm-(agy|codex)-[a-z0-9]{6,24}$`.
pub fn validate_container_name(name: &str) -> Result<(), String> {
    let re = Regex::new(r"^qm-(agy|codex)-[a-z0-9]{6,24}$").expect("valid regex");
    if re.is_match(name) {
        Ok(())
    } else {
        Err(format!("Invalid managed container name: '{name}'"))
    }
}

pub fn container_name_from_profile_ref(profile_ref: &str) -> Result<String, String> {
    let raw = profile_ref
        .strip_prefix(DOCKER_PROFILE_PREFIX)
        .ok_or_else(|| format!("Profile ref is not a Docker container: '{profile_ref}'"))?;
    validate_container_name(raw)?;
    Ok(raw.to_string())
}

pub fn volume_name_from_container(container_name: &str) -> Result<String, String> {
    validate_container_name(container_name)?;
    if let Some(suffix) = container_name.strip_prefix("qm-agy-") {
        return Ok(format!("qm-agy-vol-{suffix}"));
    }
    if let Some(suffix) = container_name.strip_prefix("qm-codex-") {
        return Ok(format!("qm-codex-vol-{suffix}"));
    }
    Err(format!("Invalid container prefix: '{container_name}'"))
}

/// Extracts the Google OAuth URL from `agy login --no-browser` output.
pub fn extract_google_oauth_url(text: &str) -> Option<String> {
    let re = Regex::new(r#"https://accounts\.google\.com/o/oauth2/auth[^\s"'<>]+"#).ok()?;
    re.find(text).map(|m| m.as_str().to_string())
}

/// Extracts the verification URL and one-time device code from `codex login --device-auth` output.
pub fn extract_codex_device_auth(text: &str) -> Option<(String, String)> {
    // Strip ANSI escape codes first
    let ansi_re = Regex::new(r"\x1b\[[0-9;]*[a-zA-Z]").ok()?;
    let clean = ansi_re.replace_all(text, "");

    let url_re = Regex::new(r#"https://(?:auth\.openai\.com|chatgpt\.com)[^\s"'<>]+"#).ok()?;
    let url = url_re
        .find(&clean)?
        .as_str()
        .trim_end_matches(['.', ',', ')'])
        .to_string();

    // Matches codes like ABCD-1234 or ABCD-EFGH
    let code_re = Regex::new(r"\b([A-Z0-9]{4,5}-[A-Z0-9]{4,5})\b").ok()?;
    let code = code_re
        .captures(&clean)?
        .get(1)?
        .as_str()
        .to_string();

    Some((url, code))
}

/// Extracts an untruncated Google/Antigravity account verification URL from login error output,
/// ignoring the initial `https://accounts.google.com/o/oauth2/auth` sign-in URL.
pub fn extract_verification_url(text: &str) -> Option<String> {
    let ansi_re = Regex::new(r"\x1b\[[0-9;]*[a-zA-Z]").ok()?;
    let clean = ansi_re.replace_all(text, "");
    let url_re = Regex::new(
        r#"https://(?:accounts\.google\.com|myaccount\.google\.com|antigravity\.google)[^\s"'<>)]+"#,
    )
    .ok()?;

    for m in url_re.find_iter(&clean) {
        let candidate = m
            .as_str()
            .trim_end_matches(['.', ',', ')', '"', '\'', ';']);
        if candidate.starts_with("https://accounts.google.com/o/oauth2/auth") {
            continue;
        }
        if !candidate.is_empty() {
            return Some(candidate.to_string());
        }
    }
    None
}

/// Strictly validates that an external URL opened from the app is an allowed OAuth / verification URL.
pub fn validate_oauth_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let allowed = trimmed.starts_with("https://accounts.google.com/")
        || trimmed.starts_with("https://myaccount.google.com/")
        || trimmed.starts_with("https://antigravity.google/")
        || trimmed.starts_with("https://auth.openai.com/")
        || trimmed.starts_with("https://chatgpt.com/");
    if !allowed {
        return Err(
            "Only Google, Antigravity, or OpenAI sign-in/verification HTTPS URLs may be opened"
                .to_string(),
        );
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("URL contains invalid characters".to_string());
    }
    Ok(())
}

/// Sanitizes CLI stdout/stderr from a failed container login so the user sees the real
/// human-readable error and exit code while redacting secrets/tokens inline (without
/// dropping lines that contain normal URLs or filesystem paths).
/// If a Google/Antigravity verification URL is present, appends `\nVERIFY_URL:<full_url>` untruncated.
pub fn sanitize_login_error(stdout: &str, stderr: &str, exit_code: Option<i32>) -> String {
    let ansi_re = Regex::new(r"\x1b\[[0-9;]*[a-zA-Z]").expect("valid ansi regex");
    let jwt_re = Regex::new(r"eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}(?:\.[A-Za-z0-9_-]+)?")
        .expect("valid jwt regex");
    let kv_secret_re =
        Regex::new(r#"(?i)\b(access_token|refresh_token|id_token|client_secret|code)=[^\s&"'`)]+"#)
            .expect("valid kv secret regex");
    let bearer_re = Regex::new(r"(?i)\b(Bearer)\s+[^\s]+").expect("valid bearer regex");
    let google_token_re = Regex::new(r"\bya29\.[A-Za-z0-9_\-]+").expect("valid google token regex");

    // Extract any full verification URL BEFORE redacting/truncating error text
    let verify_url = extract_verification_url(stderr)
        .or_else(|| extract_verification_url(stdout))
        .filter(|u| validate_oauth_url(u).is_ok());

    let mut clean_lines: Vec<String> = Vec::new();
    // Prefer stderr lines first, then stdout lines
    for source in [stderr, stdout] {
        let stripped = ansi_re.replace_all(source, "");
        for raw_line in stripped.lines() {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let lower = trimmed.to_lowercase();
            // Skip boilerplate instruction/welcome lines that are not error details
            if lower.starts_with("open this url")
                || lower.starts_with("paste the authorization code")
                || lower.starts_with("welcome to codex")
                || lower.starts_with("continue only if you started")
                || lower.starts_with("authorization:")
            {
                continue;
            }

            // Strip the extracted verification URL from the prose line so it reads cleanly
            let without_verify = if let Some(ref vurl) = verify_url {
                let parens = format!("({vurl})");
                trimmed
                    .replace(&parens, "")
                    .replace(vurl.as_str(), "")
                    .trim()
                    .to_string()
            } else {
                trimmed.to_string()
            };

            // Redact sensitive tokens/codes inline rather than dropping the entire line
            let redacted = jwt_re.replace_all(&without_verify, "[redacted]");
            let redacted = kv_secret_re.replace_all(&redacted, "$1=[redacted]");
            let redacted = bearer_re.replace_all(&redacted, "$1 [redacted]");
            let redacted = google_token_re.replace_all(&redacted, "[redacted]");
            let line = redacted.trim().to_string();

            if line.is_empty() || line == "[redacted]" {
                continue;
            }
            if !clean_lines.iter().any(|existing| existing == &line) {
                clean_lines.push(line);
            }
        }
    }

    let detail = if clean_lines.is_empty() {
        None
    } else {
        // Keep up to the first 2 concise lines (capped at 280 chars)
        let joined = clean_lines
            .iter()
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .join(" — ");
        let truncated = if joined.chars().count() > 280 {
            let mut s: String = joined.chars().take(279).collect();
            s.push('…');
            s
        } else {
            joined
        };
        Some(truncated)
    };

    let mut msg = match (exit_code, detail) {
        (Some(code), Some(d)) => format!("Sign-in failed (exit {code}): {d}"),
        (None, Some(d)) => format!("Sign-in failed: {d}"),
        (Some(code), None) => format!(
            "Sign-in failed (exit {code}; stdout {}B, stderr {}B). Please try again.",
            stdout.len(),
            stderr.len()
        ),
        (None, None) => format!(
            "Sign-in did not succeed inside the isolated container (stdout {}B, stderr {}B). Please try again.",
            stdout.len(),
            stderr.len()
        ),
    };

    let lower_all = format!("{stderr}\n{stdout}").to_lowercase();
    let is_codex_device_disabled = lower_all.contains("device")
        && (lower_all.contains("not enabled")
            || lower_all.contains("disabled")
            || lower_all.contains("unauthorized")
            || lower_all.contains("forbidden")
            || lower_all.contains("not allowed"));
    if is_codex_device_disabled {
        msg.push_str(" (Check ChatGPT Settings -> Security -> Device code auth for Codex)");
    }

    if let Some(vurl) = verify_url {
        msg.push_str("\nVERIFY_URL:");
        msg.push_str(&vurl);
    }

    msg
}

async fn read_stream_capped<R: tokio::io::AsyncRead + Unpin>(
    mut reader: R,
    max_bytes: usize,
) -> String {
    let mut out = Vec::new();
    let mut buf = [0u8; 2048];
    loop {
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let remaining = max_bytes.saturating_sub(out.len());
                if remaining > 0 {
                    out.extend_from_slice(&buf[..n.min(remaining)]);
                }
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn resolve_docker_binary(custom_path: Option<&str>) -> Result<String, String> {
    if let Some(custom) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        validate_binary_path(custom).map_err(|e| e.to_string())?;
        return Ok(custom.to_string());
    }

    for candidate in ["/opt/homebrew/bin/docker", "/usr/local/bin/docker"] {
        if Path::new(candidate).is_file() {
            return Ok(candidate.to_string());
        }
    }

    Ok("docker".to_string())
}

fn image_spec_for_provider(provider_id: &str) -> Result<(&'static str, &'static str, &'static str), String> {
    match provider_id {
        DEFAULT_PROVIDER_ID => Ok((BASE_IMAGE_NAME, DOCKERFILE_AGY, "/root/.gemini")),
        CODEX_PROVIDER_ID => Ok((CODEX_BASE_IMAGE_NAME, DOCKERFILE_CODEX, "/var/lib/codex")),
        other => Err(format!("Unsupported Docker provider: '{other}'")),
    }
}

pub async fn check_docker_status(docker_bin: &str) -> DockerStatus {
    let runner = TokioCommandRunner;
    let info_res = runner
        .run(
            docker_bin,
            &["info", "--format", "{{.ServerVersion}} ({{.Architecture}})"],
            DOCKER_QUICK_TIMEOUT,
            MAX_CLI_OUTPUT_BYTES,
        )
        .await;

    match info_res {
        Ok(out) if out.exit_code == 0 => {
            let runtime_info = {
                let s = out.stdout.trim();
                if s.is_empty() {
                    None
                } else {
                    Some(s.to_string())
                }
            };
            let agy_ready = matches!(
                runner
                    .run(
                        docker_bin,
                        &["image", "inspect", BASE_IMAGE_NAME],
                        DOCKER_QUICK_TIMEOUT,
                        MAX_CLI_OUTPUT_BYTES,
                    )
                    .await,
                Ok(o) if o.exit_code == 0
            );
            let codex_ready = matches!(
                runner
                    .run(
                        docker_bin,
                        &["image", "inspect", CODEX_BASE_IMAGE_NAME],
                        DOCKER_QUICK_TIMEOUT,
                        MAX_CLI_OUTPUT_BYTES,
                    )
                    .await,
                Ok(o) if o.exit_code == 0
            );
            DockerStatus {
                available: true,
                image_ready: agy_ready,
                codex_image_ready: codex_ready,
                runtime_info,
                error: None,
            }
        }
        Ok(out) => {
            let msg = if !out.stderr.trim().is_empty() {
                out.stderr.trim().to_string()
            } else {
                format!("docker info exited with code {}", out.exit_code)
            };
            DockerStatus {
                available: false,
                image_ready: false,
                codex_image_ready: false,
                runtime_info: None,
                error: Some(msg),
            }
        }
        Err(e) => DockerStatus {
            available: false,
            image_ready: false,
            codex_image_ready: false,
            runtime_info: None,
            error: Some(e.to_string()),
        },
    }
}

pub async fn ensure_base_image_for_provider(
    docker_bin: &str,
    provider_id: &str,
) -> Result<(), String> {
    let (image_name, dockerfile_src, _) = image_spec_for_provider(provider_id)?;
    let runner = TokioCommandRunner;

    if let Ok(out) = runner
        .run(
            docker_bin,
            &["image", "inspect", image_name],
            DOCKER_QUICK_TIMEOUT,
            MAX_CLI_OUTPUT_BYTES,
        )
        .await
    {
        if out.exit_code == 0 {
            return Ok(());
        }
    }

    let ubuntu_cached = matches!(
        runner
            .run(
                docker_bin,
                &["image", "inspect", "ubuntu:24.04"],
                DOCKER_QUICK_TIMEOUT,
                MAX_CLI_OUTPUT_BYTES,
            )
            .await,
        Ok(o) if o.exit_code == 0
    );

    let build_dir =
        std::env::temp_dir().join(format!("qm-docker-build-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&build_dir)
        .map_err(|e| format!("Failed to create temporary Docker build directory: {e}"))?;
    let dockerfile_path = build_dir.join("Dockerfile");
    std::fs::write(&dockerfile_path, dockerfile_src)
        .map_err(|e| format!("Failed to write Dockerfile: {e}"))?;

    let build_dir_str = build_dir.to_string_lossy().to_string();
    let args: Vec<&str> = if ubuntu_cached {
        vec!["build", "--pull=false", "-t", image_name, &build_dir_str]
    } else {
        vec!["build", "-t", image_name, &build_dir_str]
    };

    let res = runner
        .run(docker_bin, &args, DOCKER_BUILD_TIMEOUT, 2 * 1024 * 1024)
        .await;

    let _ = std::fs::remove_dir_all(&build_dir);

    match res {
        Ok(out) if out.exit_code == 0 => Ok(()),
        Ok(out) => Err(format!(
            "Failed to build base image {}: {}",
            image_name,
            if !out.stderr.trim().is_empty() {
                out.stderr.trim()
            } else {
                out.stdout.trim()
            }
        )),
        Err(e) => Err(format!("Failed to build base image {}: {e}", image_name)),
    }
}

pub async fn ensure_container_started(
    docker_bin: &str,
    container_name: &str,
) -> Result<(), String> {
    validate_container_name(container_name)?;
    let runner = TokioCommandRunner;
    let out = runner
        .run(
            docker_bin,
            &["start", container_name],
            DOCKER_QUICK_TIMEOUT,
            MAX_CLI_OUTPUT_BYTES,
        )
        .await
        .map_err(|e| e.to_string())?;
    if out.exit_code != 0 {
        return Err(format!(
            "docker start {} failed: {}",
            container_name,
            out.stderr.trim()
        ));
    }
    Ok(())
}

pub async fn cleanup_container_and_volume(
    docker_bin: &str,
    container_name: &str,
    volume_name: &str,
) -> Result<(), String> {
    validate_container_name(container_name)?;
    let runner = TokioCommandRunner;
    let _ = runner
        .run(
            docker_bin,
            &["rm", "-f", container_name],
            DOCKER_QUICK_TIMEOUT,
            MAX_CLI_OUTPUT_BYTES,
        )
        .await;
    let _ = runner
        .run(
            docker_bin,
            &["volume", "rm", "-f", volume_name],
            DOCKER_QUICK_TIMEOUT,
            MAX_CLI_OUTPUT_BYTES,
        )
        .await;
    Ok(())
}

pub async fn remove_container_for_profile(
    docker_bin: &str,
    profile_ref: &str,
) -> Result<(), String> {
    let container_name = container_name_from_profile_ref(profile_ref)?;
    let volume_name = volume_name_from_container(&container_name)?;
    cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await
}

struct PendingLogin {
    provider_id: String,
    container_name: String,
    volume_name: String,
    cleanup_on_abort: bool,
    existing_account_id: Option<String>,
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: ChildStdout,
    stderr: Option<ChildStderr>,
}

#[derive(Default)]
pub struct LoginSessionManager {
    sessions: Mutex<HashMap<String, PendingLogin>>,
}

impl LoginSessionManager {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub async fn start_login(
        &self,
        docker_bin: &str,
        provider_id: &str,
    ) -> Result<StartedContainerLogin, String> {
        let (image_name, _, mount_path) = image_spec_for_provider(provider_id)?;
        ensure_base_image_for_provider(docker_bin, provider_id).await?;

        let short_id = &Uuid::new_v4().simple().to_string()[..10];
        let container_name = format!("qm-{provider_id}-{short_id}");
        let volume_name = format!("qm-{provider_id}-vol-{short_id}");
        validate_container_name(&container_name)?;

        let mount_arg = format!("{volume_name}:{mount_path}");
        let runner = TokioCommandRunner;
        let run_out = runner
            .run(
                docker_bin,
                &[
                    "run",
                    "-d",
                    "--name",
                    &container_name,
                    "--restart",
                    "unless-stopped",
                    "--memory",
                    "768m",
                    "-v",
                    &mount_arg,
                    "-l",
                    "quota-monitor.managed=true",
                    image_name,
                ],
                Duration::from_secs(20),
                MAX_CLI_OUTPUT_BYTES,
            )
            .await
            .map_err(|e| format!("Failed to start isolated container: {e}"))?;

        if run_out.exit_code != 0 {
            let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
            return Err(format!(
                "Failed to create isolated container: {}",
                run_out.stderr.trim()
            ));
        }

        self.spawn_login_in_container(
            docker_bin,
            provider_id,
            container_name,
            volume_name,
            true,
            None,
        )
        .await
    }

    /// Re-authenticates inside an existing container without deleting the container/volume on cancel or error.
    pub async fn start_relogin(
        &self,
        docker_bin: &str,
        provider_id: &str,
        profile_ref: &str,
        existing_account_id: String,
    ) -> Result<StartedContainerLogin, String> {
        let _ = image_spec_for_provider(provider_id)?;
        let container_name = container_name_from_profile_ref(profile_ref)?;
        let volume_name = volume_name_from_container(&container_name)?;

        // Ensure container is running before exec
        let _ = ensure_container_started(docker_bin, &container_name).await;

        self.spawn_login_in_container(
            docker_bin,
            provider_id,
            container_name,
            volume_name,
            false,
            Some(existing_account_id),
        )
        .await
    }

    async fn spawn_login_in_container(
        &self,
        docker_bin: &str,
        provider_id: &str,
        container_name: String,
        volume_name: String,
        cleanup_on_abort: bool,
        existing_account_id: Option<String>,
    ) -> Result<StartedContainerLogin, String> {
        let mut cmd = Command::new(docker_bin);
        if provider_id == CODEX_PROVIDER_ID {
            cmd.args(["exec", &container_name, "codex", "login", "--device-auth"])
                .stdin(Stdio::null());
        } else {
            cmd.args(["exec", "-i", &container_name, "agy", "login", "--no-browser"])
                .stdin(Stdio::piped());
        }

        let mut child = match cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                if cleanup_on_abort {
                    let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name)
                        .await;
                }
                return Err(format!(
                    "Failed to launch {provider_id} login inside container: {e}"
                ));
            }
        };

        let stdin = child.stdin.take();
        let stderr = child.stderr.take();
        let mut stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                let _ = child.kill().await;
                if cleanup_on_abort {
                    let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name)
                        .await;
                }
                return Err("Failed to open stdout for login".to_string());
            }
        };

        let read_res = timeout(LOGIN_URL_TIMEOUT, async {
            let mut acc = String::new();
            let mut buf = [0u8; 2048];
            loop {
                let n = stdout
                    .read(&mut buf)
                    .await
                    .map_err(|e| format!("Failed reading login output: {e}"))?;
                if n == 0 {
                    return Err(format!(
                        "{provider_id} login exited before printing sign-in instructions"
                    ));
                }
                acc.push_str(&String::from_utf8_lossy(&buf[..n]));
                if provider_id == CODEX_PROVIDER_ID {
                    if let Some((url, code)) = extract_codex_device_auth(&acc) {
                        return Ok((url, Some(code)));
                    }
                } else if let Some(url) = extract_google_oauth_url(&acc) {
                    return Ok((url, None));
                }
                if acc.len() > 64 * 1024 {
                    return Err("Login output exceeded buffer without sign-in URL".to_string());
                }
            }
        })
        .await;

        let (auth_url, device_code) = match read_res {
            Ok(Ok(pair)) => pair,
            Ok(Err(msg)) => {
                let _ = child.kill().await;
                if cleanup_on_abort {
                    let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name)
                        .await;
                }
                return Err(msg);
            }
            Err(_) => {
                let _ = child.kill().await;
                if cleanup_on_abort {
                    let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name)
                        .await;
                }
                return Err(format!(
                    "Timed out waiting for sign-in URL from {provider_id} login"
                ));
            }
        };

        let session_id = Uuid::new_v4().to_string();
        let is_relogin = existing_account_id.is_some();
        let pending = PendingLogin {
            provider_id: provider_id.to_string(),
            container_name: container_name.clone(),
            volume_name,
            cleanup_on_abort,
            existing_account_id,
            child,
            stdin,
            stdout,
            stderr,
        };
        self.sessions.lock().await.insert(session_id.clone(), pending);

        Ok(StartedContainerLogin {
            session_id,
            provider_id: provider_id.to_string(),
            container_name,
            auth_url,
            device_code,
            is_relogin,
        })
    }

    pub async fn complete_login(
        &self,
        docker_bin: &str,
        session_id: &str,
        auth_code: Option<&str>,
    ) -> Result<CompletedContainerLogin, String> {
        let pending = self
            .sessions
            .lock()
            .await
            .remove(session_id)
            .ok_or_else(|| "Login session expired or not found. Please start again.".to_string())?;

        let PendingLogin {
            provider_id,
            container_name,
            volume_name,
            cleanup_on_abort,
            existing_account_id,
            mut child,
            stdin,
            stdout,
            stderr,
        } = pending;

        // Keep stdin alive until child.wait() finishes so `docker exec -i` never tears down
        // the attach stream before the CLI inside the container finishes reading the code.
        let mut stdin_keepalive: Option<ChildStdin> = None;

        if provider_id == DEFAULT_PROVIDER_ID {
            let trimmed_code = auth_code.unwrap_or("").trim();
            if trimmed_code.is_empty() {
                let _ = child.kill().await;
                if cleanup_on_abort {
                    let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name)
                        .await;
                }
                return Err("Authorization code or callback URL is required".to_string());
            }
            if trimmed_code.contains('\n') || trimmed_code.contains('\r') {
                let _ = child.kill().await;
                if cleanup_on_abort {
                    let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name)
                        .await;
                }
                return Err("Authorization code must be a single line".to_string());
            }

            let Some(mut stdin_pipe) = stdin else {
                let _ = child.kill().await;
                if cleanup_on_abort {
                    let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name)
                        .await;
                }
                return Err("Login stdin pipe unavailable".to_string());
            };

            // If the user copied a bare URL-encoded Google code (e.g. `4%2F0A...`), decode `%2F` -> `/`
            let normalized_code = if !trimmed_code.starts_with("http://")
                && !trimmed_code.starts_with("https://")
                && (trimmed_code.contains("%2F") || trimmed_code.contains("%2f"))
            {
                trimmed_code.replace("%2F", "/").replace("%2f", "/")
            } else {
                trimmed_code.to_string()
            };

            let payload = format!("{normalized_code}\n");
            let write_res = async {
                stdin_pipe.write_all(payload.as_bytes()).await?;
                stdin_pipe.flush().await?;
                Ok::<(), std::io::Error>(())
            }
            .await;

            if let Err(e) = write_res {
                let _ = child.kill().await;
                if cleanup_on_abort {
                    let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name)
                        .await;
                }
                return Err(format!("Failed sending authorization code to agy: {e}"));
            }
            stdin_keepalive = Some(stdin_pipe);
        }

        let wait_limit = if provider_id == CODEX_PROVIDER_ID {
            CODEX_DEVICE_WAIT_TIMEOUT
        } else {
            LOGIN_COMPLETE_TIMEOUT
        };

        let wait_res = timeout(wait_limit, async {
            let stdout_fut = read_stream_capped(stdout, LOGIN_LOG_CAP_BYTES);
            let stderr_fut = async {
                match stderr {
                    Some(err_pipe) => read_stream_capped(err_pipe, LOGIN_LOG_CAP_BYTES).await,
                    None => String::new(),
                }
            };
            let (out_str, err_str, status_res) =
                tokio::join!(stdout_fut, stderr_fut, child.wait());
            drop(stdin_keepalive);
            status_res.map(|st| (st, out_str, err_str))
        })
        .await;

        let (status, out_str, err_str) = match wait_res {
            Ok(Ok(tuple)) => tuple,
            Ok(Err(e)) => {
                let _ = child.kill().await;
                if cleanup_on_abort {
                    let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name)
                        .await;
                }
                return Err(format!("Failed waiting for login completion: {e}"));
            }
            Err(_) => {
                let _ = child.kill().await;
                if cleanup_on_abort {
                    let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name)
                        .await;
                }
                return Err(
                    "Timed out waiting for sign-in confirmation. Please try again.".to_string(),
                );
            }
        };

        if !status.success() {
            if cleanup_on_abort {
                let _ =
                    cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
            }
            let sanitized = sanitize_login_error(&out_str, &err_str, status.code());
            eprintln!(
                "[quota-monitor] container login failed (provider={}, exit={:?}, stdout={}B, stderr={}B): {}",
                provider_id,
                status.code(),
                out_str.len(),
                err_str.len(),
                sanitized
            );
            return Err(sanitized);
        }

        // Verify signed-in account email
        let runner = TokioCommandRunner;
        let email = if provider_id == CODEX_PROVIDER_ID {
            let rpc_out = runner
                .run_with_stdin_until(
                    docker_bin,
                    &["exec", "-i", &container_name, "codex", "app-server", "--stdio"],
                    CODEX_RPC_PAYLOAD,
                    has_required_codex_responses,
                    Duration::from_secs(15),
                    MAX_CLI_OUTPUT_BYTES,
                )
                .await;
            match rpc_out {
                Ok(out) => parse_codex_rpc_output(&out.stdout)
                    .ok()
                    .map(|p| p.verified_account_id),
                Err(_) => None,
            }
        } else {
            let status_out = runner
                .run(
                    docker_bin,
                    &["exec", &container_name, "agy", "login", "--status"],
                    DOCKER_QUICK_TIMEOUT,
                    MAX_CLI_OUTPUT_BYTES,
                )
                .await;
            match status_out {
                Ok(out) if out.exit_code == 0 => parse_login_status_email(&out.stdout),
                _ => None,
            }
        };

        let Some(email) = email else {
            if cleanup_on_abort {
                let _ =
                    cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
            }
            return Err(format!(
                "Sign-in completed but could not verify the {provider_id} account identity."
            ));
        };

        Ok(CompletedContainerLogin {
            provider_id,
            profile_ref: format!("{DOCKER_PROFILE_PREFIX}{container_name}"),
            container_name,
            email,
            existing_account_id,
        })
    }

    pub async fn cancel_login(&self, docker_bin: &str, session_id: &str) -> Result<(), String> {
        if let Some(mut pending) = self.sessions.lock().await.remove(session_id) {
            let _ = pending.child.kill().await;
            if pending.cleanup_on_abort {
                let _ = cleanup_container_and_volume(
                    docker_bin,
                    &pending.container_name,
                    &pending.volume_name,
                )
                .await;
            }
        }
        Ok(())
    }
}
