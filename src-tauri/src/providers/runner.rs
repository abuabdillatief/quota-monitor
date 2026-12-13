use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use thiserror::Error;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::time::timeout;

pub const MAX_CLI_OUTPUT_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RunnerError {
    #[error("CLI binary not found: {0}")]
    BinaryNotFound(String),
    #[error("CLI command timed out after {0:?}")]
    Timeout(Duration),
    #[error("CLI output exceeded safety limit of {0} bytes")]
    OutputLimitExceeded(usize),
    #[error("Failed to execute CLI command: {0}")]
    IoError(String),
}

#[async_trait]
pub trait CommandRunner: Send + Sync {
    async fn run(
        &self,
        program: &str,
        args: &[&str],
        cmd_timeout: Duration,
        max_output_bytes: usize,
    ) -> Result<CommandOutput, RunnerError>;
}

#[derive(Debug, Default, Clone)]
pub struct TokioCommandRunner;

async fn read_capped<R: tokio::io::AsyncRead + Unpin>(
    mut reader: R,
    max_bytes: usize,
) -> Result<Vec<u8>, RunnerError> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = reader
            .read(&mut chunk)
            .await
            .map_err(|e| RunnerError::IoError(e.to_string()))?;
        if n == 0 {
            break;
        }
        if buf.len() + n > max_bytes {
            return Err(RunnerError::OutputLimitExceeded(max_bytes));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    Ok(buf)
}

#[async_trait]
impl CommandRunner for TokioCommandRunner {
    async fn run(
        &self,
        program: &str,
        args: &[&str],
        cmd_timeout: Duration,
        max_output_bytes: usize,
    ) -> Result<CommandOutput, RunnerError> {
        // Security: NEVER execute via a shell (sh -c). Invoke the binary directly with an explicit argv slice.
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    RunnerError::BinaryNotFound(program.to_string())
                } else {
                    RunnerError::IoError(e.to_string())
                }
            })?;

        let stdout_pipe = child
            .stdout
            .take()
            .ok_or_else(|| RunnerError::IoError("Failed to capture stdout".to_string()))?;
        let stderr_pipe = child
            .stderr
            .take()
            .ok_or_else(|| RunnerError::IoError("Failed to capture stderr".to_string()))?;

        let run_future = async {
            let (stdout_res, stderr_res, status_res) = tokio::join!(
                read_capped(stdout_pipe, max_output_bytes),
                read_capped(stderr_pipe, max_output_bytes),
                child.wait()
            );
            let stdout_bytes = stdout_res?;
            let stderr_bytes = stderr_res?;
            let status = status_res.map_err(|e| RunnerError::IoError(e.to_string()))?;
            Ok::<CommandOutput, RunnerError>(CommandOutput {
                exit_code: status.code().unwrap_or(-1),
                stdout: String::from_utf8_lossy(&stdout_bytes).to_string(),
                stderr: String::from_utf8_lossy(&stderr_bytes).to_string(),
            })
        };

        match timeout(cmd_timeout, run_future).await {
            Ok(result) => result,
            Err(_) => {
                let _ = child.kill().await;
                Err(RunnerError::Timeout(cmd_timeout))
            }
        }
    }
}
