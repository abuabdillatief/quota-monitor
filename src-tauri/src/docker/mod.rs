use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use regex::Regex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tokio::time::timeout;
use uuid::Uuid;

use crate::providers::agy::{parse_login_status_email, validate_binary_path};
use crate::providers::runner::{CommandRunner, TokioCommandRunner, MAX_CLI_OUTPUT_BYTES};

pub const BASE_IMAGE_NAME: &str = "quota-monitor-agy:latest";
pub const DOCKER_PROFILE_PREFIX: &str = "docker:";
pub const DOCKERFILE_AGY: &str = include_str!("../../docker/Dockerfile.agy");

const DOCKER_QUICK_TIMEOUT: Duration = Duration::from_secs(10);
const DOCKER_BUILD_TIMEOUT: Duration = Duration::from_secs(300);
const LOGIN_URL_TIMEOUT: Duration = Duration::from_secs(15);
const LOGIN_COMPLETE_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DockerStatus {
    pub available: bool,
    pub image_ready: bool,
    pub runtime_info: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StartedContainerLogin {
    pub session_id: String,
    pub container_name: String,
    pub auth_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedContainerLogin {
    pub container_name: String,
    pub profile_ref: String,
    pub email: String,
}

/// Strictly validates container names against `^qm-agy-[a-z0-9]{6,24}$`.
pub fn validate_container_name(name: &str) -> Result<(), String> {
    let re = Regex::new(r"^qm-agy-[a-z0-9]{6,24}$").expect("valid regex");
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
    let suffix = container_name
        .strip_prefix("qm-agy-")
        .ok_or_else(|| format!("Invalid container prefix: '{container_name}'"))?;
    Ok(format!("qm-agy-vol-{suffix}"))
}

/// Extracts the Google OAuth URL from `agy login --no-browser` output.
pub fn extract_google_oauth_url(text: &str) -> Option<String> {
    let re = Regex::new(r#"https://accounts\.google\.com/o/oauth2/auth[^\s"'<>]+"#).ok()?;
    re.find(text).map(|m| m.as_str().to_string())
}

/// Strictly validates that an external URL opened from the app is a Google OAuth URL.
pub fn validate_oauth_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://accounts.google.com/") {
        return Err("Only https://accounts.google.com/ URLs may be opened".to_string());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("URL contains invalid characters".to_string());
    }
    Ok(())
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
            let img_res = runner
                .run(
                    docker_bin,
                    &["image", "inspect", BASE_IMAGE_NAME],
                    DOCKER_QUICK_TIMEOUT,
                    MAX_CLI_OUTPUT_BYTES,
                )
                .await;
            let image_ready = matches!(img_res, Ok(o) if o.exit_code == 0);
            DockerStatus {
                available: true,
                image_ready,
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
                runtime_info: None,
                error: Some(msg),
            }
        }
        Err(e) => DockerStatus {
            available: false,
            image_ready: false,
            runtime_info: None,
            error: Some(e.to_string()),
        },
    }
}

