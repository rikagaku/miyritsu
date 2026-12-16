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
#[derive(Debug, Clone)]
pub struct ReportData {
    pub reported_user: String,
    pub reporter: String,
    pub message_link: String,
    pub content: String,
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

/// Build the embed posted in the preset's log channel.
pub fn report_embed(data: &ReportData) -> CreateEmbed {
    let description = if data.content.is_empty() {
        t!(
            "report.embed.fallback",
            reported = data.reported_user,
            reporter = data.reporter
        )
        .to_string()
    } else {
        data.content.clone()
    };

    let mut embed = CreateEmbed::new()
        .title(t!("report.embed.title").to_string())
        .description(description)
        .field(
            t!("log.field.reported_by").to_string(),
            data.reporter.clone(),
            true,
        )
        .field(
            t!("log.field.message").to_string(),
            data.message_link.clone(),
            true,
        )
        .timestamp(data.created_at);

    if let Some(reason) = &data.reason {
        embed = embed.field(t!("log.field.reason").to_string(), reason.clone(), false);
    }

    if let Some(url) = &data.attachment_url {
        embed = embed.image(url.clone());
    }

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

/// Post the report to the preset's log channel.
pub async fn post_report(
    http: &serenity::Http,
    preset: &AutoReportPreset,
    data: &ReportData,
) -> Result<(), BotErr> {
    let log_channel = ChannelId::new(preset.log_chat_id.parse().map_err(|_| {
        BotErr::new(
            "invalid log channel id in preset",
            ErrorKind::CorruptedFile,
            crate::handlers::error::ErrorOrigin::Internal,
        )
    })?);

    let embed = report_embed(data);
    log_channel
        .send_message(http, CreateMessage::new().embed(embed))
        .await?;

    Ok(())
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

/// Handle a matched reaction: ask for a reason and post the report.
pub async fn handle_report(
    http: &serenity::Http,
    preset: &AutoReportPreset,
    reporter: UserId,
    message_id: MessageId,
    channel_id: ChannelId,
) -> Result<(), BotErr> {
    let message = channel_id.message(http, message_id).await?;
    let reported_user = message.author.name.clone();
    let reason = ask_reason(http, reporter, &reported_user).await;

    let data = ReportData {
        reported_user,
        reporter: format!("<@{}>", reporter.get()),
        message_link: message.link(),
        content: message.content.clone(),
        reason,
        attachment_url: message.attachments.first().map(|a| a.url.clone()),
        created_at: chrono::Utc::now(),
    };

    post_report(http, preset, &data).await?;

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

    if let Err(err) = handle_report(http.as_ref(), preset, reporter, message_id, channel_id).await {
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
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;

    #[test]
    fn reason_is_trimmed_and_limited() {
        assert_eq!(
            ReportData::sanitized_reason(Some("  spam  ".into())),
            Some("spam".into())
        );
        assert_eq!(ReportData::sanitized_reason(Some("   ".into())), None);
        assert_eq!(ReportData::sanitized_reason(None), None);

        let long = "x".repeat(MAX_REASON_LEN + 50);
        let result = ReportData::sanitized_reason(Some(long)).unwrap();
        assert_eq!(result.chars().count(), MAX_REASON_LEN);
    }

    fn data(reason: Option<&str>) -> ReportData {
        ReportData {
            reported_user: "spammer".into(),
            reporter: "<@7>".into(),
            message_link: "https://discord.com/x".into(),
            content: "bad words".into(),
            reason: reason.map(str::to_string),
            attachment_url: None,
            created_at: chrono::Utc::now(),
        }
    }

    #[test]
    fn report_embed_carries_the_report_fields() {
        let json = serde_json::to_value(report_embed(&data(None))).unwrap();
        assert_eq!(json["title"], "Report");
        assert_eq!(json["description"], "bad words");
        let fields = json["fields"].as_array().unwrap();
        assert!(fields.iter().any(|f| f["name"] == "Reported by"));
        assert!(fields.iter().any(|f| f["name"] == "Message"));
        assert!(!fields.iter().any(|f| f["name"] == "Reason"));
    }

    #[test]
    fn report_embed_includes_the_reason_when_given() {
        let json = serde_json::to_value(report_embed(&data(Some("rude")))).unwrap();
        let fields = json["fields"].as_array().unwrap();
        assert!(fields
            .iter()
            .any(|f| f["name"] == "Reason" && f["value"] == "rude"));
    }

    #[test]
    fn report_embed_falls_back_when_content_is_empty() {
        let mut empty = data(None);
        empty.content = String::new();
        let json = serde_json::to_value(report_embed(&empty)).unwrap();
        let description = json["description"].as_str().unwrap();
        assert!(description.contains("spammer"));
        assert!(description.contains("<@7>"));
    }

    #[test]
    fn prompt_mentions_the_user_and_limit() {
        let prompt = reason_prompt("someone");
        assert!(prompt.contains("someone"));
        assert!(prompt.contains(&MAX_REASON_LEN.to_string()));
    }

    #[test]
    fn parses_stored_guild_ids() {
        assert_eq!(guild_id_from("42").map(|id| id.get()), Some(42));
        assert_eq!(guild_id_from("not-a-number"), None);
        assert_eq!(guild_id_from(""), None);
    }

    fn dm_message(id: u64, author: UserId, content: &str) -> serenity::Message {
        let mut message = serenity::Message::default();
        message.id = MessageId::new(id);
        // `User` is non-exhaustive; build it from its Discord JSON shape.
        message.author = serde_json::from_value(serde_json::json!({
            "id": author.get().to_string(),
            "username": "user",
            "discriminator": "0",
        }))
        .expect("valid user json");
        message.content = content.into();
        message
    }

    fn dm_user() -> UserId {
        UserId::new(7)
    }

    #[test]
    fn the_first_reply_is_taken_even_before_the_first_poll() {
        // #79: the waiter used to mark the newest author message as
        // "seen" on the first pass, so a quick reply was swallowed and
        // only a SECOND message was ever accepted.
        let reply = dm_message(30, dm_user(), "the reason");
        let after = Some(MessageId::new(20)); // the prompt baseline

        assert_eq!(
            first_reply_after(&[reply], dm_user(), after).as_deref(),
            Some("the reason")
        );
    }

    #[test]
    fn older_conversation_messages_are_never_taken_as_the_reason() {
        // #79: the old waiter returned the second-newest author message,
        // which could be from a previous conversation (it went to the logs
        // as a "reason").
        let messages = vec![
            dm_message(50, dm_user(), "the reason"), // the actual reply
            dm_message(40, dm_user(), "old chat"),   // previous conversation
            dm_message(30, dm_user(), "older chat"), // previous conversation
        ];
        let after = Some(MessageId::new(45)); // newer than the old chat

        assert_eq!(
            first_reply_after(&messages, dm_user(), after).as_deref(),
            Some("the reason")
        );
    }

    #[test]
    fn only_messages_newer_than_the_baseline_count() {
        let messages = vec![dm_message(10, dm_user(), "before the prompt")];

        // Strictly newer: the baseline itself is excluded.
        assert_eq!(
            first_reply_after(&messages, dm_user(), Some(MessageId::new(10))),
            None
        );

        // Without a baseline (fetch failed), the next message counts.
        assert_eq!(
            first_reply_after(&messages, dm_user(), None).as_deref(),
            Some("before the prompt")
        );
    }

    #[test]
    fn the_prompt_and_other_people_are_not_replies() {
        let reporter = dm_user();
        let messages = vec![
            dm_message(20, UserId::new(9), "someone else's message"),
            dm_message(15, UserId::new(1), "the bot's prompt"),
        ];
        assert_eq!(
            first_reply_after(&messages, reporter, Some(MessageId::new(10))),
            None
        );
    }

    #[test]
    fn no_reply_yet_is_none() {
        assert_eq!(
            first_reply_after(&[], dm_user(), Some(MessageId::new(1))),
            None
        );
    }

    #[test]
    fn the_feedback_text_resolves() {
        // #80: the confirmation must be localized, never the raw key.
        let feedback = report_feedback();
        assert!(!feedback.contains("report.sent"), "{feedback}");
        assert!(feedback.contains("staff"), "{feedback}");
    }
}
