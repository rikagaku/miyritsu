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

use crate::db::repository::GuildRepository;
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
    async fn send(&self, channel_id: &str, message: &LogMessage) -> Result<(), BotErr>;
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

#[async_trait]
impl LogSink for DiscordLogSink {
    async fn send(&self, channel_id: &str, message: &LogMessage) -> Result<(), BotErr> {
        let channel = channel_from_str(channel_id)?;

        let mut embed = CreateEmbed::new()
            .title(message.title.clone())
            .description(message.description.clone())
            .color(message.color);
        for (name, value) in &message.fields {
            embed = embed.field(name.clone(), value.clone(), true);
        }

        channel
            .send_message(self.http.as_ref(), CreateMessage::new().embed(embed))
            .await?;

        Ok(())
    }
}

/// Publishes events to a guild's configured log channel.
pub struct LogHandler {
    guilds: Arc<dyn GuildRepository>,
    guild_id: String,
    sink: Arc<dyn LogSink>,
}

impl LogHandler {
    pub fn new(
        guilds: Arc<dyn GuildRepository>,
        guild_id: impl Into<String>,
        sink: Arc<dyn LogSink>,
    ) -> Self {
        Self {
            guilds,
            guild_id: guild_id.into(),
            sink,
        }
    }

    /// Publish one event, resolving the channel through the repository.
    ///
    /// Returns [`EmitOutcome::NoChannel`] when the guild has no log channel,
    /// and propagates delivery failures so callers can decide how loud to be.
    pub async fn emit(&self, event: &LogEvent) -> Result<EmitOutcome, BotErr> {
        let channel_id = self
            .guilds
            .find(&self.guild_id)
            .await?
            .and_then(|guild| guild.log_channel_id);

        let Some(channel_id) = channel_id else {
            return Ok(EmitOutcome::NoChannel);
        };

        self.sink.send(&channel_id, &render(event)).await?;

        Ok(EmitOutcome::Sent { channel_id })
    }
}

/// Publish an event, swallowing failures with a warning.
///
/// Logging is auxiliary: a failed embed must never fail the punishment it
/// describes. Callers use this to keep the primary action's result intact.
pub async fn emit(http: Arc<serenity::Http>, data: &BotData, guild_id: GuildId, event: LogEvent) {
    let handler = LogHandler::new(
        data.repositories.guilds.clone(),
        guild_id.get().to_string(),
        Arc::new(DiscordLogSink::new(http)),
    );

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::domain::Guild;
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

    /// Records every message it receives.
    struct RecordingSink {
        sent: Mutex<Vec<(String, LogMessage)>>,
        fail: bool,
    }

    impl RecordingSink {
        fn new(fail: bool) -> Self {
            Self {
                sent: Mutex::new(Vec::new()),
                fail,
            }
        }

        fn sent(&self) -> Vec<(String, LogMessage)> {
            self.sent.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl LogSink for RecordingSink {
        async fn send(&self, channel_id: &str, message: &LogMessage) -> Result<(), BotErr> {
            if self.fail {
                return Err(BotErr::internal("send failed", ErrorKind::Other));
            }
            self.sent
                .lock()
                .unwrap()
                .push((channel_id.to_string(), message.clone()));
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
        let handler = LogHandler::new(Arc::new(guild_with_channel(Some("900"))), "g", sink.clone());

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
        let handler = LogHandler::new(Arc::new(guild_with_channel(None)), "g", sink.clone());

        assert_eq!(
            handler.emit(&case_opened()).await.unwrap(),
            EmitOutcome::NoChannel
        );
        assert!(sink.sent().is_empty());
    }

    #[tokio::test]
    async fn skips_when_the_guild_is_unknown() {
        let sink = Arc::new(RecordingSink::new(false));
        let handler = LogHandler::new(Arc::new(FakeGuilds { guild: None }), "g", sink.clone());

        assert_eq!(
            handler.emit(&case_opened()).await.unwrap(),
            EmitOutcome::NoChannel
        );
        assert!(sink.sent().is_empty());
    }

    #[tokio::test]
    async fn propagates_delivery_errors() {
        let sink = Arc::new(RecordingSink::new(true));
        let handler = LogHandler::new(Arc::new(guild_with_channel(Some("900"))), "g", sink);

        assert!(handler.emit(&case_opened()).await.is_err());
    }

    #[tokio::test]
    async fn propagates_repository_errors() {
        let sink = Arc::new(RecordingSink::new(false));
        let handler = LogHandler::new(Arc::new(BrokenGuilds), "g", sink);

        assert!(handler.emit(&case_opened()).await.is_err());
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
}
