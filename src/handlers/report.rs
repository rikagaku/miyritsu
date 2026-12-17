//! Autoreport report flow: an emoji reaction on a watched message opens a DM
//! dialog asking for a reason, then posts a report embed in the log channel.

use poise::serenity_prelude as serenity;
use serenity::all::{ChannelId, CreateEmbed, CreateMessage, MessageId, UserId};
use std::sync::Arc;
use tracing::{debug, warn};

use crate::{
    db::domain::AutoReportPreset,
    handlers::error::{BotErr, ErrorKind},
    BotData,
};

/// Maximum length accepted for a free-text reason.
pub const MAX_REASON_LEN: usize = 200;

/// Everything needed to build a report embed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportData {
    /// The reported user's display name (embed author line).
    pub reported_user_name: String,
    pub reported_user_id: String,
    /// The reported user's avatar, shown as the thumbnail (#95).
    pub reported_user_avatar: Option<String>,
    pub reporter_id: String,
    /// The reporter's display name, for the footer (#95).
    pub reporter_name: Option<String>,
    pub message_link: String,
    pub reason: Option<String>,
    pub attachment_url: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl ReportData {
    /// Trim and clamp the reason to Discord's limit.
    pub fn sanitized_reason(reason: Option<String>) -> Option<String> {
        reason
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
            .map(|text| {
                if text.chars().count() > MAX_REASON_LEN {
                    text.chars().take(MAX_REASON_LEN).collect()
                } else {
                    text
                }
            })
    }
}

/// The red sidebar color of a report embed (#95).
const REPORT_COLOR: u32 = 0xed4245;

/// The embed fields of a report: mentions with ids, counter, reason.
fn report_fields(data: &ReportData, counter: u64) -> Vec<(String, String, bool)> {
    let mut fields = vec![
        (
            t!("report.embed.reported_user").to_string(),
            format!("<@{}> ({})", data.reported_user_id, data.reported_user_id),
            true,
        ),
        (
            t!("report.embed.reporter").to_string(),
            format!("<@{}> ({})", data.reporter_id, data.reporter_id),
            true,
        ),
        (
            t!("report.embed.counter").to_string(),
            counter.to_string(),
            true,
        ),
    ];

    if let Some(reason) = &data.reason {
        fields.push((t!("log.field.reason").to_string(), reason.clone(), false));
    }

    fields
}

/// Build the report embed in the v1 layout (#95).
///
/// The embed author is the reported user (with their avatar); the
/// description names both parties and links to the message; the fields
/// carry mentions with ids, the reason and the report counter; the footer
/// names the reporter.
pub fn report_embed(data: &ReportData, counter: u64) -> CreateEmbed {
    let summary = t!(
        "report.embed.summary",
        reported = format!("<@{}>", data.reported_user_id),
        reporter = format!("<@{}>", data.reporter_id)
    )
    .to_string();
    let shortcut = t!("report.embed.shortcut").to_string();
    let description = format!("{summary}\n[{shortcut}]({})", data.message_link);

    // The author line shows the reported user; Discord renders their
    // avatar beside it when available (#95).
    let author = serenity::CreateEmbedAuthor::new(&data.reported_user_name);
    let author = match &data.reported_user_avatar {
        Some(avatar) => author.icon_url(avatar.clone()),
        None => author,
    };

    let mut embed = CreateEmbed::new()
        .author(author)
        .title(t!("report.embed.title").to_string())
        .description(description)
        .color(REPORT_COLOR);
    for (name, value, inline) in report_fields(data, counter) {
        embed = embed.field(name, value, inline);
    }

    if let Some(url) = &data.attachment_url {
        embed = embed.image(url.clone());
    }

    if let Some(avatar) = &data.reported_user_avatar {
        embed = embed.thumbnail(avatar.clone());
    }

    // Discord renders the timestamp beside the footer in the viewer's locale.
    let footer = format!(
        "@{}",
        data.reporter_name.as_deref().unwrap_or(&data.reporter_id)
    );
    embed = embed
        .footer(serenity::CreateEmbedFooter::new(footer))
        .timestamp(data.created_at);

    embed
}

/// Prompt text sent in DM asking for the report reason.
pub fn reason_prompt(reported_user: &str) -> String {
    t!(
        "report.reason_prompt",
        reported_user = reported_user,
        max_len = MAX_REASON_LEN
    )
    .to_string()
}

