//! SQLite implementation of the repository traits.
//!
//! Only this module knows about SQL. Every query lives here so a
//! Postgres adapter can be added without touching handlers.

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};
use sqlx::Row;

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

/// Open the SQLite pool, apply PRAGMAs and create the schema.
pub async fn connect(url: &str) -> Result<SqlitePool, BotErr> {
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

    migrate_log_channel(&pool).await?;

    Ok(pool)
}

/// Add `guilds.log_channel_id` to databases created before the column existed.
///
/// `CREATE TABLE IF NOT EXISTS` does not alter an existing table, so a
/// database from an older version would miss the column.
async fn migrate_log_channel(pool: &SqlitePool) -> Result<(), BotErr> {
    let columns = sqlx::query("PRAGMA table_info(guilds)")
        .fetch_all(pool)
        .await?;

    let has_column = columns
        .iter()
        .any(|row| row.get::<String, _>("name") == "log_channel_id");

    if !has_column {
        sqlx::query("ALTER TABLE guilds ADD COLUMN log_channel_id TEXT")
            .execute(pool)
            .await?;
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
