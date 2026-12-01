//! Generic, per-guild event log (#20).
//!
//! Every moderation event can be published to the guild's configured log
//! channel. Rendering and delivery are separated so the logic is testable
//! without Discord:
//!
//! - [`LogEvent`] is the backend-agnostic description of what happened.
//! - [`render`] turns an event into a plain [`LogMessage`] — a pure function.
//! - [`LogSink`] delivers a message; [`DiscordLogSink`] is the real one and
//!   tests provide a fake.
//! - [`LogHandler`] looks up the guild's channel and dispatches.
//!
//! Publishing is best effort: a failure to log must never undo or block the
//! action that produced the event (see [`emit`]).

#![allow(clippy::double_must_use)] // injected by #[async_trait]

use std::sync::Arc;

use async_trait::async_trait;
use poise::serenity_prelude as serenity;
use serenity::all::{ChannelId, CreateEmbed, CreateMessage, GuildId};
use tracing::{debug, warn};

use crate::db::domain::CaseMessage;
use crate::db::repository::{GuildRepository, PunishmentRepository};
use crate::handlers::error::{BotErr, ErrorKind, ErrorOrigin};
use crate::BotData;

/// Something worth recording in the guild's log channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEvent {
    /// A new case was opened.
    CaseOpened {
        case: i64,
        kind: String,
        user: String,
        moderator: String,
        reason: String,
    },
    /// An existing case was revoked, creating the inverse case.
    CaseUndone {
        case: i64,
        undo_case: i64,
        moderator: String,
        reason: String,
    },
    /// The reason of an existing case changed.
    CaseReasonEdited {
        case: i64,
        moderator: String,
        reason: String,
    },
    /// A message was reported through an autoreport preset.
    Report {
        preset: String,
        reporter: String,
        message_link: String,
    },
}

/// A rendered log message, independent of the Discord SDK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogMessage {
    pub title: String,
    pub description: String,
    pub color: u32,
    /// `(name, value)` pairs shown as embed fields.
    pub fields: Vec<(String, String)>,
}

/// Turn an event into the message published to the log channel.
pub fn render(event: &LogEvent) -> LogMessage {
    match event {
        LogEvent::CaseOpened {
            case,
            kind,
            user,
            moderator,
            reason,
        } => LogMessage {
            title: format!("Novo caso #{case}"),
            description: format!("Punição `{kind}` aplicada."),
            color: 0x5865f2,
            fields: vec![
                ("Usuário".to_string(), format!("<@{user}>")),
                ("Moderador".to_string(), format!("<@{moderator}>")),
                ("Motivo".to_string(), reason.clone()),
            ],
        },
        LogEvent::CaseUndone {
            case,
            undo_case,
            moderator,
            reason,
        } => LogMessage {
            title: format!("Caso #{case} revogado"),
            description: format!("Revogação registrada como caso #{undo_case}."),
            color: 0xfaa61a,
            fields: vec![
                ("Moderador".to_string(), format!("<@{moderator}>")),
                ("Motivo".to_string(), reason.clone()),
            ],
        },
        LogEvent::CaseReasonEdited {
            case,
            moderator,
            reason,
        } => LogMessage {
            title: format!("Caso #{case} atualizado"),
            description: "Motivo alterado.".to_string(),
            color: 0x5865f2,
            fields: vec![
                ("Moderador".to_string(), format!("<@{moderator}>")),
                ("Novo motivo".to_string(), reason.clone()),
            ],
        },
        LogEvent::Report {
            preset,
            reporter,
            message_link,
        } => LogMessage {
            title: "Novo report".to_string(),
            description: format!("Report via preset `{preset}`."),
            color: 0xed4245,
            fields: vec![
                ("Reportado por".to_string(), format!("<@{reporter}>")),
                ("Mensagem".to_string(), message_link.clone()),
            ],
        },
    }
}

/// Result of trying to publish an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmitOutcome {
    /// The guild has no log channel configured; nothing was sent.
    NoChannel,
    /// The message was delivered to this channel.
    Sent { channel_id: String },
}

