use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;
use uuid::Uuid;

use crate::domain::models::{
    Account, AccountInput, AppSettings, QuotaSnapshot, VerifiedUsageReport, WindowKind,
};

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Database lock poisoned")]
    LockPoisoned,
    #[error("Invalid input: {0}")]
    InvalidInput(String),
}

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS accounts (
                id TEXT PRIMARY KEY,
                provider_id TEXT NOT NULL DEFAULT 'agy',
                display_name TEXT NOT NULL,
                verified_account_id TEXT NOT NULL,
                email TEXT,
                profile_ref TEXT,
                monitoring_enabled INTEGER NOT NULL DEFAULT 1,
                is_currently_active INTEGER NOT NULL DEFAULT 0,
                last_active_at_utc TEXT,
                last_synced_at_utc TEXT,
                last_error TEXT,
                notify_on_5h_reset INTEGER NOT NULL DEFAULT 1,
                notify_on_weekly_reset INTEGER NOT NULL DEFAULT 1,
                notify_on_available INTEGER NOT NULL DEFAULT 1,
                notify_on_low_quota INTEGER NOT NULL DEFAULT 1,
                notify_on_monitoring_error INTEGER NOT NULL DEFAULT 1,
                notify_on_stale INTEGER NOT NULL DEFAULT 0,
                created_at_utc TEXT NOT NULL,
                updated_at_utc TEXT NOT NULL,
                UNIQUE(provider_id, verified_account_id)
            );

            CREATE TABLE IF NOT EXISTS quota_snapshots (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                provider_id TEXT NOT NULL DEFAULT 'agy',
                model_group TEXT NOT NULL,
                model_group_description TEXT,
                five_hour_remaining_pct REAL,
                five_hour_reset_at_utc TEXT,
                weekly_remaining_pct REAL,
                weekly_reset_at_utc TEXT,
                collected_at_utc TEXT NOT NULL,
                data_source TEXT NOT NULL,
                data_source_version TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_snapshots_account_group_time
                ON quota_snapshots(account_id, model_group, collected_at_utc DESC);

            CREATE INDEX IF NOT EXISTS idx_snapshots_collected_at
                ON quota_snapshots(collected_at_utc DESC);

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL,
                updated_at_utc TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS notification_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                event_type TEXT NOT NULL,
                dedupe_key TEXT NOT NULL,
                fired_at_utc TEXT NOT NULL,
                UNIQUE(dedupe_key)
            );
            ",
        )?;
        Ok(())
    }

    pub fn list_table_columns(&self, table_name: &str) -> Result<Vec<String>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let sql = format!("PRAGMA table_info({table_name})");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
        let mut cols = Vec::new();
        for c in rows {
            cols.push(c?);
        }
        Ok(cols)
    }

    pub fn list_accounts(&self) -> Result<Vec<Account>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT id, provider_id, display_name, verified_account_id, email, profile_ref,
                    monitoring_enabled, is_currently_active, last_active_at_utc, last_synced_at_utc,
                    last_error, notify_on_5h_reset, notify_on_weekly_reset, notify_on_available,
                    notify_on_low_quota, notify_on_monitoring_error, notify_on_stale,
                    created_at_utc, updated_at_utc
             FROM accounts
             ORDER BY is_currently_active DESC, display_name COLLATE NOCASE ASC",
        )?;
        let rows = stmt.query_map([], map_account_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_account(&self, id: &str) -> Result<Option<Account>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.query_row(
            "SELECT id, provider_id, display_name, verified_account_id, email, profile_ref,
                    monitoring_enabled, is_currently_active, last_active_at_utc, last_synced_at_utc,
                    last_error, notify_on_5h_reset, notify_on_weekly_reset, notify_on_available,
                    notify_on_low_quota, notify_on_monitoring_error, notify_on_stale,
                    created_at_utc, updated_at_utc
             FROM accounts WHERE id = ?1",
            params![id],
            map_account_row,
        )
        .optional()
        .map_err(StorageError::from)
    }

    pub fn upsert_account(&self, input: AccountInput) -> Result<Account, StorageError> {
        let verified_id = input.verified_account_id.trim().to_lowercase();
        let display_name = input.display_name.trim().to_string();
        let provider_id = if input.provider_id.trim().is_empty() {
            "agy".to_string()
        } else {
            input.provider_id.trim().to_lowercase()
        };

        if verified_id.is_empty() {
            return Err(StorageError::InvalidInput(
                "Account identifier (email) is required".to_string(),
            ));
        }
        if display_name.is_empty() {
            return Err(StorageError::InvalidInput(
                "Display name is required".to_string(),
            ));
        }

        let email = input
            .email
            .map(|e| e.trim().to_lowercase())
            .filter(|e| !e.is_empty())
            .or_else(|| {
                if verified_id.contains('@') {
                    Some(verified_id.clone())
                } else {
                    None
                }
            });

        let profile_ref = input
            .profile_ref
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty());

        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;

        let id = if let Some(existing_id) = input.id.filter(|s| !s.trim().is_empty()) {
            conn.execute(
                "UPDATE accounts SET
                    provider_id = ?2,
                    display_name = ?3,
                    verified_account_id = ?4,
                    email = ?5,
                    profile_ref = ?6,
                    monitoring_enabled = ?7,
                    notify_on_5h_reset = ?8,
                    notify_on_weekly_reset = ?9,
                    notify_on_available = ?10,
                    notify_on_low_quota = ?11,
                    notify_on_monitoring_error = ?12,
                    notify_on_stale = ?13,
                    updated_at_utc = ?14
                 WHERE id = ?1",
                params![
                    existing_id,
                    provider_id,
                    display_name,
                    verified_id,
                    email,
                    profile_ref,
                    bool_to_int(input.monitoring_enabled),
                    bool_to_int(input.notify_on_5h_reset),
                    bool_to_int(input.notify_on_weekly_reset),
                    bool_to_int(input.notify_on_available),
                    bool_to_int(input.notify_on_low_quota),
                    bool_to_int(input.notify_on_monitoring_error),
                    bool_to_int(input.notify_on_stale),
                    now,
                ],
            )?;
            existing_id
        } else {
            // Check if (provider_id, verified_account_id) already exists; if so update it cleanly.
            let existing: Option<String> = conn
                .query_row(
                    "SELECT id FROM accounts WHERE provider_id = ?1 AND verified_account_id = ?2",
                    params![provider_id, verified_id],
                    |r| r.get(0),
                )
                .optional()?;

            if let Some(existing_id) = existing {
                conn.execute(
                    "UPDATE accounts SET
                        display_name = ?2,
                        email = ?3,
                        profile_ref = ?4,
                        monitoring_enabled = ?5,
                        notify_on_5h_reset = ?6,
                        notify_on_weekly_reset = ?7,
                        notify_on_available = ?8,
                        notify_on_low_quota = ?9,
                        notify_on_monitoring_error = ?10,
                        notify_on_stale = ?11,
                        updated_at_utc = ?12
                     WHERE id = ?1",
                    params![
                        existing_id,
                        display_name,
                        email,
                        profile_ref,
                        bool_to_int(input.monitoring_enabled),
                        bool_to_int(input.notify_on_5h_reset),
                        bool_to_int(input.notify_on_weekly_reset),
                        bool_to_int(input.notify_on_available),
                        bool_to_int(input.notify_on_low_quota),
                        bool_to_int(input.notify_on_monitoring_error),
                        bool_to_int(input.notify_on_stale),
                        now,
                    ],
                )?;
                existing_id
            } else {
                let new_id = Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO accounts (
                        id, provider_id, display_name, verified_account_id, email, profile_ref,
                        monitoring_enabled, is_currently_active,
                        notify_on_5h_reset, notify_on_weekly_reset, notify_on_available,
                        notify_on_low_quota, notify_on_monitoring_error, notify_on_stale,
                        created_at_utc, updated_at_utc
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)",
                    params![
                        new_id,
                        provider_id,
                        display_name,
                        verified_id,
                        email,
                        profile_ref,
                        bool_to_int(input.monitoring_enabled),
                        bool_to_int(input.notify_on_5h_reset),
                        bool_to_int(input.notify_on_weekly_reset),
                        bool_to_int(input.notify_on_available),
                        bool_to_int(input.notify_on_low_quota),
                        bool_to_int(input.notify_on_monitoring_error),
                        bool_to_int(input.notify_on_stale),
                        now,
                    ],
                )?;
                new_id
            }
        };

        drop(conn);
        self.get_account(&id)?
            .ok_or_else(|| StorageError::InvalidInput("Account vanished after upsert".to_string()))
    }

    pub fn delete_account(&self, id: &str) -> Result<(), StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute("DELETE FROM accounts WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Transactional write of a verified CLI poll:
    /// - Auto-registers the account if not yet present
    /// - Marks this account as `is_currently_active = 1` and other accounts of the same provider as `0`
    /// - Inserts one `quota_snapshots` row per independent model group
    pub fn record_verified_poll(
        &self,
        report: &VerifiedUsageReport,
    ) -> Result<Account, StorageError> {
        let verified_id = report.verified_account_id.trim().to_lowercase();
        let now = Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let tx = conn.transaction()?;

        let existing: Option<(String, bool)> = tx
            .query_row(
                "SELECT id, monitoring_enabled FROM accounts
                 WHERE provider_id = ?1 AND verified_account_id = ?2",
                params![report.provider_id, verified_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0)),
            )
            .optional()?;

        let (account_id, monitoring_enabled) = match existing {
            Some((id, enabled)) => (id, enabled),
            None => {
                let new_id = Uuid::new_v4().to_string();
                let default_name = default_display_name(&verified_id);
                tx.execute(
                    "INSERT INTO accounts (
                        id, provider_id, display_name, verified_account_id, email, profile_ref,
                        monitoring_enabled, is_currently_active, last_active_at_utc, last_synced_at_utc,
                        created_at_utc, updated_at_utc
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 1, ?7, ?7, ?8, ?8)",
                    params![
                        new_id,
                        report.provider_id,
                        default_name,
                        verified_id,
                        report.email,
                        report.profile_ref,
                        report.collected_at_utc,
                        now,
                    ],
                )?;
                (new_id, true)
            }
        };

        // Only host polls (profile_ref IS NULL) mark other host accounts inactive.
        // Isolated container accounts (profile_ref IS NOT NULL) stay independently active.
        if report.profile_ref.is_none() {
            tx.execute(
                "UPDATE accounts SET is_currently_active = 0
                 WHERE provider_id = ?1 AND id != ?2 AND (profile_ref IS NULL OR profile_ref = '')",
                params![report.provider_id, account_id],
            )?;
        }

        if monitoring_enabled {
            tx.execute(
                "UPDATE accounts SET
                    is_currently_active = 1,
                    last_active_at_utc = ?2,
                    last_synced_at_utc = ?2,
                    last_error = NULL,
                    email = COALESCE(?3, email),
                    profile_ref = COALESCE(?4, profile_ref),
                    updated_at_utc = ?5
                 WHERE id = ?1",
                params![
                    account_id,
                    report.collected_at_utc,
                    report.email,
                    report.profile_ref,
                    now
                ],
            )?;

            let data_source = format!("{}-cli", report.provider_id);
            for group in &report.groups {
                let mut five_hour_pct: Option<f64> = None;
                let mut five_hour_reset: Option<String> = None;
                let mut weekly_pct: Option<f64> = None;
                let mut weekly_reset: Option<String> = None;

                for bucket in &group.buckets {
                    let pct = (bucket.remaining_fraction * 100.0).clamp(0.0, 100.0);
                    match bucket.window_kind {
                        WindowKind::FiveHour => {
                            five_hour_pct = Some(pct);
                            five_hour_reset = bucket.reset_time_utc.clone();
                        }
                        WindowKind::Weekly => {
                            weekly_pct = Some(pct);
                            weekly_reset = bucket.reset_time_utc.clone();
                        }
                        WindowKind::Other(_) => {}
                    }
                }

                tx.execute(
                    "INSERT INTO quota_snapshots (
                        account_id, provider_id, model_group, model_group_description,
                        five_hour_remaining_pct, five_hour_reset_at_utc,
                        weekly_remaining_pct, weekly_reset_at_utc,
                        collected_at_utc, data_source, data_source_version
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        account_id,
                        report.provider_id,
                        group.group_name,
                        group.group_description,
                        five_hour_pct,
                        five_hour_reset,
                        weekly_pct,
                        weekly_reset,
                        report.collected_at_utc,
                        data_source,
                        report.cli_version,
                    ],
                )?;
            }
        } else {
            // Still update active marker so the UI reflects which CLI account is active
            tx.execute(
                "UPDATE accounts SET
                    is_currently_active = 1,
                    last_active_at_utc = ?2,
                    updated_at_utc = ?3
                 WHERE id = ?1",
                params![account_id, report.collected_at_utc, now],
            )?;
        }

        tx.commit()?;
        drop(conn);

        self.get_account(&account_id)?
            .ok_or_else(|| StorageError::InvalidInput("Account missing after poll".to_string()))
    }

    pub fn clear_active_for_provider(
        &self,
        provider_id: &str,
        error_msg: Option<&str>,
    ) -> Result<(), StorageError> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "UPDATE accounts SET is_currently_active = 0, last_error = COALESCE(?2, last_error), updated_at_utc = ?3
             WHERE provider_id = ?1 AND is_currently_active = 1 AND (profile_ref IS NULL OR profile_ref = '')",
            params![provider_id, error_msg, now],
        )?;
        Ok(())
    }

    pub fn record_poll_error(
        &self,
        provider_id: &str,
        error_msg: &str,
    ) -> Result<(), StorageError> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "UPDATE accounts SET last_error = ?2, updated_at_utc = ?3
             WHERE provider_id = ?1 AND is_currently_active = 1 AND (profile_ref IS NULL OR profile_ref = '')",
            params![provider_id, error_msg, now],
        )?;
        Ok(())
    }

    pub fn record_account_poll_error(
        &self,
        account_id: &str,
        error_msg: &str,
    ) -> Result<(), StorageError> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "UPDATE accounts SET last_error = ?2, updated_at_utc = ?3 WHERE id = ?1",
            params![account_id, error_msg, now],
        )?;
        Ok(())
    }

    pub fn clear_account_error_and_activate(
        &self,
        account_id: &str,
        verified_email: Option<&str>,
    ) -> Result<(), StorageError> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "UPDATE accounts SET
                last_error = NULL,
                is_currently_active = 1,
                email = COALESCE(?2, email),
                updated_at_utc = ?3
             WHERE id = ?1",
            params![account_id, verified_email, now],
        )?;
        Ok(())
    }

    /// Returns `(latest_per_group, previous_per_group)` for an account.
    pub fn latest_and_previous_snapshots_for_account(
        &self,
        account_id: &str,
    ) -> Result<(Vec<QuotaSnapshot>, HashMap<String, QuotaSnapshot>), StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT id, account_id, provider_id, model_group, model_group_description,
                    five_hour_remaining_pct, five_hour_reset_at_utc,
                    weekly_remaining_pct, weekly_reset_at_utc,
                    collected_at_utc, data_source, data_source_version
             FROM quota_snapshots
             WHERE account_id = ?1
             ORDER BY collected_at_utc DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![account_id], map_snapshot_row)?;

        let mut latest_map: HashMap<String, QuotaSnapshot> = HashMap::new();
        let mut prev_map: HashMap<String, QuotaSnapshot> = HashMap::new();

        for r in rows {
            let snap = r?;
            if !latest_map.contains_key(&snap.model_group) {
                latest_map.insert(snap.model_group.clone(), snap);
            } else if !prev_map.contains_key(&snap.model_group) {
                prev_map.insert(snap.model_group.clone(), snap);
            }
        }

        let mut latest: Vec<QuotaSnapshot> = latest_map.into_values().collect();
        latest.sort_by(|a, b| a.model_group.cmp(&b.model_group));
        Ok((latest, prev_map))
    }

    pub fn count_snapshots(&self) -> Result<i64, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let count: i64 =
            conn.query_row("SELECT COUNT(*) FROM quota_snapshots", [], |r| r.get(0))?;
        Ok(count)
    }

    pub fn prune_old_snapshots(
        &self,
        retention_days: i64,
        now: DateTime<Utc>,
    ) -> Result<usize, StorageError> {
        let cutoff = (now - Duration::days(retention_days)).to_rfc3339();
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        // Never delete the single latest snapshot per (account_id, model_group) even if older than 30 days,
        // so inactive accounts don't lose their last known state.
        let deleted = conn.execute(
            "DELETE FROM quota_snapshots
             WHERE collected_at_utc < ?1
               AND id NOT IN (
                   SELECT MAX(id) FROM quota_snapshots GROUP BY account_id, model_group
               )",
            params![cutoff],
        )?;
        Ok(deleted)
    }

    pub fn get_settings(&self) -> Result<AppSettings, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;

        let mut settings = AppSettings::default();
        for r in rows {
            let (k, v) = r?;
            match k.as_str() {
                "polling_interval_secs" => {
                    if let Ok(n) = v.parse::<u64>() {
                        settings.polling_interval_secs = n;
                    }
                }
                "stale_threshold_secs" => {
                    if let Ok(n) = v.parse::<u64>() {
                        settings.stale_threshold_secs = n;
                    }
                }
                "agy_binary_path" => {
                    settings.agy_binary_path = if v.trim().is_empty() { None } else { Some(v) };
                }
                "codex_binary_path" => {
                    settings.codex_binary_path = if v.trim().is_empty() { None } else { Some(v) };
                }
                "theme" => {
                    settings.theme = v;
                }
                "start_at_login" => {
                    settings.start_at_login = v == "true";
                }
                "notifications_enabled" => {
                    settings.notifications_enabled = v == "true";
                }
                _ => {}
            }
        }
        Ok(settings.sanitized())
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<AppSettings, StorageError> {
        let clean = settings.clone().sanitized();
        let now = Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let tx = conn.transaction()?;

        let pairs: [(&str, String); 7] = [
            ("polling_interval_secs", clean.polling_interval_secs.to_string()),
            ("stale_threshold_secs", clean.stale_threshold_secs.to_string()),
            (
                "agy_binary_path",
                clean.agy_binary_path.clone().unwrap_or_default(),
            ),
            (
                "codex_binary_path",
                clean.codex_binary_path.clone().unwrap_or_default(),
            ),
            ("theme", clean.theme.clone()),
            ("start_at_login", clean.start_at_login.to_string()),
            (
                "notifications_enabled",
                clean.notifications_enabled.to_string(),
            ),
        ];

        for (k, v) in pairs {
            tx.execute(
                "INSERT INTO settings (key, value, updated_at_utc)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at_utc = excluded.updated_at_utc",
                params![k, v, now],
            )?;
        }

        tx.commit()?;
        Ok(clean)
    }

    pub fn has_notification_fired(&self, dedupe_key: &str) -> Result<bool, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM notification_events WHERE dedupe_key = ?1",
                params![dedupe_key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(exists.is_some())
    }

    pub fn record_notification_fired(
        &self,
        account_id: &str,
        event_type: &str,
        dedupe_key: &str,
        now: DateTime<Utc>,
    ) -> Result<bool, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let rows = conn.execute(
            "INSERT OR IGNORE INTO notification_events (account_id, event_type, dedupe_key, fired_at_utc)
             VALUES (?1, ?2, ?3, ?4)",
            params![account_id, event_type, dedupe_key, now.to_rfc3339()],
        )?;
        Ok(rows > 0)
    }
}

