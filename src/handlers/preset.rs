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
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::Mutex;

    /// In-memory preset repository for the handler tests.
    #[derive(Default)]
    struct FakePresets {
        stored: Mutex<Vec<AutoReportPreset>>,
        reported: Mutex<Vec<(String, String, String)>>, // (guild, name, message)
    }

    #[async_trait]
    impl PresetRepository for FakePresets {
        async fn create(&self, preset: AutoReportPreset) -> Result<AutoReportPreset, BotErr> {
            self.stored.lock().unwrap().push(preset.clone());
            Ok(preset)
        }

        async fn list(&self, guild_id: &str) -> Result<Vec<AutoReportPreset>, BotErr> {
            Ok(self
                .stored
                .lock()
                .unwrap()
                .iter()
                .filter(|p| p.guild_id == guild_id)
                .cloned()
                .collect())
        }

        async fn delete(&self, guild_id: &str, name: &str) -> Result<(), BotErr> {
            self.stored
                .lock()
                .unwrap()
                .retain(|p| !(p.guild_id == guild_id && p.name == name));
            Ok(())
        }

        async fn mark_reported(
            &self,
            guild_id: &str,
            name: &str,
            message_id: &str,
        ) -> Result<bool, BotErr> {
            let mut reported = self.reported.lock().unwrap();
            let key = (
                guild_id.to_string(),
                name.to_string(),
                message_id.to_string(),
            );
            if reported.contains(&key) {
                return Ok(false);
            }
            reported.push(key);
            Ok(true)
        }

        async fn unmark_reported(
            &self,
            guild_id: &str,
            name: &str,
            message_id: &str,
        ) -> Result<bool, BotErr> {
            let key = (
                guild_id.to_string(),
                name.to_string(),
                message_id.to_string(),
            );
            let mut reported = self.reported.lock().unwrap();
            let before = reported.len();
            reported.retain(|k| *k != key);
            Ok(reported.len() < before)
        }

        async fn move_reports(
            &self,
            guild_id: &str,
            old_name: &str,
            new_name: &str,
        ) -> Result<(), BotErr> {
            let mut reported = self.reported.lock().unwrap();
            for (guild, preset, _) in reported.iter_mut() {
                if guild == guild_id && preset == old_name {
                    *preset = new_name.to_string();
                }
            }
            Ok(())
        }

        async fn clear_reports(&self, guild_id: &str, name: &str) -> Result<(), BotErr> {
            self.reported
                .lock()
                .unwrap()
                .retain(|(guild, preset, _)| !(guild == guild_id && preset == name));
            Ok(())
        }

        async fn report_counts(&self, guild_id: &str) -> Result<Vec<(String, u64)>, BotErr> {
            let mut counts: Vec<(String, u64)> = Vec::new();
            for (guild, preset, _) in self.reported.lock().unwrap().iter() {
                if guild != guild_id {
                    continue;
                }
                if let Some(entry) = counts.iter_mut().find(|(name, _)| name == preset) {
                    entry.1 += 1;
                } else {
                    counts.push((preset.clone(), 1));
                }
            }
            counts.sort();
            Ok(counts)
        }
    }

    fn preset(name: &str) -> AutoReportPreset {
        AutoReportPreset {
            id: format!("id-{name}"),
            guild_id: "g".into(),
            name: name.into(),
            kind: PresetKind::Report,
            chat_id: "1".into(),
            log_chat_id: "2".into(),
            emoji: "⭐".into(),
            emoji_id: None,
            custom_emoji: false,
            react_new_messages: true,
        }
    }

    fn seeded(names: &[&str]) -> (PresetHandler, std::sync::Arc<FakePresets>) {
        scoped(PresetKind::Report, names)
    }

    /// A handler scoped to `kind`, over a store pre-seeded with report
    /// presets named after `names`.
    fn scoped(kind: PresetKind, names: &[&str]) -> (PresetHandler, std::sync::Arc<FakePresets>) {
        let repository = std::sync::Arc::new(FakePresets::default());
        for name in names {
            repository.stored.lock().unwrap().push(preset(name));
        }
        let handler = match kind {
            PresetKind::Report => PresetHandler::reports(repository.clone(), "g"),
            PresetKind::Emote => PresetHandler::emotes(repository.clone(), "g"),
        };
        (handler, repository)
    }

    fn new_preset(kind: PresetKind, name: &str, chat: &str, log: &str) -> NewPreset {
        NewPreset {
            kind,
            name: name.into(),
            chat_id: chat.into(),
            log_chat_id: log.into(),
            emoji: "⭐".into(),
            emoji_id: None,
            custom_emoji: false,
        }
    }

    #[tokio::test]
    async fn emote_presets_may_reuse_the_watched_channel() {
        // #75: autoemote has no report channel at all, so the watched
        // channel is reused and creation must not be rejected.
        let (handler, _) = scoped(PresetKind::Emote, &[]);

        let created = handler
            .create(new_preset(PresetKind::Emote, "fresh", "1", "1"))
            .await
            .unwrap();

        assert_eq!(created.kind, PresetKind::Emote);
        assert_eq!(created.chat_id, created.log_chat_id);
    }

    #[tokio::test]
    async fn report_presets_require_a_different_report_channel() {
        let (handler, _) = seeded(&[]);

        // Equal channels are a report-only violation.
        let err = handler
            .create(new_preset(PresetKind::Report, "fresh", "1", "1"))
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidValue);

        // A distinct report channel is accepted.
        let created = handler
            .create(new_preset(PresetKind::Report, "fresh", "1", "2"))
            .await
            .unwrap();
        assert_eq!(created.log_chat_id, "2");
    }

    #[tokio::test]
    async fn listing_is_scoped_to_the_handler_kind() {
        // #81: /autoreport list must never show emote presets and vice
        // versa, structurally — each handler sees only its kind.
        let repository = std::sync::Arc::new(FakePresets::default());
        repository.stored.lock().unwrap().push(preset("report-x"));
        let mut emote = preset("emote-x");
        emote.kind = PresetKind::Emote;
        repository.stored.lock().unwrap().push(emote);

        let reports = PresetHandler::reports(repository.clone(), "g");
        assert_eq!(reports.kind, PresetKind::Report);
        let listed = reports.list().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "report-x");

        let emotes = PresetHandler::emotes(repository, "g");
        assert_eq!(emotes.kind, PresetKind::Emote);
        let listed = emotes.list().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "emote-x");
    }

    #[tokio::test]
    async fn create_rejects_a_mismatched_kind() {
        let (emotes, _) = scoped(PresetKind::Emote, &[]);

        let err = emotes
            .create(new_preset(PresetKind::Report, "fresh", "1", "2"))
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidValue);

        // The matching kind goes through.
        emotes
            .create(new_preset(PresetKind::Emote, "fresh", "1", "1"))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_handler_cannot_reach_another_kinds_presets() {
        let repository = std::sync::Arc::new(FakePresets::default());
        repository.stored.lock().unwrap().push(preset("mine"));

        let emotes = PresetHandler::emotes(repository.clone(), "g");
        assert_eq!(emotes.find("mine").await.unwrap(), None);
        assert_eq!(
            emotes.remove("mine").await.unwrap_err().kind,
            ErrorKind::NotFound
        );
        assert_eq!(
            emotes
                .edit("mine", PresetEdit::default())
                .await
                .unwrap_err()
                .kind,
            ErrorKind::NotFound
        );
        // Reverting a report is a report-only operation.
        assert_eq!(
            emotes.revert_report("mine", "m1").await.unwrap_err().kind,
            ErrorKind::InvalidValue
        );

        // The report handler still reaches it, and reverting works.
        let reports = PresetHandler::reports(repository, "g");
        assert!(reports.find("mine").await.unwrap().is_some());
        assert!(!reports.revert_report("mine", "m1").await.unwrap());
    }

    #[tokio::test]
    async fn names_are_unique_across_kinds() {
        // The schema constrains `(guild_id, name)` regardless of kind, so
        // the duplicate check must look at every preset for a friendly
        // error instead of a UNIQUE violation.
        let repository = std::sync::Arc::new(FakePresets::default());
        repository.stored.lock().unwrap().push(preset("taken")); // a report preset

        let emotes = PresetHandler::emotes(repository.clone(), "g");
        emotes
            .create(new_preset(PresetKind::Emote, "free", "1", "1"))
            .await
            .unwrap();

        let err = emotes
            .create(new_preset(PresetKind::Emote, "taken", "1", "1"))
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::AlreadyExists);

        // Renaming an emote preset into a report preset's name is rejected
        // by the rename check as well.
        let err = emotes
            .edit(
                "free",
                PresetEdit {
                    new_name: Some("taken".into()),
                    ..PresetEdit::default()
                },
            )
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::AlreadyExists);
    }

    #[tokio::test]
    async fn renaming_to_the_same_name_is_allowed() {
        let (handler, _) = seeded(&["mine"]);
        assert!(handler.ensure_rename_is_free("mine", "mine").await.is_ok());
    }

    #[tokio::test]
    async fn renaming_to_an_existing_name_is_rejected() {
        let (handler, _) = seeded(&["mine", "taken"]);
        let err = handler
            .ensure_rename_is_free("mine", "taken")
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::AlreadyExists);
    }

    #[tokio::test]
    async fn renaming_to_an_invalid_name_is_rejected() {
        let (handler, _) = seeded(&["mine"]);
        assert!(handler
            .ensure_rename_is_free("mine", "bad name")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn editing_applies_plain_fields() {
        let (handler, repository) = seeded(&["mine"]);

        let updated = handler
            .edit(
                "mine",
                PresetEdit {
                    new_name: None,
                    chat_id: Some("9".into()),
                    log_chat_id: Some("8".into()),
                    emoji: Some("🔥".into()),
                    emoji_id: Some("777".into()),
                    custom_emoji: Some(true),
                },
            )
            .await
            .unwrap();

        assert_eq!(updated.chat_id, "9");
        assert_eq!(updated.log_chat_id, "8");
        assert_eq!(updated.emoji, "🔥");
        assert_eq!(updated.emoji_id.as_deref(), Some("777"));
        assert!(updated.custom_emoji);

        let stored = repository.list("g").await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].name, "mine");
    }

    #[tokio::test]
    async fn editing_an_unknown_preset_fails() {
        let (handler, _) = seeded(&[]);
        let err = handler
            .edit("ghost", PresetEdit::default())
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::NotFound);
    }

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
