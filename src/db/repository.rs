#![allow(clippy::double_must_use)] // injected by #[async_trait]

//! Repository traits. Handlers depend only on these, never on SQL.
//!
//! Adding a Postgres backend means implementing these traits again;
//! no command or handler code needs to change.

use async_trait::async_trait;

use super::domain::{
    AutoReportPreset, CaseMessage, CommandPermission, Feedback, Guild, NewFeedback, NewPunishment,
    NewThread, Punishment, ThreadEdit, ThreadRecord, User,
};
use crate::handlers::error::BotErr;

/// Guild records (upsert on join, lookup by id).
#[async_trait]
pub trait GuildRepository: Send + Sync {
    /// Insert the guild or update its name.
    async fn upsert(&self, id: &str, name: &str) -> Result<Guild, BotErr>;
    async fn find(&self, id: &str) -> Result<Option<Guild>, BotErr>;
    /// Set (or clear, with `None`) the guild's log channel.
    async fn set_log_channel(&self, id: &str, channel_id: Option<&str>) -> Result<(), BotErr>;
    /// Set (or clear, with `None`) the guild's pearl channel (#76).
    async fn set_pearl_channel(&self, id: &str, channel_id: Option<&str>) -> Result<(), BotErr>;
}

/// Known Discord users.
#[async_trait]
pub trait UserRepository: Send + Sync {
    async fn upsert(&self, id: &str, is_moderator: bool) -> Result<User, BotErr>;
    async fn find(&self, id: &str) -> Result<Option<User>, BotErr>;
}

/// Moderation cases, with atomic case numbering.
#[async_trait]
pub trait PunishmentRepository: Send + Sync {
    /// Persist a new case, assigning the next case number for the guild atomically.
    async fn add(&self, punishment: NewPunishment) -> Result<Punishment, BotErr>;
    async fn find(&self, guild_id: &str, case: i64) -> Result<Option<Punishment>, BotErr>;
    async fn list_by_user(&self, guild_id: &str, user_id: &str) -> Result<Vec<Punishment>, BotErr>;
    async fn list_by_guild(&self, guild_id: &str) -> Result<Vec<Punishment>, BotErr>;
    /// Mark a case as undone. Idempotent.
    async fn undo(&self, guild_id: &str, case: i64) -> Result<(), BotErr>;
    /// Change the reason of an existing case.
    async fn edit_reason(&self, guild_id: &str, case: i64, reason: &str) -> Result<(), BotErr>;
    /// Remember the log message published for a case (one per case).
    async fn set_case_message(&self, message: CaseMessage) -> Result<(), BotErr>;
    /// The log message published for a case, if any.
    async fn case_message(&self, guild_id: &str, case: i64) -> Result<Option<CaseMessage>, BotErr>;
}

/// Per-guild command authorization.
#[async_trait]
pub trait CommandPermissionRepository: Send + Sync {
    /// Create the given commands for the guild if they don't exist yet (idempotent).
    async fn ensure(&self, guild_id: &str, commands: &[&str]) -> Result<(), BotErr>;
    async fn get(
        &self,
        guild_id: &str,
        command_name: &str,
    ) -> Result<Option<CommandPermission>, BotErr>;
    async fn list(&self, guild_id: &str) -> Result<Vec<CommandPermission>, BotErr>;
    /// Update the `allowed` (**exec**) value for an existing command permission.
    async fn set_allowed(
        &self,
        guild_id: &str,
        command_name: &str,
        allowed: &str,
    ) -> Result<(), BotErr>;
    /// Update the `min_viewer` (**read**) value for an existing command permission.
    async fn set_min_viewer(
        &self,
        guild_id: &str,
        command_name: &str,
        min_viewer: &str,
    ) -> Result<(), BotErr>;
}