pub async fn ensure_base_image(docker_bin: &str) -> Result<(), String> {
    let runner = TokioCommandRunner;

    // Fast path: image already built locally
    if let Ok(out) = runner
        .run(
            docker_bin,
            &["image", "inspect", BASE_IMAGE_NAME],
            DOCKER_QUICK_TIMEOUT,
            MAX_CLI_OUTPUT_BYTES,
        )
        .await
    {
        if out.exit_code == 0 {
            return Ok(());
        }
    }

    // Check if ubuntu:24.04 is already cached locally so we can pass --pull=false
    // (avoids macOS keychain credential helper issues in non-interactive shells)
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

    let build_dir = std::env::temp_dir().join(format!("qm-docker-build-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&build_dir)
        .map_err(|e| format!("Failed to create temporary Docker build directory: {e}"))?;
    let dockerfile_path = build_dir.join("Dockerfile");
    std::fs::write(&dockerfile_path, DOCKERFILE_AGY)
        .map_err(|e| format!("Failed to write Dockerfile: {e}"))?;

    let build_dir_str = build_dir.to_string_lossy().to_string();
    let args: Vec<&str> = if ubuntu_cached {
        vec!["build", "--pull=false", "-t", BASE_IMAGE_NAME, &build_dir_str]
    } else {
        vec!["build", "-t", BASE_IMAGE_NAME, &build_dir_str]
    };

    let res = runner
        .run(docker_bin, &args, DOCKER_BUILD_TIMEOUT, 2 * 1024 * 1024)
        .await;

    let _ = std::fs::remove_dir_all(&build_dir);

    match res {
        Ok(out) if out.exit_code == 0 => Ok(()),
        Ok(out) => Err(format!(
            "Failed to build base image {}: {}",
            BASE_IMAGE_NAME,
            if !out.stderr.trim().is_empty() {
                out.stderr.trim()
            } else {
                out.stdout.trim()
            }
        )),
        Err(e) => Err(format!("Failed to build base image {}: {e}", BASE_IMAGE_NAME)),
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
    container_name: String,
    volume_name: String,
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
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

    pub async fn start_login(&self, docker_bin: &str) -> Result<StartedContainerLogin, String> {
        ensure_base_image(docker_bin).await?;

        let short_id = &Uuid::new_v4().simple().to_string()[..10];
        let container_name = format!("qm-agy-{short_id}");
        let volume_name = format!("qm-agy-vol-{short_id}");
        validate_container_name(&container_name)?;

        let mount_arg = format!("{volume_name}:/root/.gemini");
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
                    "256m",
                    "-v",
                    &mount_arg,
                    "-l",
                    "quota-monitor.managed=true",
                    BASE_IMAGE_NAME,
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

        // Security: invoke docker directly (no shell), pipe stdin/stdout for `agy login --no-browser`
        let mut child = match Command::new(docker_bin)
            .args(["exec", "-i", &container_name, "agy", "login", "--no-browser"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                let _ =
                    cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
                return Err(format!("Failed to launch agy login inside container: {e}"));
            }
        };

        let stdin = match child.stdin.take() {
            Some(s) => s,
            None => {
                let _ = child.kill().await;
                let _ =
                    cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
                return Err("Failed to open stdin for agy login".to_string());
            }
        };
        let mut stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                let _ = child.kill().await;
                let _ =
                    cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
                return Err("Failed to open stdout for agy login".to_string());
            }
        };

        // Read stdout chunks until the Google OAuth URL appears (15s timeout)
        let read_url_res = timeout(LOGIN_URL_TIMEOUT, async {
            let mut acc = String::new();
            let mut buf = [0u8; 2048];
            loop {
                let n = stdout
                    .read(&mut buf)
                    .await
                    .map_err(|e| format!("Failed reading agy login output: {e}"))?;
                if n == 0 {
                    return Err("agy login exited before printing sign-in URL".to_string());
                }
                acc.push_str(&String::from_utf8_lossy(&buf[..n]));
                if let Some(url) = extract_google_oauth_url(&acc) {
                    return Ok(url);
                }
                if acc.len() > 64 * 1024 {
                    return Err("agy login output exceeded buffer without OAuth URL".to_string());
                }
            }
        })
        .await;

        let auth_url = match read_url_res {
            Ok(Ok(url)) => url,
            Ok(Err(msg)) => {
                let _ = child.kill().await;
                let _ =
                    cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
                return Err(msg);
            }
            Err(_) => {
                let _ = child.kill().await;
                let _ =
                    cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
                return Err("Timed out waiting for Google sign-in URL from agy".to_string());
            }
        };

        let session_id = Uuid::new_v4().to_string();
        let pending = PendingLogin {
            container_name: container_name.clone(),
            volume_name,
            child,
            stdin,
            stdout,
        };
        self.sessions.lock().await.insert(session_id.clone(), pending);

        Ok(StartedContainerLogin {
            session_id,
            container_name,
            auth_url,
        })
    }

    pub async fn complete_login(
        &self,
        docker_bin: &str,
        session_id: &str,
        auth_code: &str,
    ) -> Result<CompletedContainerLogin, String> {
        let trimmed_code = auth_code.trim();
        if trimmed_code.is_empty() {
            return Err("Authorization code or callback URL is required".to_string());
        }
        if trimmed_code.contains('\n') || trimmed_code.contains('\r') {
            return Err("Authorization code must be a single line".to_string());
        }

        let pending = self
            .sessions
            .lock()
            .await
            .remove(session_id)
            .ok_or_else(|| "Login session expired or not found. Please start again.".to_string())?;

        let PendingLogin {
            container_name,
            volume_name,
            mut child,
            mut stdin,
            mut stdout,
        } = pending;

        // Pipe the authorization code directly to stdin in memory and drop immediately (never logged/stored).
        let payload = format!("{trimmed_code}\n");
        let write_res = async {
            stdin.write_all(payload.as_bytes()).await?;
            stdin.flush().await?;
            drop(stdin);
            Ok::<(), std::io::Error>(())
        }
        .await;

        if let Err(e) = write_res {
            let _ = child.kill().await;
            let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
            return Err(format!("Failed sending authorization code to agy: {e}"));
        }

        // Wait for `agy login --no-browser` to complete
        let wait_res = timeout(LOGIN_COMPLETE_TIMEOUT, async {
            let mut drain_buf = Vec::new();
            let _ = stdout.read_to_end(&mut drain_buf).await;
            child.wait().await
        })
        .await;

        let status = match wait_res {
            Ok(Ok(st)) => st,
            Ok(Err(e)) => {
                let _ = child.kill().await;
                let _ =
                    cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
                return Err(format!("Failed waiting for agy login completion: {e}"));
            }
            Err(_) => {
                let _ = child.kill().await;
                let _ =
                    cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
                return Err(
                    "Timed out completing Google sign-in. Please verify the code and try again."
                        .to_string(),
                );
            }
        };

        if !status.success() {
            let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
            return Err(
                "Sign-in failed inside the isolated container. Check that the authorization code or callback URL is fresh and try again."
                    .to_string(),
            );
        }

        // Verify signed-in email via `docker exec <container> agy login --status`
        let runner = TokioCommandRunner;
        let status_out = runner
            .run(
                docker_bin,
                &["exec", &container_name, "agy", "login", "--status"],
                DOCKER_QUICK_TIMEOUT,
                MAX_CLI_OUTPUT_BYTES,
            )
            .await;

        let email = match status_out {
            Ok(out) if out.exit_code == 0 => parse_login_status_email(&out.stdout),
            _ => None,
        };

        let Some(email) = email else {
            let _ = cleanup_container_and_volume(docker_bin, &container_name, &volume_name).await;
            return Err(
                "Sign-in completed but could not verify the account email via `agy login --status`."
                    .to_string(),
            );
        };

        Ok(CompletedContainerLogin {
            profile_ref: format!("{DOCKER_PROFILE_PREFIX}{container_name}"),
            container_name,
            email,
        })
    }

    pub async fn cancel_login(&self, docker_bin: &str, session_id: &str) -> Result<(), String> {
        if let Some(mut pending) = self.sessions.lock().await.remove(session_id) {
            let _ = pending.child.kill().await;
            let _ = cleanup_container_and_volume(
                docker_bin,
                &pending.container_name,
                &pending.volume_name,
            )
            .await;
        }
        Ok(())
    }
}
