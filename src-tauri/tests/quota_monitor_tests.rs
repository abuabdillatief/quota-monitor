use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Duration as ChronoDuration, Utc};

use quota_monitor_lib::docker::{
    container_name_from_profile_ref, extract_codex_device_auth, extract_google_oauth_url,
    extract_verification_url, sanitize_login_error, validate_container_name, validate_oauth_url,
    volume_name_from_container,
};
use quota_monitor_lib::domain::models::{
    AccountInput, AccountStatus, AppSettings, QuotaSnapshot, RuntimePollStatus,
};
use quota_monitor_lib::domain::quota_engine::{
    build_dashboard_state, classify_group_snapshot, evaluate_notifications,
};
use quota_monitor_lib::providers::agy::{
    parse_login_status_email, parse_usage_json, validate_binary_path, AgyAdapter,
};
use quota_monitor_lib::providers::codex::{parse_codex_rpc_output, CodexAdapter};
use quota_monitor_lib::providers::runner::{
    CommandOutput, CommandRunner, RunnerError, TokioCommandRunner,
};
use quota_monitor_lib::providers::{AdapterError, ProviderAdapter, ProviderRegistry};
use quota_monitor_lib::scheduler::{compute_backoff_secs, MonitorCore, MAX_BACKOFF_SECS};
use quota_monitor_lib::storage::sqlite::Database;

/// Exact agy 1.5.30 usage --json fixture (including omitted reset_time & description at 100%).
const AGY_1_5_30_FIXTURE: &str = r#"{
  "conversation_id": "",
  "status": "SUCCESS",
  "response": "Gemini Models\tWeekly Limit Remaining\t93%\t2026-12-20T06:55:55Z\nGemini Models\tFive Hour Limit Remaining\t75%\t2026-12-13T11:55:55Z\nClaude and GPT models\tWeekly Limit Remaining\t100%\t\nClaude and GPT models\tFive Hour Limit Remaining\t100%\t\n",
  "duration_seconds": 0,
  "num_turns": 0,
  "usage": {
    "input_tokens": 0,
    "output_tokens": 0,
    "thinking_tokens": 0,
    "cache_read_tokens": 0,
    "total_tokens": 0
  },
  "command": {
    "name": "usage",
    "data": {
      "description": "Within each group, models share a weekly limit and a 5-hour limit.",
      "groups": [
        {
          "name": "Gemini Models",
          "description": "Models within this group: Gemini 4 Neon, Gemini 4 Carbon",
          "buckets": [
            {
              "id": "gemini-weekly",
              "name": "Weekly Limit Remaining",
              "description": "You have used some of your weekly limit.",
              "window": "weekly",
              "remaining_fraction": 0.9273398518562317,
              "reset_time": "2026-12-20T06:55:55Z"
            },
            {
              "id": "gemini-5h",
              "name": "Five Hour Limit Remaining",
              "description": "You have used some of your 5-hour limit.",
              "window": "5h",
              "remaining_fraction": 0.7512457370758057,
              "reset_time": "2026-12-13T11:55:55Z"
            }
          ]
        },
        {
          "name": "Claude and GPT models",
          "description": "Models within this group: Claude Opus 5.5, Claude Sonnet 5.5",
          "buckets": [
            {
              "id": "3p-weekly",
              "name": "Weekly Limit Remaining",
              "window": "weekly",
              "remaining_fraction": 1
            },
            {
              "id": "3p-5h",
              "name": "Five Hour Limit Remaining",
              "window": "5h",
              "remaining_fraction": 1
            }
          ]
        }
      ]
    }
  }
}"#;

const AGY_EXHAUSTED_FIXTURE: &str = r#"{
  "conversation_id": "",
  "status": "SUCCESS",
  "num_turns": 0,
  "command": {
    "name": "usage",
    "data": {
      "groups": [
        {
          "name": "Gemini Models",
          "buckets": [
            {
              "id": "gemini-weekly",
              "name": "Weekly Limit Remaining",
              "window": "weekly",
              "remaining_fraction": 0.45,
              "reset_time": "2026-12-20T06:55:55Z"
            },
            {
              "id": "gemini-5h",
              "name": "Five Hour Limit Remaining",
              "window": "5h",
              "remaining_fraction": 0.0,
              "reset_time": "2026-12-13T14:00:00Z"
            }
          ]
        }
      ]
    }
  }
}"#;

struct MockRunner {
    responses: Mutex<VecDeque<Result<CommandOutput, RunnerError>>>,
    invocations: Mutex<Vec<(String, Vec<String>)>>,
}

impl MockRunner {
    fn new(responses: Vec<Result<CommandOutput, RunnerError>>) -> Self {
        Self {
            responses: Mutex::new(responses.into()),
            invocations: Mutex::new(Vec::new()),
        }
    }

    fn invocations(&self) -> Vec<(String, Vec<String>)> {
        self.invocations.lock().unwrap().clone()
    }
}

#[async_trait]
impl CommandRunner for MockRunner {
    async fn run(
        &self,
        program: &str,
        args: &[&str],
        _timeout: Duration,
        _max_output_bytes: usize,
    ) -> Result<CommandOutput, RunnerError> {
        self.invocations.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .expect("MockRunner ran out of scripted responses")
    }
}

fn ok_out(stdout: &str) -> Result<CommandOutput, RunnerError> {
    Ok(CommandOutput {
        exit_code: 0,
        stdout: stdout.to_string(),
        stderr: String::new(),
    })
}

