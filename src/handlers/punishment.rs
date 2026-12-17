#![allow(dead_code)] // extra operations land with the remaining command ports

#[cfg(test)]
mod tests;

use chrono::{DateTime, Utc};
use serenity::all::{GuildId, UserId};

use crate::db::domain::{NewPunishment, Punishment, PunishmentType};
use crate::db::repository::PunishmentRepository;
use crate::handlers::error::BotErr;

/// Thin domain service over the punishment repository.
pub struct PunishmentHandler {
    pub guild_id: GuildId,
    pub repository: std::sync::Arc<dyn PunishmentRepository>,
}

impl PunishmentHandler {
    /// Build a handler scoped to a guild.
    pub fn new(guild_id: GuildId, repository: std::sync::Arc<dyn PunishmentRepository>) -> Self {
        Self {
            guild_id,
            repository,
        }
    }

    /// Add a punishment to a user.
    pub async fn add(
        &self,
        user_id: UserId,
        moderator_id: UserId,
        punishment_type: PunishmentType,
        reason: String,
        created_at: DateTime<Utc>,
        expires_at: DateTime<Utc>,
    ) -> Result<Punishment, BotErr> {
        self.repository
            .add(NewPunishment {
                guild_id: self.guild_id.to_string(),
                user_id: user_id.to_string(),
                moderator_id: moderator_id.to_string(),
                kind: punishment_type,
                reason,
                created_at,
                expires_at,
            })
            .await
    }

    /// Persist a fully built record, assigning the next case number.
    pub async fn add_record(&self, record: NewPunishment) -> Result<Punishment, BotErr> {
        self.repository
            .add(NewPunishment {
                guild_id: self.guild_id.to_string(),
                ..record
            })
            .await
    }

    /// Look up a case by number.
    pub async fn find(&self, case: i64) -> Result<Option<Punishment>, BotErr> {
        self.repository.find(&self.guild_id.to_string(), case).await
    }

    /// Every case affecting a user.
    pub async fn list_by_user(&self, user_id: UserId) -> Result<Vec<Punishment>, BotErr> {
        self.repository
            .list_by_user(&self.guild_id.to_string(), &user_id.to_string())
            .await
    }

    /// Every case in the guild.
    pub async fn list_by_guild(&self) -> Result<Vec<Punishment>, BotErr> {
        self.repository
            .list_by_guild(&self.guild_id.to_string())
            .await
    }

    /// Mark a case as undone.
    pub async fn undo(&self, case: i64) -> Result<(), BotErr> {
        self.repository.undo(&self.guild_id.to_string(), case).await
    }

    /// Change a case's reason.
    pub async fn edit_reason(&self, case: i64, reason: &str) -> Result<(), BotErr> {
        self.repository
            .edit_reason(&self.guild_id.to_string(), case, reason)
            .await
    }
}