/// Ask the reporter for a reason via DM.
///
/// Returns `None` when the user cannot be reached (DMs closed) — the report is
/// still posted, just without a reason.
///
/// The reply baseline is captured **before** the prompt is sent, so any
/// message the reporter writes afterwards is a reply, whatever the moment
/// it arrives (#79).
pub async fn ask_reason(
    http: &serenity::Http,
    reporter: UserId,
    reported_user: &str,
) -> Option<String> {
    let dm = match reporter.create_dm_channel(http).await {
        Ok(channel) => channel,
        Err(err) => {
            debug!(%err, "could not open DM with reporter");
            return None;
        }
    };

    let after = newest_message_id(http, dm.id).await;

    if let Err(err) = dm.id.say(http, reason_prompt(reported_user)).await {
        debug!(%err, "could not send the reason prompt");
        return None;
    }

    // Wait for the next DM from this user, with a timeout.
    match wait_for_dm(http, dm.id, reporter, after).await {
        Ok(Some(text)) => ReportData::sanitized_reason(Some(text)),
        Ok(None) => None,
        Err(err) => {
            warn!(%err, "failed while waiting for the report reason");
            None
        }
    }
}

/// The newest message id in a channel, as the reply baseline.
///
/// `None` when the channel has no messages or the fetch fails; the waiter
/// then accepts the reporter's next message unconditionally.
async fn newest_message_id(http: &serenity::Http, channel_id: ChannelId) -> Option<MessageId> {
    channel_id
        .messages(http, serenity::GetMessages::new().limit(1))
        .await
        .ok()?
        .first()
        .map(|message| message.id)
}

/// Wait for the reporter's reply, with a timeout.
///
/// `after` is the pre-prompt baseline: only messages newer than it count.
async fn wait_for_dm(
    http: &serenity::Http,
    channel_id: ChannelId,
    author: UserId,
    after: Option<MessageId>,
) -> Result<Option<String>, BotErr> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(300);

    loop {
        if tokio::time::Instant::now() >= deadline {
            return Ok(None);
        }

        let messages = channel_id
            .messages(http, serenity::GetMessages::new().limit(5))
            .await?;
        if let Some(reply) = first_reply_after(&messages, author, after) {
            return Ok(Some(reply));
        }

        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}

/// The first reply of `author` to the prompt, from newest-first `messages`.
///
/// Every author message newer than the `after` baseline is a reply — the
/// newest one wins. Older messages belong to a previous conversation and
/// are ignored, as is the baseline itself (#79).
pub fn first_reply_after(
    messages: &[serenity::Message],
    author: UserId,
    after: Option<MessageId>,
) -> Option<String> {
    messages
        .iter()
        .filter(|message| message.author.id == author)
        .find(|message| after.is_none_or(|base| message.id > base))
        .map(|message| message.content.clone())
}

/// The DM confirmation sent to the reporter once the report is posted (#80).
pub fn report_feedback() -> String {
    t!("report.sent").to_string()
}

/// DM the reporter a confirmation that their report reached the staff.
///
/// Best effort: a closed DM never fails the report itself.
pub async fn send_feedback(http: &serenity::Http, reporter: UserId) {
    match reporter.create_dm_channel(http).await {
        Ok(dm) => {
            if let Err(err) = dm.id.say(http, report_feedback()).await {
                debug!(%err, "could not send the report feedback");
            }
        }
        Err(err) => debug!(%err, "could not open DM for the report feedback"),
    }
}

/// Build the report data for one report (#95 layout).
async fn build_report_data(
    http: &serenity::Http,
    reporter: UserId,
    message: &serenity::Message,
    reason: Option<String>,
) -> ReportData {
    // One REST call buys the footer the reporter's name (#95).
    let reporter_name = match reporter.to_user(http).await {
        Ok(user) => Some(user.name),
        Err(_) => None,
    };

    ReportData {
        reported_user_name: message.author.name.clone(),
        reported_user_id: message.author.id.get().to_string(),
        reported_user_avatar: message.author.avatar_url(),
        reporter_id: reporter.get().to_string(),
        reporter_name,
        message_link: message.link(),
        reason,
        attachment_url: message.attachments.first().map(|a| a.url.clone()),
        created_at: chrono::Utc::now(),
    }
}