#[test]
fn parses_exact_agy_1_5_30_schema_with_omitted_reset_time_at_100_pct() {
    let groups = parse_usage_json(AGY_1_5_30_FIXTURE).expect("valid agy 1.5.30 json");
    assert_eq!(groups.len(), 2);

    let gemini = &groups[0];
    assert_eq!(gemini.group_name, "Gemini Models");
    assert_eq!(gemini.buckets.len(), 2);
    assert_eq!(
        gemini.buckets[0].reset_time_utc.as_deref(),
        Some("2026-12-20T06:55:55Z")
    );
    assert!((gemini.buckets[1].remaining_fraction - 0.7512457370758057).abs() < 1e-9);
    assert!(!gemini.buckets[1].reset_time_is_estimated);

    let third_party = &groups[1];
    assert_eq!(third_party.group_name, "Claude and GPT models");
    assert_eq!(third_party.buckets[0].remaining_fraction, 1.0);
    assert_eq!(third_party.buckets[0].reset_time_utc, None);
    assert_eq!(third_party.buckets[1].reset_time_utc, None);
}

#[test]
fn parses_login_status_email_case_insensitively() {
    assert_eq!(
        parse_login_status_email("Signed in as Alice.Dev@Example.com (Google OAuth)."),
        Some("alice.dev@example.com".to_string())
    );
    assert_eq!(parse_login_status_email("Not signed in."), None);
}

#[tokio::test]
async fn bracketed_identity_mismatch_discards_snapshot_and_leaves_sqlite_untouched() {
    let runner = Arc::new(MockRunner::new(vec![
        ok_out("Signed in as account-a@example.com (Google OAuth).\n"),
        ok_out(AGY_1_5_30_FIXTURE),
        ok_out("Signed in as account-b@example.com (Google OAuth).\n"),
    ]));
    let adapter = Arc::new(AgyAdapter::new(runner.clone(), Some("/usr/local/bin/agy".into())));

    let db = Arc::new(Database::open_in_memory().unwrap());
    let mut registry = ProviderRegistry::new();
    registry.register(adapter.clone());
    let core = MonitorCore::new(db.clone(), Arc::new(registry));

    let outcome = core.poll_once().await.expect("poll_once returns outcome");
    assert!(outcome
        .state
        .summary
        .last_poll_error
        .as_deref()
        .unwrap_or("")
        .contains("Account changed during poll"));
    assert_eq!(db.count_snapshots().unwrap(), 0);
    assert_eq!(db.list_accounts().unwrap().len(), 0);

    // Also assert direct adapter error type
    let runner2 = Arc::new(MockRunner::new(vec![
        ok_out("Signed in as a@example.com (Google OAuth)."),
        ok_out(AGY_1_5_30_FIXTURE),
        ok_out("Signed in as b@example.com (Google OAuth)."),
    ]));
    let adapter2 = AgyAdapter::new(runner2, Some("/usr/local/bin/agy".into()));
    let err = adapter2.poll_active(None).await.unwrap_err();
    assert_eq!(
        err,
        AdapterError::IdentityMismatch {
            before: "a@example.com".to_string(),
            after: "b@example.com".to_string(),
        }
    );
}

#[tokio::test]
async fn multiple_accounts_switching_keeps_independent_groups_and_marks_previous_inactive() {
    let runner = Arc::new(MockRunner::new(vec![
        // Poll 1: account A
        ok_out("Signed in as alpha@example.com (Google OAuth)."),
        ok_out(AGY_1_5_30_FIXTURE),
        ok_out("Signed in as alpha@example.com (Google OAuth)."),
        ok_out("1.5.30\n"),
        // Poll 2: user switched to account B (version cached)
        ok_out("Signed in as beta@example.com (Google OAuth)."),
        ok_out(AGY_EXHAUSTED_FIXTURE),
        ok_out("Signed in as beta@example.com (Google OAuth)."),
    ]));
    let adapter = Arc::new(AgyAdapter::new(runner.clone(), Some("/usr/local/bin/agy".into())));

    let db = Arc::new(Database::open_in_memory().unwrap());
    let mut registry = ProviderRegistry::new();
    registry.register(adapter);
    let core = MonitorCore::new(db.clone(), Arc::new(registry));

    core.poll_once().await.unwrap();
    core.poll_once().await.unwrap();

    let accounts = db.list_accounts().unwrap();
    assert_eq!(accounts.len(), 2);

    let alpha = accounts
        .iter()
        .find(|a| a.verified_account_id == "alpha@example.com")
        .unwrap();
    let beta = accounts
        .iter()
        .find(|a| a.verified_account_id == "beta@example.com")
        .unwrap();

    assert!(!alpha.is_currently_active);
    assert!(beta.is_currently_active);

    // Alpha retains its 2 independent model groups; Beta has 1 model group
    let (alpha_snaps, _) = db
        .latest_and_previous_snapshots_for_account(&alpha.id)
        .unwrap();
    assert_eq!(alpha_snaps.len(), 2);

    let (beta_snaps, _) = db
        .latest_and_previous_snapshots_for_account(&beta.id)
        .unwrap();
    assert_eq!(beta_snaps.len(), 1);
    assert_eq!(beta_snaps[0].five_hour_remaining_pct, Some(0.0));

    // Security invariant: ONLY allowed read-only CLI commands were ever executed
    for (_, args) in runner.invocations() {
        let allowed = args == vec!["--version"]
            || args == vec!["login", "--status"]
            || args == vec!["usage", "--json"];
        assert!(
            allowed,
            "Security violation: unexpected CLI args executed: {:?}",
            args
        );
    }
}