/// Delivers a rendered message to a channel.
///
/// Abstracted so handlers can be tested without a Discord connection.
#[async_trait]
pub trait LogSink: Send + Sync {
    /// Deliver a new message, returning its id.
    async fn send(&self, channel_id: &str, message: &LogMessage) -> Result<String, BotErr>;
    /// Replace the content of a message that was already sent.
    async fn edit(
        &self,
        channel_id: &str,
        message_id: &str,
        message: &LogMessage,
    ) -> Result<(), BotErr>;
}

/// The real sink, posting embeds through the Discord HTTP client.
pub struct DiscordLogSink {
    http: Arc<serenity::Http>,
}

impl DiscordLogSink {
    pub fn new(http: Arc<serenity::Http>) -> Self {
        Self { http }
    }
}

fn channel_from_str(channel_id: &str) -> Result<ChannelId, BotErr> {
    channel_id.parse::<u64>().map(ChannelId::new).map_err(|_| {
        BotErr::new(
            format!("invalid log channel id `{channel_id}`"),
            ErrorKind::CorruptedFile,
            ErrorOrigin::Internal,
        )
    })
}

fn message_from_str(channel_id: &str) -> Result<serenity::all::MessageId, BotErr> {
    channel_id
        .parse::<u64>()
        .map(serenity::all::MessageId::new)
        .map_err(|_| {
            BotErr::new(
                format!("invalid log message id `{channel_id}`"),
                ErrorKind::CorruptedFile,
                ErrorOrigin::Internal,
            )
        })
}

fn embed_of(message: &LogMessage) -> CreateEmbed {
    let mut embed = CreateEmbed::new()
        .title(message.title.clone())
        .description(message.description.clone())
        .color(message.color);
    for (name, value) in &message.fields {
        embed = embed.field(name.clone(), value.clone(), true);
    }
    embed
}

#[async_trait]
impl LogSink for DiscordLogSink {
    async fn send(&self, channel_id: &str, message: &LogMessage) -> Result<String, BotErr> {
        let channel = channel_from_str(channel_id)?;

        let sent = channel
            .send_message(
                self.http.as_ref(),
                CreateMessage::new().embed(embed_of(message)),
            )
            .await?;

        Ok(sent.id.get().to_string())
    }

    async fn edit(
        &self,
        channel_id: &str,
        message_id: &str,
        message: &LogMessage,
    ) -> Result<(), BotErr> {
        let channel = channel_from_str(channel_id)?;
        let message_id = message_from_str(message_id)?;

        channel
            .edit_message(
                self.http.as_ref(),
                message_id,
                serenity::EditMessage::new().embed(embed_of(message)),
            )
            .await?;

        Ok(())
    }
}

/// Publishes events to a guild's configured log channel.
pub struct LogHandler {
    guilds: Arc<dyn GuildRepository>,
    punishments: Arc<dyn PunishmentRepository>,
    guild_id: String,
    sink: Arc<dyn LogSink>,
}

impl LogHandler {
    pub fn new(
        guilds: Arc<dyn GuildRepository>,
        punishments: Arc<dyn PunishmentRepository>,
        guild_id: impl Into<String>,
        sink: Arc<dyn LogSink>,
    ) -> Self {
        Self {
            guilds,
            punishments,
            guild_id: guild_id.into(),
            sink,
        }
    }

    /// Resolve the guild's log channel, if configured.
    async fn log_channel(&self) -> Result<Option<String>, BotErr> {
        Ok(self
            .guilds
            .find(&self.guild_id)
            .await?
            .and_then(|guild| guild.log_channel_id))
    }

    /// Publish one event, resolving the channel through the repository.
    ///
    /// Returns [`EmitOutcome::NoChannel`] when the guild has no log channel,
    /// and propagates delivery failures so callers can decide how loud to be.
    pub async fn emit(&self, event: &LogEvent) -> Result<EmitOutcome, BotErr> {
        let Some(channel_id) = self.log_channel().await? else {
            return Ok(EmitOutcome::NoChannel);
        };

        self.sink.send(&channel_id, &render(event)).await?;

        Ok(EmitOutcome::Sent { channel_id })
    }