/// Publish or refresh the log embed of a reported message (#94).
///
/// The first report posts the embed; every further reporter edits it in
/// place, incrementing the counter.
async fn post_or_edit_log_embed(
    http: &serenity::Http,
    data: &BotData,
    preset: &AutoReportPreset,
    message_key: &str,
    report_data: &ReportData,
) -> Result<(), BotErr> {
    let count = data
        .repositories
        .presets
        .reporter_count(&preset.guild_id, &preset.name, message_key)
        .await?;
    let embed = report_embed(report_data, count);

    let log_channel = parse_channel(&preset.log_chat_id)?;

    match data
        .repositories
        .presets
        .report_log(&preset.guild_id, &preset.name, message_key)
        .await?
    {
        Some((stored_channel, stored_message)) => {
            // Edit the existing embed in place (#94): the counter grows
            // without duplicating the message.
            let channel = parse_channel(&stored_channel)?;
            let stored_id = parse_message(&stored_message)?;
            channel
                .edit_message(http, stored_id, serenity::EditMessage::new().embed(embed))
                .await?;
        }
        None => {
            let sent = log_channel
                .send_message(http, CreateMessage::new().embed(embed))
                .await?;
            data.repositories
                .presets
                .set_report_log(
                    &preset.guild_id,
                    &preset.name,
                    message_key,
                    &preset.log_chat_id.clone(),
                    &sent.id.get().to_string(),
                )
                .await?;
        }
    }

    Ok(())
}

fn parse_channel(raw: &str) -> Result<ChannelId, BotErr> {
    raw.parse::<u64>().map(ChannelId::new).map_err(|_| {
        BotErr::new(
            "invalid log channel id in preset",
            ErrorKind::CorruptedFile,
            crate::handlers::error::ErrorOrigin::Internal,
        )
    })
}

fn parse_message(raw: &str) -> Result<MessageId, BotErr> {
    raw.parse::<u64>().map(MessageId::new).map_err(|_| {
        BotErr::new(
            "invalid log message id in preset",
            ErrorKind::CorruptedFile,
            crate::handlers::error::ErrorOrigin::Internal,
        )
    })
}

/// Handle a matched reaction: ask for a reason and post the report.
///
/// The report embed is posted once per message and edited in place for
/// every further reporter, incrementing the counter (#94).
pub async fn handle_report(
    http: &serenity::Http,
    data: &BotData,
    preset: &AutoReportPreset,
    reporter: UserId,
    message_id: MessageId,
    channel_id: ChannelId,
) -> Result<(), BotErr> {
    let message = channel_id.message(http, message_id).await?;
    let reason = ask_reason(http, reporter, &message.author.name).await;
    let report_data = build_report_data(http, reporter, &message, reason).await;

    post_or_edit_log_embed(
        http,
        data,
        preset,
        &message_id.get().to_string(),
        &report_data,
    )
    .await?;

    // Let the reporter know the report reached the staff (#80).
    send_feedback(http, reporter).await;

    Ok(())
}

/// Convenience used by the event router.
///
/// Logs the failure and still returns it, so the caller can compensate
/// (free the reported message, #87).
pub async fn handle_reaction(
    http: Arc<serenity::Http>,
    data: &BotData,
    preset: &AutoReportPreset,
    reporter: UserId,
    message_id: MessageId,
    channel_id: ChannelId,
) -> Result<(), BotErr> {
    if let Some(guild_id) = guild_id_from(&preset.guild_id) {
        if let Ok(message) = channel_id.message(http.as_ref(), message_id).await {
            crate::handlers::event_log::emit(
                http.clone(),
                data,
                guild_id,
                crate::handlers::event_log::LogEvent::Report {
                    preset: preset.name.clone(),
                    reporter: reporter.get().to_string(),
                    message_link: message.link(),
                },
            )
            .await;
        }
    }

    if let Err(err) = handle_report(
        http.as_ref(),
        data,
        preset,
        reporter,
        message_id,
        channel_id,
    )
    .await
    {
        crate::handlers::log::report(Some(http.as_ref()), None, &err).await;
        return Err(err);
    }

    Ok(())
}

/// Parse a stored guild id into a `GuildId`.
fn guild_id_from(raw: &str) -> Option<serenity::all::GuildId> {
    raw.parse::<u64>().ok().map(serenity::all::GuildId::new)
}

#[cfg(test)]
mod tests;