#[tokio::test]
async fn handles_cli_errors_signed_out_missing_timeout_malformed_and_oversized() {
    // 1. Signed out (exit 1)
    let r_signed_out = Arc::new(MockRunner::new(vec![Ok(CommandOutput {
        exit_code: 1,
        stdout: String::new(),
        stderr: "Not signed in".to_string(),
    })]));
    let a1 = AgyAdapter::new(r_signed_out, Some("/usr/local/bin/agy".into()));
    assert_eq!(a1.poll_active(None).await.unwrap_err(), AdapterError::SignedOut);

    // 2. Binary missing
    let r_missing = Arc::new(MockRunner::new(vec![Err(RunnerError::BinaryNotFound(
        "/missing/agy".to_string(),
    ))]));
    let a2 = AgyAdapter::new(r_missing, Some("/missing/agy".into()));
    assert!(matches!(
        a2.poll_active(None).await.unwrap_err(),
        AdapterError::BinaryNotFound(_)
    ));

    // 3. Timeout
    let r_timeout = Arc::new(MockRunner::new(vec![Err(RunnerError::Timeout(
        Duration::from_secs(5),
    ))]));
    let a3 = AgyAdapter::new(r_timeout, Some("/usr/local/bin/agy".into()));
    assert_eq!(a3.poll_active(None).await.unwrap_err(), AdapterError::Timeout);

    // 4. Oversized output
    let r_big = Arc::new(MockRunner::new(vec![
        ok_out("Signed in as a@example.com (Google OAuth)."),
        Err(RunnerError::OutputLimitExceeded(256 * 1024)),
    ]));
    let a4 = AgyAdapter::new(r_big, Some("/usr/local/bin/agy".into()));
    assert_eq!(
        a4.poll_active(None).await.unwrap_err(),
        AdapterError::OutputTooLarge
    );

    // 5. Malformed JSON
    let r_bad_json = Arc::new(MockRunner::new(vec![
        ok_out("Signed in as a@example.com (Google OAuth)."),
        ok_out("{not valid json"),
    ]));
    let a5 = AgyAdapter::new(r_bad_json, Some("/usr/local/bin/agy".into()));
    assert!(matches!(
        a5.poll_active(None).await.unwrap_err(),
        AdapterError::ParseError(_)
    ));

    // 6. Safety check: reject if num_turns != 0
    let bad_turns = r#"{"status":"SUCCESS","num_turns":1,"command":{"name":"usage","data":{"groups":[]}}}"#;
    assert!(parse_usage_json(bad_turns).is_err());
}

#[test]
fn inactive_account_with_elapsed_reset_marks_stale_and_never_fabricates_100_pct() {
    let now = DateTime::parse_from_rfc3339("2026-12-13T12:30:00Z")
        .unwrap()
        .with_timezone(&Utc);

    let snap = QuotaSnapshot {
        id: 1,
        account_id: "acct-1".to_string(),
        provider_id: "agy".to_string(),
        model_group: "Gemini Models".to_string(),
        model_group_description: None,
        five_hour_remaining_pct: Some(0.0),
        five_hour_reset_at_utc: Some("2026-12-13T12:00:00Z".to_string()), // 30m ago
        weekly_remaining_pct: Some(60.0),
        weekly_reset_at_utc: Some("2026-12-20T06:55:55Z".to_string()),
        collected_at_utc: "2026-12-13T11:55:00Z".to_string(),
        data_source: "agy-cli".to_string(),
        data_source_version: Some("1.5.30".to_string()),
    };

    let gv = classify_group_snapshot(&snap, false, 300, now);
    assert_eq!(gv.status, AccountStatus::Stale);
    assert!(gv.five_hour_reset_elapsed);
    assert!(!gv.weekly_reset_elapsed);
    // Crucial: never fabricate 100%
    assert_eq!(gv.five_hour_remaining_pct, Some(0.0));
}

#[test]
fn exponential_backoff_caps_at_15_minutes_and_resets_at_zero_errors() {
    assert_eq!(compute_backoff_secs(60, 0), 60);
    assert_eq!(compute_backoff_secs(60, 1), 120);
    assert_eq!(compute_backoff_secs(60, 2), 240);
    assert_eq!(compute_backoff_secs(60, 3), 480);
    assert_eq!(compute_backoff_secs(60, 4), MAX_BACKOFF_SECS);
    assert_eq!(compute_backoff_secs(60, 10), MAX_BACKOFF_SECS);
}