    /// Publish a case event and remember the message so it can be edited later.
    ///
    /// Only `CaseOpened` needs to be tracked: later changes to that case are
    /// applied by editing this same message (#26).
    pub async fn emit_case(&self, case: i64, event: &LogEvent) -> Result<EmitOutcome, BotErr> {
        let Some(channel_id) = self.log_channel().await? else {
            return Ok(EmitOutcome::NoChannel);
        };

        let message_id = self.sink.send(&channel_id, &render(event)).await?;

        self.punishments
            .set_case_message(CaseMessage {
                guild_id: self.guild_id.clone(),
                case,
                channel_id: channel_id.clone(),
                message_id,
            })
            .await?;

        Ok(EmitOutcome::Sent { channel_id })
    }

    /// Re-render a case's log message from its current state and edit it.
    ///
    /// Returns [`EmitOutcome::NoChannel`] when the case has no message yet
    /// (for example, logging was disabled when the case was opened).
    pub async fn edit_case(&self, case: i64, event: &LogEvent) -> Result<EmitOutcome, BotErr> {
        let Some(stored) = self.punishments.case_message(&self.guild_id, case).await? else {
            return Ok(EmitOutcome::NoChannel);
        };

        self.sink
            .edit(&stored.channel_id, &stored.message_id, &render(event))
            .await?;

        Ok(EmitOutcome::Sent {
            channel_id: stored.channel_id,
        })
    }
}

/// Publish an event, swallowing failures with a warning.
///
/// Logging is auxiliary: a failed embed must never fail the punishment it
/// describes. Callers use this to keep the primary action's result intact.
pub async fn emit(http: Arc<serenity::Http>, data: &BotData, guild_id: GuildId, event: LogEvent) {
    let handler = handler(http, data, guild_id);

    match handler.emit(&event).await {
        Ok(EmitOutcome::Sent { channel_id }) => {
            debug!(channel = %channel_id, "log event published");
        }
        Ok(EmitOutcome::NoChannel) => {
            debug!("guild has no log channel configured");
        }
        Err(err) => {
            warn!(%err, "failed to publish a log event");
        }
    }
}

fn handler(http: Arc<serenity::Http>, data: &BotData, guild_id: GuildId) -> LogHandler {
    LogHandler::new(
        data.repositories.guilds.clone(),
        data.repositories.punishments.clone(),
        guild_id.get().to_string(),
        Arc::new(DiscordLogSink::new(http)),
    )
}

/// Publish a case's log message, tracking its id for later edits.
pub async fn emit_case(
    http: Arc<serenity::Http>,
    data: &BotData,
    guild_id: GuildId,
    case: i64,
    event: LogEvent,
) {
    match handler(http, data, guild_id).emit_case(case, &event).await {
        Ok(EmitOutcome::Sent { channel_id }) => {
            debug!(channel = %channel_id, case, "case log message published");
        }
        Ok(EmitOutcome::NoChannel) => {
            debug!("guild has no log channel configured");
        }
        Err(err) => {
            warn!(%err, case, "failed to publish a case log message");
        }
    }
}

