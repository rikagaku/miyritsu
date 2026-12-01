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
            title: t!("log.case.opened.title", case = case).to_string(),
            description: t!("log.case.opened.description", kind = kind).to_string(),
            color: CASE_COLOR,
            fields: vec![
                (t!("log.field.user").to_string(), mention(user)),
                (t!("log.field.moderator").to_string(), mention(moderator)),
                (t!("log.field.reason").to_string(), reason.clone()),
            ],
        },
        LogEvent::CaseUndone {
            case,
            undo_case,
            moderator,
            reason,
        } => LogMessage {
            title: t!("log.case.undone.title", case = case).to_string(),
            description: t!("log.case.undone.description", undo_case = undo_case).to_string(),
            color: UNDONE_COLOR,
            fields: moderator_reason_fields(moderator, reason),
        },
        LogEvent::CaseReasonEdited {
            case,
            moderator,
            reason,
        } => LogMessage {
            title: t!("log.case.reason_edited.title", case = case).to_string(),
            description: t!("log.case.reason_edited.description").to_string(),
            color: CASE_COLOR,
            fields: vec![
                (t!("log.field.moderator").to_string(), mention(moderator)),
                (t!("log.field.new_reason").to_string(), reason.clone()),
            ],
        },
        LogEvent::Report {
            preset,
            reporter,
            message_link,
        } => LogMessage {
            title: t!("log.report.title").to_string(),
            description: t!("log.report.description", preset = preset).to_string(),
            color: REPORT_COLOR,
            fields: vec![
                (t!("log.field.reported_by").to_string(), mention(reporter)),
                (t!("log.field.message").to_string(), message_link.clone()),
            ],
        },
    }
}

/// Embed color for a new or edited case.
const CASE_COLOR: u32 = 0x5865f2;
/// Embed color for a revocation.
const UNDONE_COLOR: u32 = 0xfaa61a;
/// Embed color for a report.
const REPORT_COLOR: u32 = 0xed4245;

/// Render a user id as a Discord mention.
fn mention(id: &str) -> String {
    format!("<@{id}>")
}

/// The two fields shared by revocation and reason-change events.
fn moderator_reason_fields(moderator: &str, reason: &str) -> Vec<(String, String)> {
    vec![
        (
            t!("log.field.moderator").to_string(),
            format!("<@{moderator}>"),
        ),
        (t!("log.field.reason").to_string(), reason.to_string()),
    ]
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
mod tests;