#[test]
fn notification_transitions_cover_all_6_events_and_deduplicate_in_sqlite() {
    let db = Database::open_in_memory().unwrap();
    let now = DateTime::parse_from_rfc3339("2026-12-13T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let settings = AppSettings::default();

    let mut account = db
        .upsert_account(AccountInput {
            id: None,
            provider_id: "agy".to_string(),
            display_name: "Personal Pro".to_string(),
            verified_account_id: "me@example.com".to_string(),
            email: Some("me@example.com".to_string()),
            profile_ref: None,
            monitoring_enabled: true,
            notify_on_5h_reset: true,
            notify_on_weekly_reset: true,
            notify_on_available: true,
            notify_on_low_quota: true,
            notify_on_monitoring_error: true,
            notify_on_stale: true,
        })
        .unwrap();
    account.is_currently_active = true;
    account.last_error = Some("Temporary timeout".to_string());

    // Transition: previous was exhausted (0% 5h, 15% weekly), current reset 5h to 100%, weekly to 100%
    let prev = QuotaSnapshot {
        id: 1,
        account_id: account.id.clone(),
        provider_id: "agy".to_string(),
        model_group: "Gemini Models".to_string(),
        model_group_description: None,
        five_hour_remaining_pct: Some(0.0),
        five_hour_reset_at_utc: Some("2026-12-13T11:55:00Z".to_string()),
        weekly_remaining_pct: Some(15.0),
        weekly_reset_at_utc: Some("2026-12-13T11:55:00Z".to_string()),
        collected_at_utc: "2026-12-13T11:50:00Z".to_string(),
        data_source: "agy-cli".to_string(),
        data_source_version: Some("1.5.30".to_string()),
    };
    let curr = QuotaSnapshot {
        id: 2,
        account_id: account.id.clone(),
        provider_id: "agy".to_string(),
        model_group: "Gemini Models".to_string(),
        model_group_description: None,
        five_hour_remaining_pct: Some(100.0),
        five_hour_reset_at_utc: None,
        weekly_remaining_pct: Some(100.0),
        weekly_reset_at_utc: None,
        collected_at_utc: "2026-12-13T11:59:30Z".to_string(),
        data_source: "agy-cli".to_string(),
        data_source_version: Some("1.5.30".to_string()),
    };

    let mut prev_map = HashMap::new();
    prev_map.insert("Gemini Models".to_string(), prev);
    let gv = classify_group_snapshot(&curr, true, 300, now);

    let triggers = evaluate_notifications(
        &account,
        &prev_map,
        &[curr],
        &[gv],
        AccountStatus::Stale,
        &settings,
        now,
    );

    let types: Vec<&str> = triggers.iter().map(|t| t.event_type.as_str()).collect();
    assert!(types.contains(&"reset_5h"));
    assert!(types.contains(&"reset_weekly"));
    assert!(types.contains(&"available"));
    assert!(types.contains(&"error"));
    assert!(types.contains(&"stale"));

    // Deduplication in SQLite
    for trig in &triggers {
        assert!(db
            .record_notification_fired(&trig.account_id, &trig.event_type, &trig.dedupe_key, now)
            .unwrap());
        assert!(!db
            .record_notification_fired(&trig.account_id, &trig.event_type, &trig.dedupe_key, now)
            .unwrap());
    }

    // Also test low_quota (<20%) crossing
    let prev_ok = QuotaSnapshot {
        id: 3,
        account_id: account.id.clone(),
        provider_id: "agy".to_string(),
        model_group: "Claude and GPT models".to_string(),
        model_group_description: None,
        five_hour_remaining_pct: Some(30.0),
        five_hour_reset_at_utc: Some("2026-12-13T15:00:00Z".to_string()),
        weekly_remaining_pct: Some(80.0),
        weekly_reset_at_utc: Some("2026-12-20T06:00:00Z".to_string()),
        collected_at_utc: "2026-12-13T11:55:00Z".to_string(),
        data_source: "agy-cli".to_string(),
        data_source_version: Some("1.5.30".to_string()),
    };
    let curr_low = QuotaSnapshot {
        id: 4,
        five_hour_remaining_pct: Some(14.0),
        collected_at_utc: "2026-12-13T11:59:30Z".to_string(),
        ..prev_ok.clone()
    };
    let mut prev_low_map = HashMap::new();
    prev_low_map.insert("Claude and GPT models".to_string(), prev_ok);
    let gv_low = classify_group_snapshot(&curr_low, true, 300, now);
    let low_triggers = evaluate_notifications(
        &account,
        &prev_low_map,
        &[curr_low],
        &[gv_low],
        AccountStatus::NearLimit,
        &settings,
        now,
    );
    assert!(low_triggers.iter().any(|t| t.event_type == "low_quota"));
}

#[test]
fn sqlite_persistence_cascade_delete_and_30_day_retention_pruning() {
    let db = Database::open_in_memory().unwrap();
    let now = Utc::now();

    let report_old = quota_monitor_lib::domain::models::VerifiedUsageReport {
        provider_id: "agy".to_string(),
        verified_account_id: "prune@example.com".to_string(),
        email: Some("prune@example.com".to_string()),
        profile_ref: None,
        cli_version: Some("1.5.30".to_string()),
        collected_at_utc: (now - ChronoDuration::days(45)).to_rfc3339(),
        groups: parse_usage_json(AGY_1_5_30_FIXTURE).unwrap(),
    };
    let report_recent = quota_monitor_lib::domain::models::VerifiedUsageReport {
        collected_at_utc: (now - ChronoDuration::days(2)).to_rfc3339(),
        ..report_old.clone()
    };

    let acct = db.record_verified_poll(&report_old).unwrap();
    db.record_verified_poll(&report_recent).unwrap();
    assert_eq!(db.count_snapshots().unwrap(), 4);

    let deleted = db.prune_old_snapshots(30, now).unwrap();
    assert_eq!(deleted, 2);
    assert_eq!(db.count_snapshots().unwrap(), 2);

    // Deleting account cascades to snapshots
    db.delete_account(&acct.id).unwrap();
    assert_eq!(db.count_snapshots().unwrap(), 0);
}

#[test]
fn security_invariants_no_credential_columns_and_path_validation() {
    let db = Database::open_in_memory().unwrap();
    let forbidden_terms = [
        "token",
        "cookie",
        "password",
        "secret",
        "credential",
        "refresh",
        "keychain",
        "oauth",
        "api_key",
    ];
    for table in [
        "accounts",
        "quota_snapshots",
        "settings",
        "notification_events",
    ] {
        let cols = db.list_table_columns(table).unwrap();
        for col in cols {
            let lower = col.to_lowercase();
            for term in forbidden_terms {
                assert!(
                    !lower.contains(term),
                    "Security violation: column `{}.{}` contains forbidden term `{}`",
                    table,
                    col,
                    term
                );
            }
        }
    }

    assert!(validate_binary_path("/Users/macmini/.local/bin/agy").is_ok());
    assert!(validate_binary_path("/usr/bin/agy; rm -rf /").is_err());
    assert!(validate_binary_path("/usr/bin/agy | cat").is_err());
    assert!(validate_binary_path("$(whoami)").is_err());
    assert!(validate_binary_path("   ").is_err());
}

#[test]
fn dashboard_state_summary_picks_earliest_future_reset() {
    let now = DateTime::parse_from_rfc3339("2026-12-13T11:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let db = Database::open_in_memory().unwrap();
    let report = quota_monitor_lib::domain::models::VerifiedUsageReport {
        provider_id: "agy".to_string(),
        verified_account_id: "user@example.com".to_string(),
        email: Some("user@example.com".to_string()),
        profile_ref: None,
        cli_version: Some("1.5.30".to_string()),
        collected_at_utc: now.to_rfc3339(),
        groups: parse_usage_json(AGY_1_5_30_FIXTURE).unwrap(),
    };
    let acct = db.record_verified_poll(&report).unwrap();
    let (latest, _) = db.latest_and_previous_snapshots_for_account(&acct.id).unwrap();
    let mut map = HashMap::new();
    map.insert(acct.id.clone(), latest);

    let state = build_dashboard_state(
        vec![acct],
        &map,
        vec![],
        &AppSettings::default(),
        &RuntimePollStatus::default(),
        now,
    );

    assert_eq!(state.summary.total_accounts, 1);
    assert_eq!(state.summary.available_accounts, 1);
    let next = state
        .summary
        .next_upcoming_reset
        .expect("should select earliest future reset");
    assert_eq!(next.reset_at_utc, "2026-12-13T11:55:55Z");
    assert_eq!(next.model_group, "Gemini Models");
}

#[test]
fn docker_container_allowlist_oauth_extractor_and_url_validation() {
    // Valid managed container names
    assert!(validate_container_name("qm-agy-a1b2c3d4e5").is_ok());
    assert_eq!(
        container_name_from_profile_ref("docker:qm-agy-a1b2c3d4e5").unwrap(),
        "qm-agy-a1b2c3d4e5"
    );
    assert_eq!(
        volume_name_from_container("qm-agy-a1b2c3d4e5").unwrap(),
        "qm-agy-vol-a1b2c3d4e5"
    );

    // Reject injection / malformed names
    for bad in [
        "qm-agy-abc; rm -rf /",
        "qm-agy-../escape",
        "qm-agy-has space",
        "qm-agy-UPPERCASE1",
        "other-a1b2c3d4",
        "qm-agy-123", // too short (<6)
        "docker:qm-agy-a1b2c3d4",
        "",
    ] {
        assert!(
            validate_container_name(bad).is_err(),
            "Should reject invalid container name: {bad}"
        );
    }
    assert!(container_name_from_profile_ref("host:qm-agy-a1b2c3d4e5").is_err());

    // Real `agy login --no-browser` output format
    let sample = r#"
Open this URL in a browser to sign in with Google:

  https://accounts.google.com/o/oauth2/auth?client_id=123&redirect_uri=http%3A%2F%2Flocalhost&response_type=code&scope=email

Paste the authorization code (or full callback URL) and press Enter:
"#;
    let url = extract_google_oauth_url(sample).expect("should extract OAuth URL");
    assert!(url.starts_with("https://accounts.google.com/o/oauth2/auth?"));
    assert!(validate_oauth_url(&url).is_ok());

    // Reject non-Google URLs for external open
    assert!(validate_oauth_url("https://evil.example.com/phish").is_err());
    assert!(validate_oauth_url("file:///etc/passwd").is_err());
    assert!(validate_oauth_url("https://accounts.google.com/ok\nrm -rf /").is_err());
}

#[tokio::test]
async fn docker_exec_bracketed_identity_verification_and_mismatch_rejection() {
    // 1. Valid docker exec poll verifies exact argument vectors and returns profile_ref
    let runner = Arc::new(MockRunner::new(vec![
        ok_out("Signed in as work@example.com (Google OAuth).\n"),
        ok_out(AGY_1_5_30_FIXTURE),
        ok_out("Signed in as work@example.com (Google OAuth).\n"),
        ok_out("1.5.30\n"),
    ]));
    let adapter = AgyAdapter::new(runner.clone(), Some("/usr/local/bin/agy".into()))
        .with_docker_binary(Some("/opt/homebrew/bin/docker".into()));

    let report = adapter
        .poll_active(Some("docker:qm-agy-work0001"))
        .await
        .expect("docker exec poll should succeed");

    assert_eq!(report.verified_account_id, "work@example.com");
    assert_eq!(report.profile_ref.as_deref(), Some("docker:qm-agy-work0001"));
    assert_eq!(report.groups.len(), 2);

    let inv = runner.invocations();
    assert_eq!(
        inv[0],
        (
            "/opt/homebrew/bin/docker".to_string(),
            vec!["exec", "qm-agy-work0001", "agy", "login", "--status"]
                .into_iter()
                .map(String::from)
                .collect()
        )
    );
    assert_eq!(
        inv[1].1,
        vec!["exec", "qm-agy-work0001", "agy", "usage", "--json"]
    );
    assert_eq!(
        inv[2].1,
        vec!["exec", "qm-agy-work0001", "agy", "login", "--status"]
    );
    assert_eq!(inv[3].1, vec!["exec", "qm-agy-work0001", "agy", "--version"]);

    // 2. Identity mismatch inside container discards snapshot
    let runner_mismatch = Arc::new(MockRunner::new(vec![
        ok_out("Signed in as a@example.com (Google OAuth)."),
        ok_out(AGY_1_5_30_FIXTURE),
        ok_out("Signed in as b@example.com (Google OAuth)."),
    ]));
    let adapter_mismatch = AgyAdapter::new(runner_mismatch, Some("/usr/local/bin/agy".into()))
        .with_docker_binary(Some("/opt/homebrew/bin/docker".into()));
    let err = adapter_mismatch
        .poll_active(Some("docker:qm-agy-work0001"))
        .await
        .unwrap_err();
    assert!(matches!(err, AdapterError::IdentityMismatch { .. }));

    // 3. Injection profile_ref rejected before invoking runner
    let runner_unused = Arc::new(MockRunner::new(vec![]));
    let adapter_unused = AgyAdapter::new(runner_unused.clone(), None);
    assert!(adapter_unused
        .poll_active(Some("docker:qm-agy-bad;whoami"))
        .await
        .is_err());
    assert!(runner_unused.invocations().is_empty());
}

#[tokio::test]
async fn scheduler_polls_host_and_two_docker_containers_sequentially_keeping_all_active() {
    let db = Arc::new(Database::open_in_memory().unwrap());

    // Pre-register two Docker container accounts (sorted alphabetically by display_name)
    for (name, email, cid) in [
        ("Container A", "work-a@example.com", "docker:qm-agy-cont0001"),
        ("Container B", "work-b@example.com", "docker:qm-agy-cont0002"),
    ] {
        db.upsert_account(AccountInput {
            id: None,
            provider_id: "agy".to_string(),
            display_name: name.to_string(),
            verified_account_id: email.to_string(),
            email: Some(email.to_string()),
            profile_ref: Some(cid.to_string()),
            monitoring_enabled: true,
            notify_on_5h_reset: true,
            notify_on_weekly_reset: true,
            notify_on_available: true,
            notify_on_low_quota: true,
            notify_on_monitoring_error: true,
            notify_on_stale: false,
        })
        .unwrap();
    }

    let runner = Arc::new(MockRunner::new(vec![
        // 1. Host poll
        ok_out("Signed in as host@example.com (Google OAuth)."),
        ok_out(AGY_1_5_30_FIXTURE),
        ok_out("Signed in as host@example.com (Google OAuth)."),
        ok_out("1.5.30\n"),
        // 2. Container A poll
        ok_out("Signed in as work-a@example.com (Google OAuth)."),
        ok_out(AGY_1_5_30_FIXTURE),
        ok_out("Signed in as work-a@example.com (Google OAuth)."),
        ok_out("1.5.30\n"),
        // 3. Container B poll
        ok_out("Signed in as work-b@example.com (Google OAuth)."),
        ok_out(AGY_EXHAUSTED_FIXTURE),
        ok_out("Signed in as work-b@example.com (Google OAuth)."),
        ok_out("1.5.30\n"),
    ]));

    let adapter = Arc::new(
        AgyAdapter::new(runner, Some("/usr/local/bin/agy".into()))
            .with_docker_binary(Some("/opt/homebrew/bin/docker".into())),
    );
    let mut registry = ProviderRegistry::new();
    registry.register(adapter);
    let core = MonitorCore::new(db.clone(), Arc::new(registry));

    let outcome = core.poll_once().await.expect("multi-account poll succeeds");
    assert_eq!(outcome.state.accounts.len(), 3);
    assert!(outcome
        .state
        .accounts
        .iter()
        .all(|v| v.account.is_currently_active));
    assert!(outcome
        .state
        .accounts
        .iter()
        .all(|v| !v.model_groups.is_empty()));
}

const CODEX_OUT_OF_ORDER_FREE_FIXTURE: &str = concat!(
    r#"{"id":1,"result":{"userAgent":"codex-cli/0.171.0"}}"#,
    "\n",
    r#"{"method":"remoteControl/status/changed","params":{"status":"disabled"}}"#,
    "\n",
    r#"{"id":3,"result":{"ordinaryUsageAllowed":true,"rateLimits":{"limitId":"codex","limitName":null,"primary":{"usedPercent":12.5,"windowDurationMins":43200,"resetsAt":1799833578},"secondary":null,"planType":"free"},"rateLimitsByLimitId":{"codex":{"limitId":"codex","limitName":null,"primary":{"usedPercent":12.5,"windowDurationMins":43200,"resetsAt":1799833578},"secondary":null,"planType":"free"}}}}"#,
    "\n",
    r#"{"method":"account/updated","params":{}}"#,
    "\n",
    r#"{"id":2,"result":{"account":{"type":"chatgpt","email":"Codex.User@Example.com","planType":"free","workspaceName":null},"userId":"user-123","requiresOpenaiAuth":true}}"#,
    "\n"
);

const CODEX_DUAL_WINDOW_FIXTURE: &str = concat!(
    r#"{"id":2,"result":{"account":{"type":"chatgpt","email":"pro@example.com","planType":"plus"},"userId":"user-456"}}"#,
    "\n",
    r#"{"id":3,"result":{"rateLimitsByLimitId":{"codex":{"limitId":"codex","limitName":"Codex Plus","primary":{"usedPercent":30,"windowDurationMins":300,"resetsAt":1797250000},"secondary":{"usedPercent":10,"windowDurationMins":10080,"resetsAt":1797800000},"planType":"plus"}}}}"#,
    "\n"
);

const CODEX_SIGNED_OUT_FIXTURE: &str = concat!(
    r#"{"id":1,"result":{"userAgent":"codex-cli/0.171.0"}}"#,
    "\n",
    r#"{"id":2,"result":{"account":null,"userId":null,"requiresOpenaiAuth":true}}"#,
    "\n"
);

#[test]
fn codex_rpc_parser_handles_out_of_order_notifications_single_and_dual_windows() {
    // 1. Out-of-order id=3 before id=2 + notifications + single-bucket 30d Free plan
    let free = parse_codex_rpc_output(CODEX_OUT_OF_ORDER_FREE_FIXTURE)
        .expect("free codex rpc should parse");
    assert_eq!(free.verified_account_id, "codex.user@example.com");
    assert_eq!(free.groups.len(), 1);
    assert_eq!(free.groups[0].group_name, "Codex");
    assert_eq!(free.groups[0].buckets.len(), 1);
    assert!((free.groups[0].buckets[0].remaining_fraction - 0.875).abs() < 1e-6);
    assert!(free.groups[0].buckets[0].reset_time_utc.is_some());
    assert!(free.groups[0]
        .group_description
        .as_deref()
        .unwrap_or("")
        .contains("30d"));

    // 2. Dual-window Plus plan (5h primary + 7d secondary)
    let plus =
        parse_codex_rpc_output(CODEX_DUAL_WINDOW_FIXTURE).expect("plus codex rpc should parse");
    assert_eq!(plus.verified_account_id, "pro@example.com");
    assert_eq!(plus.groups[0].group_name, "Codex Plus");
    assert_eq!(plus.groups[0].buckets.len(), 2);
    assert!((plus.groups[0].buckets[0].remaining_fraction - 0.70).abs() < 1e-6);
    assert!((plus.groups[0].buckets[1].remaining_fraction - 0.90).abs() < 1e-6);

    // 3. Signed out (account: null) -> SignedOut
    assert_eq!(
        parse_codex_rpc_output(CODEX_SIGNED_OUT_FIXTURE).err(),
        Some(AdapterError::SignedOut)
    );
}

#[tokio::test]
async fn codex_docker_exec_device_auth_and_needs_relogin_precedence() {
    // Container name allowlist supports both agy and codex
    assert!(validate_container_name("qm-codex-a1b2c3d4e5").is_ok());
    assert_eq!(
        volume_name_from_container("qm-codex-a1b2c3d4e5").unwrap(),
        "qm-codex-vol-a1b2c3d4e5"
    );

    // Device auth parser & OpenAI URL allowlist
    let device_out = "\x1b[1mOpen https://auth.openai.com/codex/device and enter code: WXYZ-9876\x1b[0m\n";
    let (url, code) = extract_codex_device_auth(device_out).expect("should parse device auth");
    assert_eq!(url, "https://auth.openai.com/codex/device");
    assert_eq!(code, "WXYZ-9876");
    assert!(validate_oauth_url(&url).is_ok());
    assert!(validate_oauth_url("https://chatgpt.com/codex/device").is_ok());

    // Codex Docker exec poll + security invariant on args
    let runner = Arc::new(MockRunner::new(vec![
        ok_out(CODEX_DUAL_WINDOW_FIXTURE),
        ok_out("codex-cli 0.171.0\n"),
    ]));
    let adapter = Arc::new(
        CodexAdapter::new(runner.clone(), Some("/usr/local/bin/codex".into()))
            .with_docker_binary(Some("/opt/homebrew/bin/docker".into())),
    );
    let report = adapter
        .poll_active(Some("docker:qm-codex-work0001"))
        .await
        .expect("codex docker poll should succeed");
    assert_eq!(report.provider_id, "codex");
    assert_eq!(report.verified_account_id, "pro@example.com");
    assert_eq!(report.cli_version.as_deref(), Some("0.171.0"));

    let inv = runner.invocations();
    assert_eq!(
        inv[0].1,
        vec!["exec", "-i", "qm-codex-work0001", "codex", "app-server", "--stdio"]
    );
    assert_eq!(inv[1].1, vec!["exec", "qm-codex-work0001", "codex", "--version"]);

    // Signed-out Codex container triggers NeedsRelogin status (never hidden as Stale)
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.upsert_account(AccountInput {
        id: None,
        provider_id: "codex".to_string(),
        display_name: "Codex Expired".to_string(),
        verified_account_id: "expired@example.com".to_string(),
        email: Some("expired@example.com".to_string()),
        profile_ref: Some("docker:qm-codex-exp00001".to_string()),
        monitoring_enabled: true,
        notify_on_5h_reset: true,
        notify_on_weekly_reset: true,
        notify_on_available: true,
        notify_on_low_quota: true,
        notify_on_monitoring_error: true,
        notify_on_stale: false,
    })
    .unwrap();

    let runner_signed_out = Arc::new(MockRunner::new(vec![
        // Host codex poll -> signed out
        ok_out(CODEX_SIGNED_OUT_FIXTURE),
        // Container codex poll -> signed out
        ok_out(CODEX_SIGNED_OUT_FIXTURE),
    ]));
    let codex_signed_out = Arc::new(
        CodexAdapter::new(runner_signed_out, Some("/usr/local/bin/codex".into()))
            .with_docker_binary(Some("/opt/homebrew/bin/docker".into())),
    );
    let mut reg = ProviderRegistry::new();
    reg.register(codex_signed_out);
    let core = MonitorCore::new(db, Arc::new(reg));

    let outcome = core.poll_once().await.expect("poll completes cleanly");
    assert_eq!(outcome.state.summary.needs_relogin_count, 1);
    assert_eq!(outcome.state.accounts[0].status, AccountStatus::NeedsRelogin);
    assert!(outcome.state.accounts[0].needs_relogin);
    assert!(outcome.state.accounts[0].relogin_reason.is_some());
}

#[test]
fn sanitize_login_error_strips_ansi_redacts_secrets_and_adds_codex_hint() {
    // 1. Strips ANSI codes, redacts secrets/JWTs/codes inline, preserves error text & URLs
    let stderr = concat!(
        "Welcome to Codex CLI\n",
        "\x1b[31mError: invalid_grant (code=4/0Asecretcode123456) for Bearer ya29.supersecretvalue\x1b[0m\n",
        "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdef1234567890\n"
    );
    let msg = sanitize_login_error("", stderr, Some(1));
    assert_eq!(
        msg,
        "Sign-in failed (exit 1): Error: invalid_grant (code=[redacted]) for Bearer [redacted]"
    );
    assert!(!msg.contains("ya29."));
    assert!(!msg.contains("eyJ"));
    assert!(!msg.contains("4/0Asecretcode123456"));
    assert!(!msg.contains("\x1b["));

    // 2. Preserves long URLs (like ChatGPT settings links) instead of dropping the line + adds hint
    let codex_err = "Device code auth is not enabled. Enable it at https://chatgpt.com/settings/security/device-code-auth-for-codex";
    let codex_msg = sanitize_login_error("", codex_err, Some(1));
    assert!(codex_msg.contains("https://chatgpt.com/settings/security/device-code-auth-for-codex"));
    assert!(codex_msg.contains("(Check ChatGPT Settings -> Security -> Device code auth for Codex)"));

    // 4. Google Antigravity account-verification error with a 400-char plt=... URL
    //    preserves the full untruncated URL after `\nVERIFY_URL:` and passes validate_oauth_url
    let long_plt = "AKgnsbvWwZjcMbkZOsOyrU3_LV0AjqImO_Gse9u2rYtlwATB7jBl8BWVoqrL1H6soT".repeat(6);
    let full_verify_url = format!(
        "https://accounts.google.com/v3/signin/continue?plt={long_plt}&flowName=GlifWebSignIn"
    );
    assert!(full_verify_url.len() > 400);
    let agy_verify_err = format!(
        "Error: Your current account is not eligible for Antigravity. Verify your account to continue. Alternatively, try signing in with another personal Google account. ({full_verify_url})"
    );
    assert_eq!(
        extract_verification_url(&agy_verify_err).as_deref(),
        Some(full_verify_url.as_str())
    );
    assert!(validate_oauth_url(&full_verify_url).is_ok());
    assert!(validate_oauth_url("https://myaccount.google.com/verify").is_ok());
    assert!(validate_oauth_url("https://antigravity.google/verify").is_ok());
    // Ignores the initial OAuth sign-in URL
    assert_eq!(
        extract_verification_url("https://accounts.google.com/o/oauth2/auth?client_id=123"),
        None
    );

    let sanitized_verify = sanitize_login_error("", &agy_verify_err, Some(1));
    let (clean_msg, verify_part) = sanitized_verify
        .split_once("\nVERIFY_URL:")
        .expect("should attach untruncated VERIFY_URL line");
    assert_eq!(verify_part, full_verify_url);
    assert!(clean_msg.contains("Verify your account to continue."));
    assert!(!clean_msg.contains(&long_plt));
}

/// Live repro against local `quota-monitor-agy:latest` verifying `LoginSessionManager`
/// surfaces the real sanitized CLI error detail and cleans up temporary container + volume.
#[tokio::test]
#[ignore]
async fn live_docker_agy_login_error_detail() {
    let docker_bin = quota_monitor_lib::docker::resolve_docker_binary(None).unwrap();
    let mgr = quota_monitor_lib::docker::LoginSessionManager::new();
    let started = mgr
        .start_login(&docker_bin, "agy")
        .await
        .expect("start_login should succeed against quota-monitor-agy:latest");
    println!("Started session: container={}, url_len={}", started.container_name, started.auth_url.len());

    let err = mgr
        .complete_login(&docker_bin, &started.session_id, Some("fake-code-12345"))
        .await
        .expect_err("fake code should fail with sanitized error detail");
    println!("complete_login returned: {err}");
    assert!(
        err.contains("invalid_grant") || err.contains("token exchange failed"),
        "Expected real agy stderr detail, got: {err}"
    );
}

/// Live read-only smoke test against the real local `codex` binary (`codex app-server --stdio`).
#[tokio::test]
#[ignore]
async fn live_codex_cli_read_only_poll() {
    let runner = Arc::new(TokioCommandRunner);
    let adapter = CodexAdapter::new(runner, None);

    let version = adapter
        .check_available()
        .await
        .expect("local codex --version should succeed");
    println!("Verified local codex version: {version}");

    let report = adapter
        .poll_active(None)
        .await
        .expect("local read-only codex poll should succeed");

    assert_eq!(report.provider_id, "codex");
    assert!(!report.verified_account_id.is_empty());
    assert!(!report.groups.is_empty());
    println!(
        "Live Codex poll verified: account={}, groups={}, cli_version={:?}",
        report.verified_account_id,
        report.groups.len(),
        report.cli_version
    );
    for g in &report.groups {
        println!(
            "  Group: {} ({} buckets) — {:?}",
            g.group_name,
            g.buckets.len(),
            g.group_description
        );
    }
}

/// Live read-only smoke test against the real local `agy` binary.
/// Explicitly ignored in default `cargo test`; run with:
/// `cargo test --test quota_monitor_tests live_agy_cli_read_only_poll -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn live_agy_cli_read_only_poll() {
    let runner = Arc::new(TokioCommandRunner);
    let adapter = AgyAdapter::new(runner, None);

    let version = adapter
        .check_available()
        .await
        .expect("local agy --version should succeed");
    println!("Verified local agy version: {version}");

    let report = adapter
        .poll_active(None)
        .await
        .expect("local read-only agy poll should succeed");

    assert_eq!(report.provider_id, "agy");
    assert!(!report.verified_account_id.is_empty());
    assert!(!report.groups.is_empty());
    println!(
        "Live poll verified: account={}, groups={}, cli_version={:?}",
        report.verified_account_id,
        report.groups.len(),
        report.cli_version
    );
    for g in &report.groups {
        println!("  Group: {} ({} buckets)", g.group_name, g.buckets.len());
    }
}
