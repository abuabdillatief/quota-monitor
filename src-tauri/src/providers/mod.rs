pub mod agy;
pub mod codex;
pub mod runner;

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use thiserror::Error;

use crate::domain::models::{ProviderCapabilities, VerifiedUsageReport};
use crate::providers::runner::RunnerError;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AdapterError {
    #[error("CLI binary not found: {0}")]
    BinaryNotFound(String),
    #[error("Not signed in to CLI")]
    SignedOut,
    #[error("Account changed during poll (before: {before}, after: {after}); snapshot discarded for safety")]
    IdentityMismatch { before: String, after: String },
    #[error("CLI command timed out")]
    Timeout,
    #[error("CLI output exceeded safety size cap")]
    OutputTooLarge,
    #[error("CLI command failed (exit {exit_code}): {message}")]
    CommandFailed { exit_code: i32, message: String },
    #[error("Failed to parse CLI output: {0}")]
    ParseError(String),
    #[error("Invalid CLI binary path configured: {0}")]
    InvalidBinaryPath(String),
}

impl From<RunnerError> for AdapterError {
    fn from(err: RunnerError) -> Self {
        match err {
            RunnerError::BinaryNotFound(p) => AdapterError::BinaryNotFound(p),
            RunnerError::Timeout(_) => AdapterError::Timeout,
            RunnerError::OutputLimitExceeded(_) => AdapterError::OutputTooLarge,
            RunnerError::IoError(msg) => AdapterError::CommandFailed {
                exit_code: -1,
                message: msg,
            },
        }
    }
}

#[async_trait]
pub trait ProviderAdapter: Send + Sync {
    fn provider_id(&self) -> &str;
    fn capabilities(&self) -> ProviderCapabilities;
    async fn check_available(&self) -> Result<String, AdapterError>;
    async fn poll_active(
        &self,
        profile_ref: Option<&str>,
    ) -> Result<VerifiedUsageReport, AdapterError>;
}

#[derive(Default)]
pub struct ProviderRegistry {
    adapters: HashMap<String, Arc<dyn ProviderAdapter>>,
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self {
            adapters: HashMap::new(),
        }
    }

    pub fn register(&mut self, adapter: Arc<dyn ProviderAdapter>) {
        self.adapters
            .insert(adapter.provider_id().to_string(), adapter);
    }

    pub fn get(&self, provider_id: &str) -> Option<Arc<dyn ProviderAdapter>> {
        self.adapters.get(provider_id).cloned()
    }

    pub fn list_capabilities(&self) -> Vec<ProviderCapabilities> {
        let mut caps: Vec<ProviderCapabilities> = self
            .adapters
            .values()
            .map(|a| a.capabilities())
            .collect();
        caps.sort_by(|a, b| a.provider_id.cmp(&b.provider_id));
        caps
    }
}
