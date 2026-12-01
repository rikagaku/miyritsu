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
    Punishment, PunishmentType, User,
};
use super::repository::{
    CommandPermissionRepository, FeedbackRepository, GuildRepository, PresetRepository,
    PunishmentRepository, UserRepository,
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

#[async_trait]
impl GuildRepository for SqliteGuildRepository {
    async fn upsert(&self, id: &str, name: &str) -> Result<Guild, BotErr> {
        sqlx::query(
            "INSERT INTO guilds (id, name) VALUES (?1, ?2)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name",
        )
        .bind(id)
        .bind(name)
        .execute(&self.pool)
        .await?;

        Ok(Guild {
            id: id.to_string(),
            name: name.to_string(),
            log_channel_id: None,
        })
    }

    async fn find(&self, id: &str) -> Result<Option<Guild>, BotErr> {
        let row = sqlx::query("SELECT id, name, log_channel_id FROM guilds WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.map(|row| Guild {
            id: row.get("id"),
            name: row.get("name"),
            log_channel_id: row.get("log_channel_id"),
        }))
    }

    async fn set_log_channel(&self, id: &str, channel_id: Option<&str>) -> Result<(), BotErr> {
        ensure_guild(&self.pool, id).await?;

        sqlx::query("UPDATE guilds SET log_channel_id = ?2 WHERE id = ?1")
            .bind(id)
            .bind(channel_id)
            .execute(&self.pool)
            .await?;

        Ok(())
    }
}

#[async_trait]
impl UserRepository for SqliteUserRepository {
    async fn upsert(&self, id: &str, is_moderator: bool) -> Result<User, BotErr> {
        sqlx::query(
            "INSERT INTO users (id, is_moderator) VALUES (?1, ?2)
             ON CONFLICT(id) DO UPDATE SET is_moderator = excluded.is_moderator",
        )
        .bind(id)
        .bind(is_moderator as i64)
        .execute(&self.pool)
        .await?;

        Ok(User {
            id: id.to_string(),
            is_moderator,
        })
    }

    async fn find(&self, id: &str) -> Result<Option<User>, BotErr> {
        let row = sqlx::query("SELECT id, is_moderator FROM users WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.map(|row| User {
            id: row.get("id"),
            is_moderator: row.get::<i64, _>("is_moderator") != 0,
        }))
    }
}

fn row_to_punishment(row: &sqlx::sqlite::SqliteRow) -> Punishment {
    Punishment {
        case: row.get("case_number"),
        guild_id: row.get("guild_id"),
        user_id: row.get("user_id"),
        moderator_id: row.get("moderator_id"),
        kind: kind_from_str(&row.get::<String, _>("kind")),
        reason: row.get("reason"),
        created_at: from_millis(row.get("created_at")),
        expires_at: from_millis(row.get("expires_at")),
        undone: row.get::<i64, _>("undone") != 0,
    }
}

