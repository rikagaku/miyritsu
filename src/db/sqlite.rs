//! SQLite implementation of the repository traits.
//!
//! Only this module knows about SQL. Every query lives here so a
//! Postgres adapter can be added without touching handlers.

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};
use sqlx::Row;
use std::path::PathBuf;

use super::domain::{
    AutoReportPreset, CaseMessage, CommandPermission, Feedback, Guild, NewFeedback, NewPunishment,
    NewThread, Punishment, PunishmentType, ThreadEdit, ThreadRecord, ThreadState, User,
};
use super::repository::{
    CaseTopicRepository, CommandPermissionRepository, FeedbackRepository, GuildRepository,
    PresetRepository, PunishmentRepository, ThreadRepository, UserRepository,
};
use crate::handlers::error::{BotErr, ErrorKind};

const SCHEMA: &str = include_str!("schema.sql");

/// Ensure SQLx will create the database file when it does not exist.
///
/// `SqliteConnectOptions::default()` has `create_if_missing = false`, so a
/// plain `sqlite://miyritsu.db` fails on first run. SQLite URIs accept a
/// `mode=rwc` query parameter, which we append when the caller did not set one.
fn ensure_create_if_missing(url: &str) -> String {
    if url.contains("mode=") || url.contains(":memory:") {
        return url.to_string();
    }

    let separator = if url.contains('?') { '&' } else { '?' };
    format!("{url}{separator}mode=rwc")
}

/// Extract the filesystem path from a SQLite connection URL.
///
/// Returns `None` for in-memory databases and non-file URLs.
fn sqlite_file_path(url: &str) -> Option<PathBuf> {
    if url.contains(":memory:") {
        return None;
    }
    let path_part = url.split('?').next().unwrap_or(url);
    let raw = path_part
        .strip_prefix("sqlite://")
        .or_else(|| path_part.strip_prefix("sqlite:"))?;
    if raw.is_empty() {
        return None;
    }
    Some(PathBuf::from(raw))
}

/// Create the database's parent directory if it does not exist.
///
/// `create_if_missing` creates the file, not missing directories; a path
/// like `/home/discloud/miyritsu.db` otherwise fails with SQLite error 14.
fn ensure_parent_directory(url: &str) -> Result<(), BotErr> {
    let Some(path) = sqlite_file_path(url) else {
        return Ok(());
    };
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    if parent.as_os_str().is_empty() || parent.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(parent).map_err(|e| {
        BotErr::new(
            format!(
                "failed to create database directory {}: {e}",
                parent.display()
            ),
            ErrorKind::Other,
            crate::handlers::error::ErrorOrigin::External,
        )
    })
}

/// Open the SQLite pool, apply PRAGMAs and create the schema.
pub async fn connect(url: &str) -> Result<SqlitePool, BotErr> {
    ensure_parent_directory(url)?;
    let url = ensure_create_if_missing(url);
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect(&url)
        .await
        .map_err(|e| {
            BotErr::new(
                e.to_string(),
                ErrorKind::Other,
                crate::handlers::error::ErrorOrigin::External,
            )
        })?;

    // WAL keeps readers from blocking writers, which matters for a bot.
    sqlx::query("PRAGMA journal_mode = WAL;")
        .execute(&pool)
        .await
        .ok();
    sqlx::query("PRAGMA foreign_keys = ON;")
        .execute(&pool)
        .await
        .ok();

    for statement in SCHEMA.split(';') {
        if statement.trim().is_empty() {
            continue;
        }
        sqlx::query(statement).execute(&pool).await.map_err(|e| {
            BotErr::new(
                e.to_string(),
                ErrorKind::Other,
                crate::handlers::error::ErrorOrigin::Internal,
            )
        })?;
    }

    migrate_guild_columns(&pool).await?;
    migrate_reported_messages(&pool).await?;
    migrate_reported_reporters(&pool).await?;

    Ok(pool)
}

/// Widen the reported-message key from message to (message, reporter) (#94).
///
/// Databases created before #94 keyed `reported_messages` by message only,
/// which allowed a single reporter per message. The rows are copied under a
/// placeholder reporter (the history predates per-reporter tracking) so the
/// counter keeps its magnitude.
async fn migrate_reported_reporters(pool: &SqlitePool) -> Result<(), BotErr> {
    let columns = sqlx::query("PRAGMA table_info(reported_messages)")
        .fetch_all(pool)
        .await?;
    if columns.is_empty()
        || columns
            .iter()
            .any(|row| row.get::<String, _>("name") == "reporter_id")
    {
        // Table missing (created fresh by the schema) or already migrated.
        return Ok(());
    }

    let rows = sqlx::query("SELECT guild_id, preset_name, message_id FROM reported_messages")
        .fetch_all(pool)
        .await?;

    sqlx::query("DROP TABLE reported_messages")
        .execute(pool)
        .await?;
    sqlx::query(
        "CREATE TABLE reported_messages (
            guild_id    TEXT NOT NULL,
            preset_name TEXT NOT NULL,
            message_id  TEXT NOT NULL,
            reporter_id TEXT NOT NULL DEFAULT '0',
            PRIMARY KEY (guild_id, preset_name, message_id, reporter_id),
            FOREIGN KEY (guild_id) REFERENCES guilds(id) ON DELETE CASCADE
        )",
    )
    .execute(pool)
    .await?;

    for row in &rows {
        ensure_guild(pool, &row.get::<String, _>("guild_id")).await?;
        sqlx::query(
            "INSERT OR IGNORE INTO reported_messages (guild_id, preset_name, message_id, reporter_id)
             VALUES (?1, ?2, ?3, '0')",
        )
        .bind(row.get::<String, _>("guild_id"))
        .bind(row.get::<String, _>("preset_name"))
        .bind(row.get::<String, _>("message_id"))
        .execute(pool)
        .await?;
    }

    Ok(())
}

