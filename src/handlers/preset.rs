//! Autoreport preset management.
//!
//! Presets describe where the bot reacts to messages and where reports go.
//! This handler owns validation and the lifecycle; persistence lives in the
//! repository layer.

use crate::{
    db::domain::{AutoReportPreset, PresetKind},
    db::repository::PresetRepository,
    handlers::error::{BotErr, ErrorKind},
};

/// Validated preset input coming from a slash command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPreset {
    pub kind: PresetKind,
    pub name: String,
    pub chat_id: String,
    pub log_chat_id: String,
    pub emoji: String,
    pub emoji_id: Option<String>,
    pub custom_emoji: bool,
}

/// Fields that can be changed when editing a preset.
#[derive(Debug, Clone, Default)]
pub struct PresetEdit {
    pub new_name: Option<String>,
    pub chat_id: Option<String>,
    pub log_chat_id: Option<String>,
    pub emoji: Option<String>,
    pub emoji_id: Option<String>,
    pub custom_emoji: Option<bool>,
}

const MAX_NAME_LEN: usize = 50;

/// Names may contain letters, digits and underscores, per the command help.
pub fn validate_name(name: &str) -> Result<(), BotErr> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err(BotErr::user(
            "preset names must be 1-50 characters",
            ErrorKind::InvalidValue,
        ));
    }

    if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return Err(BotErr::user(
            "preset names may only contain letters, numbers and underscores",
            ErrorKind::InvalidValue,
        ));
    }

    Ok(())
}

/// Validates and manages autonreport/autoemote presets.
pub struct PresetHandler {
    repository: std::sync::Arc<dyn PresetRepository>,
    guild_id: String,
}

impl PresetHandler {
    /// Build a handler scoped to a guild.
    pub fn new(
        repository: std::sync::Arc<dyn PresetRepository>,
        guild_id: impl Into<String>,
    ) -> Self {
        Self {
            repository,
            guild_id: guild_id.into(),
        }
    }

    /// All presets in the guild.
    pub async fn list(&self) -> Result<Vec<AutoReportPreset>, BotErr> {
        self.repository.list(&self.guild_id).await
    }

    /// A single preset by name.
    pub async fn find(&self, name: &str) -> Result<Option<AutoReportPreset>, BotErr> {
        Ok(self
            .repository
            .list(&self.guild_id)
            .await?
            .into_iter()
            .find(|preset| preset.name == name))
    }

    /// Presets of a given kind (report or emote).
    pub async fn list_kind(&self, kind: PresetKind) -> Result<Vec<AutoReportPreset>, BotErr> {
        Ok(self
            .repository
            .list(&self.guild_id)
            .await?
            .into_iter()
            .filter(|preset| preset.kind == kind)
            .collect())
    }

    /// The report preset that watches `chat_id`, if any.
    pub async fn find_report_by_chat(
        &self,
        chat_id: &str,
    ) -> Result<Option<AutoReportPreset>, BotErr> {
        Ok(self
            .repository
            .list(&self.guild_id)
            .await?
            .into_iter()
            .find(|preset| preset.kind == PresetKind::Report && preset.chat_id == chat_id))
    }

    /// Validate and persist a new preset.
    pub async fn create(&self, new: NewPreset) -> Result<AutoReportPreset, BotErr> {
        validate_name(&new.name)?;

        if new.chat_id == new.log_chat_id {
            return Err(BotErr::user(
                "the report channel must differ from the watched channel",
                ErrorKind::InvalidValue,
            ));
        }

        if self.find(&new.name).await?.is_some() {
            return Err(BotErr::user(
                format!("a preset named `{}` already exists", new.name),
                ErrorKind::AlreadyExists,
            ));
        }

        let preset = AutoReportPreset {
            id: uuid::Uuid::new_v4().to_string(),
            guild_id: self.guild_id.clone(),
            name: new.name,
            kind: new.kind,
            chat_id: new.chat_id,
            log_chat_id: new.log_chat_id,
            emoji: new.emoji,
            emoji_id: new.emoji_id,
            custom_emoji: new.custom_emoji,
            react_new_messages: true,
            already_reported: Vec::new(),
        };

        self.repository.create(preset).await
    }

    /// Apply changes to an existing preset.
    pub async fn edit(&self, name: &str, edit: PresetEdit) -> Result<AutoReportPreset, BotErr> {
        let mut preset = self.find(name).await?.ok_or_else(|| {
            BotErr::user(
                format!("preset `{name}` was not found"),
                ErrorKind::NotFound,
            )
        })?;

        if let Some(new_name) = edit.new_name {
            validate_name(&new_name)?;
            if new_name != name && self.find(&new_name).await?.is_some() {
                return Err(BotErr::user(
                    format!("a preset named `{new_name}` already exists"),
                    ErrorKind::AlreadyExists,
                ));
            }
            preset.name = new_name;
        }
        if let Some(chat_id) = edit.chat_id {
            preset.chat_id = chat_id;
        }
        if let Some(log_chat_id) = edit.log_chat_id {
            preset.log_chat_id = log_chat_id;
        }
        if let Some(emoji) = edit.emoji {
            preset.emoji = emoji;
        }
        if edit.emoji_id.is_some() {
            preset.emoji_id = edit.emoji_id;
        }
        if let Some(custom) = edit.custom_emoji {
            preset.custom_emoji = custom;
        }

        // Editing is a delete+create; keeps the repository surface small.
        self.repository.delete(&self.guild_id, name).await?;
        self.repository.create(preset).await
    }

    /// Delete a preset by name.
    pub async fn remove(&self, name: &str) -> Result<(), BotErr> {
        self.find(name).await?.ok_or_else(|| {
            BotErr::user(
                format!("preset `{name}` was not found"),
                ErrorKind::NotFound,
            )
        })?;
        self.repository.delete(&self.guild_id, name).await
    }

    /// Undo a report so the message can be reported again.
    ///
    /// Returns `true` when the message was reported and is now open again,
    /// `false` when it was not in the preset's report list.
    pub async fn revert_report(&self, name: &str, message_id: &str) -> Result<bool, BotErr> {
        self.find(name).await?.ok_or_else(|| {
            BotErr::user(
                format!("preset `{name}` was not found"),
                ErrorKind::NotFound,
            )
        })?;
        self.repository
            .unmark_reported(&self.guild_id, name, message_id)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_letters_numbers_and_underscores() {
        assert!(validate_name("report_1").is_ok());
        assert!(validate_name("ABC").is_ok());
    }

    #[test]
    fn rejects_spaces_symbols_and_empty_names() {
        assert!(validate_name("with space").is_err());
        assert!(validate_name("with-dash").is_err());
        assert!(validate_name("").is_err());
        assert!(validate_name(&"a".repeat(MAX_NAME_LEN + 1)).is_err());
    }
}