#[async_trait]
impl PunishmentRepository for SqlitePunishmentRepository {
    async fn add(&self, punishment: NewPunishment) -> Result<Punishment, BotErr> {
        // Ensure the guild exists so the foreign key holds.
        sqlx::query("INSERT OR IGNORE INTO guilds (id, name) VALUES (?1, '')")
            .bind(&punishment.guild_id)
            .execute(&self.pool)
            .await?;

        let mut tx = self.pool.begin().await?;

        // Atomic case allocation: the aggregated MAX runs inside the write
        // transaction, so concurrent inserts cannot take the same number.
        let next_case: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(case_number), 0) + 1 FROM punishments WHERE guild_id = ?1",
        )
        .bind(&punishment.guild_id)
        .fetch_one(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO punishments
                (case_number, guild_id, user_id, moderator_id, kind, reason, created_at, expires_at, undone)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
        )
        .bind(next_case)
        .bind(&punishment.guild_id)
        .bind(&punishment.user_id)
        .bind(&punishment.moderator_id)
        .bind(punishment.kind.to_string())
        .bind(&punishment.reason)
        .bind(to_millis(punishment.created_at))
        .bind(to_millis(punishment.expires_at))
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;

        Ok(Punishment {
            case: next_case,
            guild_id: punishment.guild_id,
            user_id: punishment.user_id,
            moderator_id: punishment.moderator_id,
            kind: punishment.kind,
            reason: punishment.reason,
            created_at: punishment.created_at,
            expires_at: punishment.expires_at,
            undone: false,
        })
    }

    async fn find(&self, guild_id: &str, case: i64) -> Result<Option<Punishment>, BotErr> {
        let row = sqlx::query("SELECT * FROM punishments WHERE guild_id = ?1 AND case_number = ?2")
            .bind(guild_id)
            .bind(case)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.as_ref().map(row_to_punishment))
    }

    async fn list_by_user(&self, guild_id: &str, user_id: &str) -> Result<Vec<Punishment>, BotErr> {
        let rows = sqlx::query(
            "SELECT * FROM punishments WHERE guild_id = ?1 AND user_id = ?2 ORDER BY case_number ASC",
        )
        .bind(guild_id)
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.iter().map(row_to_punishment).collect())
    }

    async fn list_by_guild(&self, guild_id: &str) -> Result<Vec<Punishment>, BotErr> {
        let rows =
            sqlx::query("SELECT * FROM punishments WHERE guild_id = ?1 ORDER BY case_number ASC")
                .bind(guild_id)
                .fetch_all(&self.pool)
                .await?;

        Ok(rows.iter().map(row_to_punishment).collect())
    }

    async fn undo(&self, guild_id: &str, case: i64) -> Result<(), BotErr> {
        sqlx::query("UPDATE punishments SET undone = 1 WHERE guild_id = ?1 AND case_number = ?2")
            .bind(guild_id)
            .bind(case)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn edit_reason(&self, guild_id: &str, case: i64, reason: &str) -> Result<(), BotErr> {
        sqlx::query("UPDATE punishments SET reason = ?3 WHERE guild_id = ?1 AND case_number = ?2")
            .bind(guild_id)
            .bind(case)
            .bind(reason)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn set_case_message(&self, message: CaseMessage) -> Result<(), BotErr> {
        ensure_guild(&self.pool, &message.guild_id).await?;

        sqlx::query(
            "INSERT INTO case_messages (guild_id, case_number, channel_id, message_id)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(guild_id, case_number) DO UPDATE SET
                 channel_id = excluded.channel_id,
                 message_id = excluded.message_id",
        )
        .bind(&message.guild_id)
        .bind(message.case)
        .bind(&message.channel_id)
        .bind(&message.message_id)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn case_message(&self, guild_id: &str, case: i64) -> Result<Option<CaseMessage>, BotErr> {
        let row = sqlx::query(
            "SELECT guild_id, case_number, channel_id, message_id
             FROM case_messages WHERE guild_id = ?1 AND case_number = ?2",
        )
        .bind(guild_id)
        .bind(case)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|row| CaseMessage {
            guild_id: row.get("guild_id"),
            case: row.get("case_number"),
            channel_id: row.get("channel_id"),
            message_id: row.get("message_id"),
        }))
    }
}

#[async_trait]
impl CommandPermissionRepository for SqliteCommandPermissionRepository {
    async fn ensure(&self, guild_id: &str, commands: &[&str]) -> Result<(), BotErr> {
        ensure_guild(&self.pool, guild_id).await?;

        for command in commands {
            sqlx::query(
                "INSERT OR IGNORE INTO command_permissions
                    (guild_id, command_name, allowed, min_viewer)
                 VALUES (?1, ?2, 'private', 'private')",
            )
            .bind(guild_id)
            .bind(command)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    async fn get(
        &self,
        guild_id: &str,
        command_name: &str,
    ) -> Result<Option<CommandPermission>, BotErr> {
        let row = sqlx::query(
            "SELECT guild_id, command_name, allowed, min_viewer
             FROM command_permissions WHERE guild_id = ?1 AND command_name = ?2",
        )
        .bind(guild_id)
        .bind(command_name)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|row| CommandPermission {
            guild_id: row.get("guild_id"),
            command_name: row.get("command_name"),
            allowed: row.get("allowed"),
            min_viewer: row.get("min_viewer"),
        }))
    }