/// Move reported-message tracking out of `auto_report_presets` (#87).
///
/// Older databases kept the reported message ids in a JSON array column.
/// The ids are backfilled into `reported_messages` (which the schema
/// creates) and the column is then dropped; a fresh database never had
/// the column, so the migration is a no-op there.
async fn migrate_reported_messages(pool: &SqlitePool) -> Result<(), BotErr> {
    let columns = sqlx::query("PRAGMA table_info(auto_report_presets)")
        .fetch_all(pool)
        .await?;
    let has_column = columns
        .iter()
        .any(|row| row.get::<String, _>("name") == "already_reported");

    if !has_column {
        return Ok(());
    }

    let presets = sqlx::query("SELECT guild_id, name, already_reported FROM auto_report_presets")
        .fetch_all(pool)
        .await?;

    for preset in &presets {
        let guild_id: String = preset.get("guild_id");
        let name: String = preset.get("name");
        let raw: String = preset.get("already_reported");
        let reported: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();

        for message_id in reported {
            ensure_guild(pool, &guild_id).await?;
            // The history predates per-reporter tracking (#94): the rows
            // land under the same placeholder reporter the migration uses.
            sqlx::query(
                "INSERT OR IGNORE INTO reported_messages (guild_id, preset_name, message_id, reporter_id)
                 VALUES (?1, ?2, ?3, '0')",
            )
            .bind(&guild_id)
            .bind(&name)
            .bind(&message_id)
            .execute(pool)
            .await?;
        }
    }

    sqlx::query("ALTER TABLE auto_report_presets DROP COLUMN already_reported")
        .execute(pool)
        .await?;

    Ok(())
}

/// Add nullable channel columns to guilds created before they existed.
///
/// `CREATE TABLE IF NOT EXISTS` does not alter an existing table, so a
/// database from an older version would miss the columns.
async fn migrate_guild_columns(pool: &SqlitePool) -> Result<(), BotErr> {
    const GUILD_COLUMNS: [(&str, &str); 2] = [
        (
            "log_channel_id",
            "ALTER TABLE guilds ADD COLUMN log_channel_id TEXT",
        ),
        (
            "pearl_channel_id",
            "ALTER TABLE guilds ADD COLUMN pearl_channel_id TEXT",
        ),
    ];

    let columns = sqlx::query("PRAGMA table_info(guilds)")
        .fetch_all(pool)
        .await?;

    for (name, migration) in GUILD_COLUMNS {
        let has_column = columns
            .iter()
            .any(|row| row.get::<String, _>("name") == name);

        if !has_column {
            sqlx::query(migration).execute(pool).await?;
        }
    }

    Ok(())
}

fn to_millis(dt: DateTime<Utc>) -> i64 {
    dt.timestamp_millis()
}

/// Ensure the guild row exists before inserting anything that references it.
///
/// `command_permissions`, `punishments` and `auto_report_presets` all carry a
/// foreign key to `guilds`, so inserting into them for an unknown guild fails
/// with `FOREIGN KEY constraint failed`.
async fn ensure_guild(pool: &SqlitePool, guild_id: &str) -> Result<(), BotErr> {
    sqlx::query("INSERT OR IGNORE INTO guilds (id, name) VALUES (?1, '')")
        .bind(guild_id)
        .execute(pool)
        .await?;
    Ok(())
}

fn from_millis(ms: i64) -> DateTime<Utc> {
    Utc.timestamp_millis_opt(ms).single().unwrap_or_default()
}

fn kind_from_str(value: &str) -> PunishmentType {
    value.parse().unwrap_or(PunishmentType::Warn)
}

/// SQLite adapter for guild records.
pub struct SqliteGuildRepository {
    pool: SqlitePool,
}

/// SQLite adapter for users.
pub struct SqliteUserRepository {
    pool: SqlitePool,
}

/// SQLite adapter for punishments.
pub struct SqlitePunishmentRepository {
    pool: SqlitePool,
}

/// SQLite adapter for command permissions.
pub struct SqliteCommandPermissionRepository {
    pool: SqlitePool,
}

/// SQLite adapter for presets.
pub struct SqlitePresetRepository {
    pool: SqlitePool,
}

/// SQLite adapter for feedback.
pub struct SqliteFeedbackRepository {
    pool: SqlitePool,
}

/// SQLite adapter for forum threads.
pub struct SqliteThreadRepository {
    pool: SqlitePool,
}

/// SQLite adapter for the case -> topic index.
pub struct SqliteCaseTopicRepository {
    pool: SqlitePool,
}

impl SqliteGuildRepository {
    /// Build the adapter over a shared connection pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

impl SqliteUserRepository {
    /// Build the adapter over a shared connection pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

impl SqlitePunishmentRepository {
    /// Build the adapter over a shared connection pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

impl SqliteCommandPermissionRepository {
    /// Build the adapter over a shared connection pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

impl SqlitePresetRepository {
    /// Build the adapter over a shared connection pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

impl SqliteFeedbackRepository {
    /// Build the adapter over a shared connection pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

impl SqliteThreadRepository {
    /// Build the adapter over a shared connection pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

impl SqliteCaseTopicRepository {
    /// Build the adapter over a shared connection pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

mod case_topic;
mod feedback;
mod guild;
mod permission;
mod preset;
mod punishment;
mod thread;
mod user;

#[cfg(test)]
mod url_tests;