fn bool_to_int(v: bool) -> i64 {
    if v { 1 } else { 0 }
}

fn default_display_name(verified_id: &str) -> String {
    verified_id
        .split('@')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(verified_id)
        .to_string()
}

fn map_account_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Account> {
    Ok(Account {
        id: row.get(0)?,
        provider_id: row.get(1)?,
        display_name: row.get(2)?,
        verified_account_id: row.get(3)?,
        email: row.get(4)?,
        profile_ref: row.get(5)?,
        monitoring_enabled: row.get::<_, i64>(6)? != 0,
        is_currently_active: row.get::<_, i64>(7)? != 0,
        last_active_at_utc: row.get(8)?,
        last_synced_at_utc: row.get(9)?,
        last_error: row.get(10)?,
        notify_on_5h_reset: row.get::<_, i64>(11)? != 0,
        notify_on_weekly_reset: row.get::<_, i64>(12)? != 0,
        notify_on_available: row.get::<_, i64>(13)? != 0,
        notify_on_low_quota: row.get::<_, i64>(14)? != 0,
        notify_on_monitoring_error: row.get::<_, i64>(15)? != 0,
        notify_on_stale: row.get::<_, i64>(16)? != 0,
        created_at_utc: row.get(17)?,
        updated_at_utc: row.get(18)?,
    })
}

fn map_snapshot_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<QuotaSnapshot> {
    Ok(QuotaSnapshot {
        id: row.get(0)?,
        account_id: row.get(1)?,
        provider_id: row.get(2)?,
        model_group: row.get(3)?,
        model_group_description: row.get(4)?,
        five_hour_remaining_pct: row.get(5)?,
        five_hour_reset_at_utc: row.get(6)?,
        weekly_remaining_pct: row.get(7)?,
        weekly_reset_at_utc: row.get(8)?,
        collected_at_utc: row.get(9)?,
        data_source: row.get(10)?,
        data_source_version: row.get(11)?,
    })
}
