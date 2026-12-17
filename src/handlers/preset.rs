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

/// The user-facing error for a missing preset.
fn not_found(name: &str) -> BotErr {
    BotErr::user(
        t!("error.preset.not_found", name = name).to_string(),
        ErrorKind::NotFound,
    )
}

/// Copy the plain (non-renaming) fields of an edit onto a preset.
fn apply_simple_fields(preset: &mut AutoReportPreset, edit: &PresetEdit) {
    if let Some(chat_id) = &edit.chat_id {
        preset.chat_id = chat_id.clone();
    }
    if let Some(log_chat_id) = &edit.log_chat_id {
        preset.log_chat_id = log_chat_id.clone();
    }
    if let Some(emoji) = &edit.emoji {
        preset.emoji = emoji.clone();
    }
    if edit.emoji_id.is_some() {
        preset.emoji_id = edit.emoji_id.clone();
    }
    if let Some(custom) = edit.custom_emoji {
        preset.custom_emoji = custom;
    }
}

const MAX_NAME_LEN: usize = 50;

/// Names may contain letters, digits and underscores, per the command help.
pub fn validate_name(name: &str) -> Result<(), BotErr> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err(BotErr::user(
            t!("error.preset.name_length").to_string(),
            ErrorKind::InvalidValue,
        ));
    }

    if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return Err(BotErr::user(
            t!("error.preset.name_charset").to_string(),
            ErrorKind::InvalidValue,
        ));
    }

    Ok(())
}

/// Validates and manages autoreport/autoemote presets.
///
/// A handler is **scoped to one [`PresetKind`]** at construction time
/// (`reports` or `emotes`), and every operation then enforces the kind:
/// `list`/`find` only see that kind, `create` rejects a mismatched kind,
/// `edit`/`remove` cannot reach another kind's presets and `revert_report`
/// refuses to run outside a report handler. Callers never have to remember
/// to filter by kind (#81).
pub struct PresetHandler {
    repository: std::sync::Arc<dyn PresetRepository>,
    guild_id: String,
    kind: PresetKind,
}

impl PresetHandler {
    /// A handler scoped to the guild's report presets.
    pub fn reports(
        repository: std::sync::Arc<dyn PresetRepository>,
        guild_id: impl Into<String>,
    ) -> Self {
        Self {
            repository,
            guild_id: guild_id.into(),
            kind: PresetKind::Report,
        }
    }

    /// A handler scoped to the guild's emote presets.
    pub fn emotes(
        repository: std::sync::Arc<dyn PresetRepository>,
        guild_id: impl Into<String>,
    ) -> Self {
        Self {
            repository,
            guild_id: guild_id.into(),
            kind: PresetKind::Emote,
        }
    }

    /// The handler kind's presets in the guild.
    pub async fn list(&self) -> Result<Vec<AutoReportPreset>, BotErr> {
        Ok(self
            .repository
            .list(&self.guild_id)
            .await?
            .into_iter()
            .filter(|preset| preset.kind == self.kind)
            .collect())
    }

    /// A single preset of this handler's kind, by name.
    pub async fn find(&self, name: &str) -> Result<Option<AutoReportPreset>, BotErr> {
        Ok(self
            .list()
            .await?
            .into_iter()
            .find(|preset| preset.name == name))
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
        if new.kind != self.kind {
            return Err(BotErr::user(
                t!("error.preset.kind_mismatch", kind = self.kind).to_string(),
                ErrorKind::InvalidValue,
            ));
        }

        validate_name(&new.name)?;

        // A report preset must publish to a channel other than the one it
        // watches, or every report would go to the watched chat. Autoemote
        // has no report channel at all (it only reacts), so the same
        // channel is reused and the check does not apply (#75).
        if new.kind == PresetKind::Report && new.chat_id == new.log_chat_id {
            return Err(BotErr::user(
                t!("error.preset.report_channel_equal").to_string(),
                ErrorKind::InvalidValue,
            ));
        }

        // Names are unique per guild across kinds (the schema constraint is
        // `(guild_id, name)`), so the duplicate check looks at every preset
        // to give a friendly error instead of a UNIQUE violation.
        let all = self.repository.list(&self.guild_id).await?;
        if all.iter().any(|preset| preset.name == new.name) {
            return Err(BotErr::user(
                t!("error.preset.already_exists", name = new.name).to_string(),
                ErrorKind::AlreadyExists,
            ));
        }

        let preset = AutoReportPreset {
            id: uuid::Uuid::new_v4().to_string(),
            guild_id: self.guild_id.clone(),
            name: new.name,
            kind: self.kind,
            chat_id: new.chat_id,
            log_chat_id: new.log_chat_id,
            emoji: new.emoji,
            emoji_id: new.emoji_id,
            custom_emoji: new.custom_emoji,
            react_new_messages: true,
        };

        self.repository.create(preset).await
    }

    /// Apply changes to an existing preset.
    pub async fn edit(&self, name: &str, edit: PresetEdit) -> Result<AutoReportPreset, BotErr> {
        let mut preset = self.find(name).await?.ok_or_else(|| not_found(name))?;

        if let Some(new_name) = edit.new_name.clone() {
            self.ensure_rename_is_free(name, &new_name).await?;
            preset.name = new_name;
        }

        apply_simple_fields(&mut preset, &edit);

        // Editing is a delete+create; keeps the repository surface small.
        // The reported messages belong to (guild, name), so they survive
        // the edit by being moved to the (possibly new) name (#87).
        self.repository.delete(&self.guild_id, name).await?;
        self.repository.create(preset.clone()).await?;
        self.repository
            .move_reports(&self.guild_id, name, &preset.name)
            .await?;

        Ok(preset)
    }

    /// Validate a rename: the name must be well formed and unused.
    ///
    /// Names are unique per guild across kinds, so the check looks at every
    /// preset (the schema constraint is `(guild_id, name)`).
    async fn ensure_rename_is_free(&self, current: &str, new_name: &str) -> Result<(), BotErr> {
        validate_name(new_name)?;
        let all = self.repository.list(&self.guild_id).await?;
        if new_name != current && all.iter().any(|preset| preset.name == new_name) {
            return Err(BotErr::user(
                t!("error.preset.already_exists", name = new_name).to_string(),
                ErrorKind::AlreadyExists,
            ));
        }
        Ok(())
    }

    /// Delete a preset by name.
    pub async fn remove(&self, name: &str) -> Result<(), BotErr> {
        self.find(name).await?.ok_or_else(|| {
            BotErr::user(
                t!("error.preset.not_found", name = name).to_string(),
                ErrorKind::NotFound,
            )
        })?;
        self.repository.delete(&self.guild_id, name).await?;
        // No preset to revert anymore: its report history goes too (#87).
        self.repository.clear_reports(&self.guild_id, name).await
    }

    /// Undo a report so the message can be reported again.
    ///
    /// Only report presets keep a report list; an emote handler refuses.
    ///
    /// Returns `true` when the message was reported and is now open again,
    /// `false` when it was not in the preset's report list.
    pub async fn revert_report(&self, name: &str, message_id: &str) -> Result<bool, BotErr> {
        if self.kind != PresetKind::Report {
            return Err(BotErr::user(
                t!("error.preset.revert_only_report").to_string(),
                ErrorKind::InvalidValue,
            ));
        }

        self.find(name).await?.ok_or_else(|| {
            BotErr::user(
                t!("error.preset.not_found", name = name).to_string(),
                ErrorKind::NotFound,
            )
        })?;
        self.repository
            .unmark_reported(&self.guild_id, name, message_id)
            .await
    }
}

#[cfg(test)]
mod tests;