    async fn list(&self, guild_id: &str) -> Result<Vec<CommandPermission>, BotErr> {
        let rows = sqlx::query(
            "SELECT guild_id, command_name, allowed, min_viewer
             FROM command_permissions WHERE guild_id = ?1",
        )
        .bind(guild_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .iter()
            .map(|row| CommandPermission {
                guild_id: row.get("guild_id"),
                command_name: row.get("command_name"),
                allowed: row.get("allowed"),
                min_viewer: row.get("min_viewer"),
            })
            .collect())
    }

    async fn set_allowed(
        &self,
        guild_id: &str,
        command_name: &str,
        allowed: &str,
    ) -> Result<(), BotErr> {
        sqlx::query(
            "UPDATE command_permissions SET allowed = ?3
             WHERE guild_id = ?1 AND command_name = ?2",
        )
        .bind(guild_id)
        .bind(command_name)
        .bind(allowed)
        .execute(&self.pool)
        .await?;

        Ok(())
    }
}

fn row_to_preset(row: &sqlx::sqlite::SqliteRow) -> AutoReportPreset {
    let already_reported: String = row.get("already_reported");
    AutoReportPreset {
        id: row.get("id"),
        guild_id: row.get("guild_id"),
        name: row.get("name"),
        kind: row.get::<String, _>("kind").parse().unwrap_or_default(),
        chat_id: row.get("chat_id"),
        log_chat_id: row.get("log_chat_id"),
        emoji: row.get("emoji"),
        emoji_id: row.get("emoji_id"),
        custom_emoji: row.get::<i64, _>("custom_emoji") != 0,
        react_new_messages: row.get::<i64, _>("react_new_messages") != 0,
        already_reported: serde_json::from_str(&already_reported).unwrap_or_default(),
    }
}