/// Edit a case's existing log message to reflect its new state.
pub async fn edit_case(
    http: Arc<serenity::Http>,
    data: &BotData,
    guild_id: GuildId,
    case: i64,
    event: LogEvent,
) {
    match handler(http, data, guild_id).edit_case(case, &event).await {
        Ok(EmitOutcome::Sent { channel_id }) => {
            debug!(channel = %channel_id, case, "case log message edited");
        }
        Ok(EmitOutcome::NoChannel) => {
            debug!(case, "case has no log message to edit");
        }
        Err(err) => {
            warn!(%err, case, "failed to edit a case log message");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::domain::{CaseMessage, Guild, NewPunishment, Punishment};
    use std::sync::Mutex;

    /// Guild repository returning a fixed guild.
    struct FakeGuilds {
        guild: Option<Guild>,
    }

    #[async_trait]
    impl GuildRepository for FakeGuilds {
        async fn upsert(&self, id: &str, name: &str) -> Result<Guild, BotErr> {
            Ok(Guild {
                id: id.to_string(),
                name: name.to_string(),
                log_channel_id: None,
            })
        }

        async fn find(&self, _id: &str) -> Result<Option<Guild>, BotErr> {
            Ok(self.guild.clone())
        }

        async fn set_log_channel(
            &self,
            _id: &str,
            _channel_id: Option<&str>,
        ) -> Result<(), BotErr> {
            Ok(())
        }
    }

    /// Guild repository that always fails, to exercise error propagation.
    struct BrokenGuilds;

    #[async_trait]
    impl GuildRepository for BrokenGuilds {
        async fn upsert(&self, _id: &str, _name: &str) -> Result<Guild, BotErr> {
            Err(BotErr::internal("boom", ErrorKind::Other))
        }

        async fn find(&self, _id: &str) -> Result<Option<Guild>, BotErr> {
            Err(BotErr::internal("boom", ErrorKind::Other))
        }

        async fn set_log_channel(
            &self,
            _id: &str,
            _channel_id: Option<&str>,
        ) -> Result<(), BotErr> {
            Err(BotErr::internal("boom", ErrorKind::Other))
        }
    }

    /// Punishment repository that only remembers case messages.
    #[derive(Default)]
    struct FakePunishments {
        messages: Mutex<Vec<CaseMessage>>,
    }

    impl FakePunishments {
        fn stored(&self) -> Vec<CaseMessage> {
            self.messages.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl PunishmentRepository for FakePunishments {
        async fn add(&self, _punishment: NewPunishment) -> Result<Punishment, BotErr> {
            unimplemented!("not exercised by the log tests")
        }

        async fn find(&self, _guild_id: &str, _case: i64) -> Result<Option<Punishment>, BotErr> {
            Ok(None)
        }

        async fn list_by_user(
            &self,
            _guild_id: &str,
            _user_id: &str,
        ) -> Result<Vec<Punishment>, BotErr> {
            Ok(Vec::new())
        }

        async fn list_by_guild(&self, _guild_id: &str) -> Result<Vec<Punishment>, BotErr> {
            Ok(Vec::new())
        }

        async fn undo(&self, _guild_id: &str, _case: i64) -> Result<(), BotErr> {
            Ok(())
        }

        async fn edit_reason(
            &self,
            _guild_id: &str,
            _case: i64,
            _reason: &str,
        ) -> Result<(), BotErr> {
            Ok(())
        }

        async fn set_case_message(&self, message: CaseMessage) -> Result<(), BotErr> {
            self.messages.lock().unwrap().push(message);
            Ok(())
        }

        async fn case_message(
            &self,
            guild_id: &str,
            case: i64,
        ) -> Result<Option<CaseMessage>, BotErr> {
            Ok(self
                .messages
                .lock()
                .unwrap()
                .iter()
                .find(|m| m.guild_id == guild_id && m.case == case)
                .cloned())
        }
    }

    /// Records every message it sends or edits.
    struct RecordingSink {
        sent: Mutex<Vec<(String, LogMessage)>>,
        edited: Mutex<Vec<(String, String, LogMessage)>>,
        fail: bool,
        next_id: String,
    }

    impl RecordingSink {
        fn new(fail: bool) -> Self {
            Self {
                sent: Mutex::new(Vec::new()),
                edited: Mutex::new(Vec::new()),
                fail,
                next_id: "5000".into(),
            }
        }

        fn sent(&self) -> Vec<(String, LogMessage)> {
            self.sent.lock().unwrap().clone()
        }

        fn edited(&self) -> Vec<(String, String, LogMessage)> {
            self.edited.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl LogSink for RecordingSink {
        async fn send(&self, channel_id: &str, message: &LogMessage) -> Result<String, BotErr> {
            if self.fail {
                return Err(BotErr::internal("send failed", ErrorKind::Other));
            }
            self.sent
                .lock()
                .unwrap()
                .push((channel_id.to_string(), message.clone()));
            Ok(self.next_id.clone())
        }

        async fn edit(
            &self,
            channel_id: &str,
            message_id: &str,
            message: &LogMessage,
        ) -> Result<(), BotErr> {
            if self.fail {
                return Err(BotErr::internal("edit failed", ErrorKind::Other));
            }
            self.edited.lock().unwrap().push((
                channel_id.to_string(),
                message_id.to_string(),
                message.clone(),
            ));
            Ok(())
        }
    }

    fn guild_with_channel(channel: Option<&str>) -> FakeGuilds {
        FakeGuilds {
            guild: Some(Guild {
                id: "g".into(),
                name: "Guild".into(),
                log_channel_id: channel.map(str::to_string),
            }),
        }
    }

    fn handler(
        guilds: Arc<dyn GuildRepository>,
        punishments: Arc<FakePunishments>,
        sink: Arc<RecordingSink>,
    ) -> LogHandler {
        LogHandler::new(guilds, punishments, "g", sink)
    }

    fn case_opened() -> LogEvent {
        LogEvent::CaseOpened {
            case: 7,
            kind: "warn".into(),
            user: "111".into(),
            moderator: "222".into(),
            reason: "spam".into(),
        }
    }

    #[tokio::test]
    async fn sends_to_the_configured_channel() {
        let sink = Arc::new(RecordingSink::new(false));
        let handler = handler(
            Arc::new(guild_with_channel(Some("900"))),
            Arc::default(),
            sink.clone(),
        );

        let outcome = handler.emit(&case_opened()).await.unwrap();

        assert_eq!(
            outcome,
            EmitOutcome::Sent {
                channel_id: "900".into()
            }
        );
        let sent = sink.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "900");
        assert_eq!(sent[0].1, render(&case_opened()));
    }

    #[tokio::test]
    async fn skips_when_no_channel_is_configured() {
        let sink = Arc::new(RecordingSink::new(false));
        let handler = handler(
            Arc::new(guild_with_channel(None)),
            Arc::default(),
            sink.clone(),
        );

        assert_eq!(
            handler.emit(&case_opened()).await.unwrap(),
            EmitOutcome::NoChannel
        );
        assert!(sink.sent().is_empty());
    }

    #[tokio::test]
    async fn skips_when_the_guild_is_unknown() {
        let sink = Arc::new(RecordingSink::new(false));
        let handler = handler(
            Arc::new(FakeGuilds { guild: None }),
            Arc::default(),
            sink.clone(),
        );

        assert_eq!(
            handler.emit(&case_opened()).await.unwrap(),
            EmitOutcome::NoChannel
        );
        assert!(sink.sent().is_empty());
    }

    #[tokio::test]
    async fn propagates_delivery_errors() {
        let sink = Arc::new(RecordingSink::new(true));
        let handler = handler(
            Arc::new(guild_with_channel(Some("900"))),
            Arc::default(),
            sink,
        );

        assert!(handler.emit(&case_opened()).await.is_err());
    }

    #[tokio::test]
    async fn propagates_repository_errors() {
        let sink = Arc::new(RecordingSink::new(false));
        let handler = handler(Arc::new(BrokenGuilds), Arc::default(), sink);

        assert!(handler.emit(&case_opened()).await.is_err());
    }

    #[tokio::test]
    async fn emit_case_stores_the_message_id() {
        let sink = Arc::new(RecordingSink::new(false));
        let punishments = Arc::new(FakePunishments::default());
        let handler = handler(
            Arc::new(guild_with_channel(Some("900"))),
            punishments.clone(),
            sink.clone(),
        );

        handler.emit_case(7, &case_opened()).await.unwrap();

        assert_eq!(sink.sent().len(), 1);
        assert_eq!(
            punishments.stored(),
            vec![CaseMessage {
                guild_id: "g".into(),
                case: 7,
                channel_id: "900".into(),
                message_id: "5000".into(),
            }]
        );
    }

    #[tokio::test]
    async fn emit_case_skips_storage_without_a_channel() {
        let sink = Arc::new(RecordingSink::new(false));
        let punishments = Arc::new(FakePunishments::default());
        let handler = handler(
            Arc::new(guild_with_channel(None)),
            punishments.clone(),
            sink.clone(),
        );

        assert_eq!(
            handler.emit_case(7, &case_opened()).await.unwrap(),
            EmitOutcome::NoChannel
        );
        assert!(sink.sent().is_empty());
        assert!(punishments.stored().is_empty());
    }

    #[tokio::test]
    async fn edit_case_rewrites_the_stored_message() {
        let sink = Arc::new(RecordingSink::new(false));
        let punishments = Arc::new(FakePunishments::default());
        let handler = handler(
            Arc::new(guild_with_channel(Some("900"))),
            punishments.clone(),
            sink.clone(),
        );

        handler.emit_case(7, &case_opened()).await.unwrap();

        let edited_event = LogEvent::CaseReasonEdited {
            case: 7,
            moderator: "222".into(),
            reason: "corrected".into(),
        };
        let outcome = handler.edit_case(7, &edited_event).await.unwrap();

        assert_eq!(
            outcome,
            EmitOutcome::Sent {
                channel_id: "900".into()
            }
        );
        assert_eq!(
            sink.edited(),
            vec![("900".into(), "5000".into(), render(&edited_event))]
        );
    }

    #[tokio::test]
    async fn edit_case_without_a_stored_message_is_a_noop() {
        let sink = Arc::new(RecordingSink::new(false));
        let handler = handler(
            Arc::new(guild_with_channel(Some("900"))),
            Arc::default(),
            sink.clone(),
        );

        assert_eq!(
            handler.edit_case(7, &case_opened()).await.unwrap(),
            EmitOutcome::NoChannel
        );
        assert!(sink.edited().is_empty());
    }

    #[test]
    fn renders_case_opened() {
        let message = render(&case_opened());
        assert_eq!(message.title, "Novo caso #7");
        assert_eq!(message.color, 0x5865f2);
        assert_eq!(message.fields[0], ("Usuário".into(), "<@111>".into()));
        assert_eq!(message.fields[1], ("Moderador".into(), "<@222>".into()));
        assert_eq!(message.fields[2], ("Motivo".into(), "spam".into()));
    }

    #[test]
    fn renders_case_undone() {
        let message = render(&LogEvent::CaseUndone {
            case: 3,
            undo_case: 4,
            moderator: "222".into(),
            reason: "mistake".into(),
        });
        assert_eq!(message.title, "Caso #3 revogado");
        assert!(message.description.contains("#4"));
        assert_eq!(message.color, 0xfaa61a);
        assert_eq!(message.fields[1], ("Motivo".into(), "mistake".into()));
    }

    #[test]
    fn renders_reason_edit() {
        let message = render(&LogEvent::CaseReasonEdited {
            case: 9,
            moderator: "222".into(),
            reason: "corrected".into(),
        });
        assert_eq!(message.title, "Caso #9 atualizado");
        assert_eq!(
            message.fields[1],
            ("Novo motivo".into(), "corrected".into())
        );
    }

    #[test]
    fn renders_report() {
        let message = render(&LogEvent::Report {
            preset: "main".into(),
            reporter: "333".into(),
            message_link: "https://discord.com/x".into(),
        });
        assert_eq!(message.title, "Novo report");
        assert!(message.description.contains("main"));
        assert_eq!(message.color, 0xed4245);
        assert_eq!(message.fields[0], ("Reportado por".into(), "<@333>".into()));
    }

    #[test]
    fn invalid_channel_id_is_a_configuration_error() {
        let err = channel_from_str("not-a-number").unwrap_err();
        assert_eq!(err.kind, ErrorKind::CorruptedFile);
        assert!(!err.is_user_error());
    }

    #[test]
    fn invalid_message_id_is_a_configuration_error() {
        let err = message_from_str("not-a-number").unwrap_err();
        assert_eq!(err.kind, ErrorKind::CorruptedFile);
        assert!(!err.is_user_error());
    }

    #[test]
    fn embed_has_one_field_per_field() {
        let message = render(&case_opened());
        let _ = embed_of(&message);
        assert_eq!(message.fields.len(), 3);
    }
}