/// Autoreport/autoemote presets, scoped per guild.
#[async_trait]
pub trait PresetRepository: Send + Sync {
    async fn create(&self, preset: AutoReportPreset) -> Result<AutoReportPreset, BotErr>;
    async fn list(&self, guild_id: &str) -> Result<Vec<AutoReportPreset>, BotErr>;
    async fn delete(&self, guild_id: &str, name: &str) -> Result<(), BotErr>;
    /// Atomically claim `message_id` as reported by a preset (#87).
    ///
    /// Returns `true` when this call claimed it (first writer wins) and
    /// `false` when it was already reported — the caller must not report
    /// again.
    async fn mark_reported(
        &self,
        guild_id: &str,
        name: &str,
        message_id: &str,
    ) -> Result<bool, BotErr>;
    /// Free a message so it can be reported again.
    ///
    /// Returns `true` when the message was in the list, `false` when it was
    /// not, so callers can tell "reverted" from "was not reported".
    async fn unmark_reported(
        &self,
        guild_id: &str,
        name: &str,
        message_id: &str,
    ) -> Result<bool, BotErr>;
    /// Move every reported message of `old_name` to `new_name`.
    ///
    /// Used when a preset is renamed so its history survives the edit.
    async fn move_reports(
        &self,
        guild_id: &str,
        old_name: &str,
        new_name: &str,
    ) -> Result<(), BotErr>;
    /// Drop every reported message of a preset (when it is removed).
    async fn clear_reports(&self, guild_id: &str, name: &str) -> Result<(), BotErr>;
    /// How many messages each preset has reported, by preset name.
    async fn report_counts(&self, guild_id: &str) -> Result<Vec<(String, u64)>, BotErr>;
}

/// User feedback about the bot.
#[async_trait]
pub trait FeedbackRepository: Send + Sync {
    /// Persist a piece of feedback, assigning it an id.
    async fn add(&self, feedback: NewFeedback) -> Result<Feedback, BotErr>;
    /// Every feedback entry, newest first.
    async fn list(&self) -> Result<Vec<Feedback>, BotErr>;
}

/// Forum threads tracked by the bot (#50).
#[async_trait]
pub trait ThreadRepository: Send + Sync {
    /// Index a new thread, assigning it a local id.
    ///
    /// Fails with `AlreadyExists` when the same Discord thread is indexed
    /// twice in the same guild.
    async fn create(&self, thread: NewThread) -> Result<ThreadRecord, BotErr>;
    /// A thread by its Discord thread id.
    async fn find(&self, guild_id: &str, thread_id: &str) -> Result<Option<ThreadRecord>, BotErr>;
    /// A thread by its local id.
    async fn get(&self, id: &str) -> Result<Option<ThreadRecord>, BotErr>;
    /// Every thread indexed for a forum channel, oldest first.
    async fn list_by_channel(
        &self,
        guild_id: &str,
        channel_id: &str,
    ) -> Result<Vec<ThreadRecord>, BotErr>;
    /// Every thread opened by a user in a forum channel, oldest first.
    async fn list_by_owner(
        &self,
        guild_id: &str,
        channel_id: &str,
        owner_id: &str,
    ) -> Result<Vec<ThreadRecord>, BotErr>;
    /// Apply a partial update. Returns the stored record, or `None` when the
    /// thread is not indexed.
    async fn update(
        &self,
        guild_id: &str,
        thread_id: &str,
        edit: ThreadEdit,
    ) -> Result<Option<ThreadRecord>, BotErr>;
    /// Remove a thread from the index. Returns whether it existed.
    async fn delete(&self, guild_id: &str, thread_id: &str) -> Result<bool, BotErr>;
}

/// Topic grouping for cases (#47).
#[async_trait]
pub trait CaseTopicRepository: Send + Sync {
    /// Attach a case to a topic, replacing any previous topic. Idempotent.
    async fn assign(&self, guild_id: &str, case: i64, topic: &str) -> Result<(), BotErr>;
    /// The topic a case belongs to, if any.
    async fn topic_of(&self, guild_id: &str, case: i64) -> Result<Option<String>, BotErr>;
    /// Every case in a topic, newest first.
    async fn cases_in_topic(&self, guild_id: &str, topic: &str) -> Result<Vec<Punishment>, BotErr>;
    /// Every topic that has at least one case, alphabetically.
    async fn list_topics(&self, guild_id: &str) -> Result<Vec<String>, BotErr>;
}

/// Bundles every repository so handlers receive a single object.
#[derive(Clone)]
pub struct Repositories {
    pub guilds: std::sync::Arc<dyn GuildRepository>,
    pub users: std::sync::Arc<dyn UserRepository>,
    pub punishments: std::sync::Arc<dyn PunishmentRepository>,
    pub permissions: std::sync::Arc<dyn CommandPermissionRepository>,
    pub presets: std::sync::Arc<dyn PresetRepository>,
    pub feedback: std::sync::Arc<dyn FeedbackRepository>,
    pub threads: std::sync::Arc<dyn ThreadRepository>,
    pub case_topics: std::sync::Arc<dyn CaseTopicRepository>,
}