#[async_trait]
impl PresetRepository for SqlitePresetRepository {
    async fn create(&self, preset: AutoReportPreset) -> Result<AutoReportPreset, BotErr> {
        ensure_guild(&self.pool, &preset.guild_id).await?;

        let reported =
            serde_json::to_string(&preset.already_reported).unwrap_or_else(|_| "[]".into());

        sqlx::query(
            "INSERT INTO auto_report_presets
                (id, guild_id, name, kind, chat_id, log_chat_id, emoji, emoji_id,
                 custom_emoji, react_new_messages, already_reported)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .bind(&preset.id)
        .bind(&preset.guild_id)
        .bind(&preset.name)
        .bind(preset.kind.to_string())
        .bind(&preset.chat_id)
        .bind(&preset.log_chat_id)
        .bind(&preset.emoji)
        .bind(&preset.emoji_id)
        .bind(preset.custom_emoji as i64)
        .bind(preset.react_new_messages as i64)
        .bind(&reported)
        .execute(&self.pool)
        .await?;

        Ok(preset)
    }

    async fn list(&self, guild_id: &str) -> Result<Vec<AutoReportPreset>, BotErr> {
        let rows =
            sqlx::query("SELECT * FROM auto_report_presets WHERE guild_id = ?1 ORDER BY name ASC")
                .bind(guild_id)
                .fetch_all(&self.pool)
                .await?;

        Ok(rows.iter().map(row_to_preset).collect())
    }

    async fn delete(&self, guild_id: &str, name: &str) -> Result<(), BotErr> {
        sqlx::query("DELETE FROM auto_report_presets WHERE guild_id = ?1 AND name = ?2")
            .bind(guild_id)
            .bind(name)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn mark_reported(
        &self,
        guild_id: &str,
        name: &str,
        message_id: &str,
    ) -> Result<(), BotErr> {
        let row = sqlx::query(
            "SELECT already_reported FROM auto_report_presets WHERE guild_id = ?1 AND name = ?2",
        )
        .bind(guild_id)
        .bind(name)
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Err(BotErr::new(
                format!("preset `{name}` not found"),
                ErrorKind::NotFound,
                crate::handlers::error::ErrorOrigin::User,
            ));
        };

        let raw: String = row.get("already_reported");
        let mut reported: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        if !reported.iter().any(|id| id == message_id) {
            reported.push(message_id.to_string());
        }

        sqlx::query(
            "UPDATE auto_report_presets SET already_reported = ?3
             WHERE guild_id = ?1 AND name = ?2",
        )
        .bind(guild_id)
        .bind(name)
        .bind(serde_json::to_string(&reported).unwrap_or_else(|_| "[]".into()))
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn unmark_reported(
        &self,
        guild_id: &str,
        name: &str,
        message_id: &str,
    ) -> Result<bool, BotErr> {
        let row = sqlx::query(
            "SELECT already_reported FROM auto_report_presets WHERE guild_id = ?1 AND name = ?2",
        )
        .bind(guild_id)
        .bind(name)
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Err(BotErr::new(
                format!("preset `{name}` not found"),
                ErrorKind::NotFound,
                crate::handlers::error::ErrorOrigin::User,
            ));
        };

        let raw: String = row.get("already_reported");
        let mut reported: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        let before = reported.len();
        reported.retain(|id| id != message_id);

        if reported.len() == before {
            return Ok(false);
        }

        sqlx::query(
            "UPDATE auto_report_presets SET already_reported = ?3
             WHERE guild_id = ?1 AND name = ?2",
        )
        .bind(guild_id)
        .bind(name)
        .bind(serde_json::to_string(&reported).unwrap_or_else(|_| "[]".into()))
        .execute(&self.pool)
        .await?;

        Ok(true)
    }
}

#[async_trait]
impl FeedbackRepository for SqliteFeedbackRepository {
    async fn add(&self, feedback: NewFeedback) -> Result<Feedback, BotErr> {
        let id = uuid::Uuid::new_v4().to_string();

        // Feedback from DMs has no guild to reference (and no FK on this table).
        sqlx::query(
            "INSERT INTO feedback (id, guild_id, author_id, message, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(&id)
        .bind(&feedback.guild_id)
        .bind(&feedback.author_id)
        .bind(&feedback.message)
        .bind(to_millis(feedback.created_at))
        .execute(&self.pool)
        .await?;

        Ok(Feedback {
            id,
            guild_id: feedback.guild_id,
            author_id: feedback.author_id,
            message: feedback.message,
            created_at: feedback.created_at,
        })
    }

    async fn list(&self) -> Result<Vec<Feedback>, BotErr> {
        let rows = sqlx::query(
            "SELECT id, guild_id, author_id, message, created_at
             FROM feedback ORDER BY created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .iter()
            .map(|row| Feedback {
                id: row.get("id"),
                guild_id: row.get("guild_id"),
                author_id: row.get("author_id"),
                message: row.get("message"),
                created_at: from_millis(row.get("created_at")),
            })
            .collect())
    }
}

#[cfg(test)]
mod url_tests {
    use super::ensure_create_if_missing;

    #[test]
    fn appends_mode_rwc_when_missing() {
        assert_eq!(
            ensure_create_if_missing("sqlite://miyritsu.db"),
            "sqlite://miyritsu.db?mode=rwc"
        );
        assert_eq!(
            ensure_create_if_missing("sqlite:///app/data/miyritsu.db"),
            "sqlite:///app/data/miyritsu.db?mode=rwc"
        );
    }

    #[test]
    fn keeps_an_explicit_mode() {
        assert_eq!(
            ensure_create_if_missing("sqlite://db?mode=ro"),
            "sqlite://db?mode=ro"
        );
    }

    #[test]
    fn appends_with_ampersand_when_query_exists() {
        assert_eq!(
            ensure_create_if_missing("sqlite://db?cache=shared"),
            "sqlite://db?cache=shared&mode=rwc"
        );
    }

    #[test]
    fn leaves_in_memory_alone() {
        assert_eq!(
            ensure_create_if_missing("sqlite::memory:"),
            "sqlite::memory:"
        );
    }
}
