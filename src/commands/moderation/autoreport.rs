use poise::serenity_prelude as serenity;
use serenity::all::{ChannelId, GuildId};
use std::collections::HashMap;

use crate::{
    db::domain::PresetKind,
    handlers::{
        error::{BotErr, ErrorKind},
        preset::{NewPreset, PresetEdit, PresetHandler},
    },
    utils::matchs,
    Context,
};

fn channel_id(id: ChannelId) -> String {
    id.get().to_string()
}

async fn handler(ctx: Context<'_>) -> Result<PresetHandler, BotErr> {
    let error_msg = t!("use.command.only_server").to_string();
    let guild_id: GuildId = matchs::required_guild_id(&ctx, &error_msg).await?;
    Ok(PresetHandler::reports(
        ctx.data().repositories.presets.clone(),
        guild_id.get().to_string(),
    ))
}

fn describe(
    presets: &[crate::db::domain::AutoReportPreset],
    reported_counts: &HashMap<String, u64>,
) -> serenity::CreateEmbed {
    if presets.is_empty() {
        return serenity::CreateEmbed::new()
            .title("Autoreport presets")
            .description("No presets configured.");
    }

    let mut description = String::new();
    for preset in presets {
        description.push_str(&t!(
            "autoreport.describe.entry",
            name = preset.name,
            chat = preset.chat_id,
            log = preset.log_chat_id,
            emoji = preset.emoji,
            reported = reported_counts.get(&preset.name).copied().unwrap_or(0)
        ));
    }

    serenity::CreateEmbed::new()
        .title("Autoreport presets")
        .description(description)
}

/// Manage autoreport presets.
#[poise::command(
    slash_command,
    guild_only,
    subcommands("create", "edit", "remove", "list", "revert", "report")
)]
pub async fn autoreport(_ctx: Context<'_>) -> Result<(), BotErr> {
    Ok(())
}

/// Create an autoreport preset.
#[poise::command(slash_command, guild_only)]
pub async fn create(
    ctx: Context<'_>,
    #[description = "Unique preset name (letters, numbers, underscores)"] name: String,
    #[description = "Channel to watch"] chat: serenity::GuildChannel,
    #[description = "Channel to send reports to"] log_chat: serenity::GuildChannel,
    #[description = "Emoji users react with (unicode or custom)"] emote: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let (emoji, emoji_id, custom_emoji) = crate::utils::filter::split_emoji(&emote);

    let preset = handler
        .create(NewPreset {
            kind: PresetKind::Report,
            name,
            chat_id: channel_id(chat.id),
            log_chat_id: channel_id(log_chat.id),
            emoji,
            emoji_id,
            custom_emoji,
        })
        .await
        .map_err(localize)?;

    ctx.say(t!("reply.autoreport.created", name = preset.name))
        .await?;
    Ok(())
}

/// Edit an existing preset.
#[poise::command(slash_command, guild_only)]
pub async fn edit(
    ctx: Context<'_>,
    #[description = "Preset to edit"] name: String,
    #[description = "New name"] new_name: Option<String>,
    #[description = "New watched channel"] chat: Option<serenity::GuildChannel>,
    #[description = "New log channel"] log_chat: Option<serenity::GuildChannel>,
    #[description = "New emoji"] emote: Option<String>,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let (emoji, emoji_id, custom_emoji) = match emote {
        Some(emote) => {
            let (e, id, custom) = crate::utils::filter::split_emoji(&emote);
            (Some(e), id, Some(custom))
        }
        None => (None, None, None),
    };

    handler
        .edit(
            &name,
            PresetEdit {
                new_name,
                chat_id: chat.map(|c| channel_id(c.id)),
                log_chat_id: log_chat.map(|c| channel_id(c.id)),
                emoji,
                emoji_id,
                custom_emoji,
            },
        )
        .await
        .map_err(localize)?;

    ctx.say(t!("reply.autoreport.updated", name = name)).await?;
    Ok(())
}

/// Remove a preset.
#[poise::command(slash_command, guild_only)]
pub async fn remove(
    ctx: Context<'_>,
    #[description = "Preset to remove"] name: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    handler.remove(&name).await.map_err(localize)?;

    ctx.say(t!("reply.autoreport.removed", name = name)).await?;
    Ok(())
}

/// List all presets.
#[poise::command(slash_command, guild_only)]
pub async fn list(
    ctx: Context<'_>,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;
    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    let presets = handler.list().await?;
    let counts: HashMap<String, u64> = ctx
        .data()
        .repositories
        .presets
        .report_counts(&guild_id.get().to_string())
        .await?
        .into_iter()
        .collect();
    ctx.send(poise::CreateReply::default().embed(describe(&presets, &counts)))
        .await?;
    Ok(())
}

/// Reopen a reported message so it can be reported again.
#[poise::command(slash_command, guild_only)]
pub async fn revert(
    ctx: Context<'_>,
    #[description = "Preset name"] name: String,
    #[description = "Message id (or a message link)"] message_id: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let id = parse_message_ref(&message_id)
        .map(|reference| reference.message_id)
        .ok_or_else(|| {
            BotErr::user(
                t!("reply.autoreport.invalid_message_id").to_string(),
                ErrorKind::InvalidValue,
            )
        })?;

    if handler.revert_report(&name, &id).await.map_err(localize)? {
        ctx.say(t!("reply.autoreport.reverted", name = name))
            .await?;
    } else {
        ctx.say(t!("reply.autoreport.not_reported", name = name))
            .await?;
    }

    Ok(())
}

/// A message reference parsed from user input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRef {
    /// Channel from a message link; `None` for a raw message id.
    pub channel_id: Option<String>,
    pub message_id: String,
}

/// Parse a raw message id or a Discord message link.
///
/// Links look like `https://discord.com/channels/<guild>/<channel>/<message>`.
/// A link yields the channel id; a raw id leaves it unknown so the caller
/// can fall back to the current channel.
pub fn parse_message_ref(input: &str) -> Option<MessageRef> {
    let candidate = input.trim().trim_end_matches('/');

    let id_of = |value: &str| {
        if !value.is_empty() && value.chars().all(|c| c.is_ascii_digit()) {
            Some(value.to_string())
        } else {
            None
        }
    };

    let parts: Vec<&str> = candidate.split('/').filter(|p| !p.is_empty()).collect();

    // Anchor on the `channels` segment so a partial link is not mistaken
    // for a message: a real link needs guild, channel and message after it.
    if let Some(anchor) = parts.iter().position(|part| *part == "channels") {
        let tail = &parts[anchor + 1..];
        if tail.len() < 3 {
            return None;
        }
        // `<channel>` may be an id or `@me` (DMs); only keep numeric ids.
        return Some(MessageRef {
            channel_id: id_of(tail[1]),
            message_id: id_of(tail[2])?,
        });
    }

    Some(MessageRef {
        channel_id: None,
        message_id: id_of(candidate)?,
    })
}

/// Turn a parsed reference into the channel it should be read from.
pub fn resolve_channel(reference: &MessageRef, fallback: ChannelId) -> ChannelId {
    reference
        .channel_id
        .as_ref()
        .and_then(|id| id.parse::<u64>().ok())
        .map(ChannelId::new)
        .unwrap_or(fallback)
}

/// Report a specific message through the preset watching its channel.
#[poise::command(slash_command, guild_only)]
pub async fn report(
    ctx: Context<'_>,
    #[description = "Message id or link to report"] message: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let reference = parse_message_ref(&message).ok_or_else(invalid_message)?;
    let channel_id = resolve_channel(&reference, ctx.channel_id());
    let message_id = reference
        .message_id
        .parse()
        .map(serenity::all::MessageId::new)
        .map_err(|_| invalid_message())?;

    let preset = handler
        .find_report_by_chat(&channel_id.get().to_string())
        .await?
        .ok_or_else(|| {
            BotErr::user(
                t!("reply.autoreport.no_preset_for_chat").to_string(),
                ErrorKind::NotFound,
            )
        })?;

    // The claim decides "already reported" atomically (#87).
    let reported_now =
        record_and_send(ctx, &preset, &reference.message_id, message_id, channel_id).await?;

    if reported_now {
        ctx.say(t!("reply.autoreport.reported", name = preset.name))
            .await?;
    }
    Ok(())
}

/// Mark the message as reported and post the report.
///
/// Returns `true` when this call reported the message; `false` when it was
/// already reported (and the "already reported" reply was sent). The mark
/// is the atomic claim (#87): the first caller reports, later ones are
/// no-ops. A failed report delivery frees the message again so it can be
/// reported later.
async fn record_and_send(
    ctx: Context<'_>,
    preset: &crate::db::domain::AutoReportPreset,
    message_id_raw: &str,
    message_id: serenity::all::MessageId,
    channel_id: serenity::all::ChannelId,
) -> Result<bool, BotErr> {
    let claimed = ctx
        .data()
        .repositories
        .presets
        .mark_reported(&preset.guild_id, &preset.name, message_id_raw)
        .await?;

    if !claimed {
        ctx.say(t!("reply.autoreport.already_reported", name = preset.name))
            .await?;
        return Ok(false);
    }

    let result = crate::handlers::report::handle_reaction(
        ctx.serenity_context().http.clone(),
        ctx.data(),
        preset,
        ctx.author().id,
        message_id,
        channel_id,
    )
    .await;

    if result.is_err() {
        let _ = ctx
            .data()
            .repositories
            .presets
            .unmark_reported(&preset.guild_id, &preset.name, message_id_raw)
            .await;
    }

    result.map(|_| true)
}

/// The user-facing error for an unusable message reference.
fn invalid_message() -> BotErr {
    BotErr::user(
        t!("reply.autoreport.invalid_message_id").to_string(),
        ErrorKind::InvalidValue,
    )
}

/// Turn internal validation errors into user-facing errors where appropriate.
fn localize(err: BotErr) -> BotErr {
    if err.is_user_error() {
        return err;
    }
    BotErr::new(
        t!("reply.internal_error").to_string(),
        ErrorKind::Other,
        crate::handlers::error::ErrorOrigin::Internal,
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::{describe, parse_message_ref, resolve_channel, MessageRef};
    use crate::db::domain::PresetKind;
    use serenity::all::ChannelId;
    use std::collections::HashMap;

    fn preset(name: &str) -> crate::db::domain::AutoReportPreset {
        crate::db::domain::AutoReportPreset {
            id: "1".into(),
            guild_id: "g".into(),
            name: name.into(),
            kind: PresetKind::Report,
            chat_id: "100".into(),
            log_chat_id: "200".into(),
            emoji: "⭐".into(),
            emoji_id: None,
            custom_emoji: false,
            react_new_messages: true,
        }
    }

    #[test]
    fn describe_reports_when_there_are_no_presets() {
        let json = serde_json::to_value(describe(&[], &HashMap::new())).unwrap();
        assert_eq!(json["description"], "No presets configured.");
    }

    #[test]
    fn describe_lists_each_preset_with_its_report_count() {
        let mut counts = HashMap::new();
        counts.insert("main".to_string(), 3u64);
        let json = serde_json::to_value(describe(&[preset("main")], &counts)).unwrap();
        let description = json["description"].as_str().unwrap();
        assert!(description.contains("main"));
        assert!(description.contains("<#100>"));
        assert!(description.contains("<#200>"));
        assert!(description.contains("3"));
    }

    #[test]
    fn describe_assumes_zero_reports_when_a_preset_has_none() {
        let json = serde_json::to_value(describe(&[preset("main")], &HashMap::new())).unwrap();
        let description = json["description"].as_str().unwrap();
        assert!(description.contains("0"), "{description}");
    }

    #[test]
    fn accepts_a_raw_id_without_a_channel() {
        assert_eq!(
            parse_message_ref("123456789"),
            Some(MessageRef {
                channel_id: None,
                message_id: "123456789".into()
            })
        );
        assert_eq!(
            parse_message_ref("  42  ").unwrap().message_id,
            "42".to_string()
        );
    }

    #[test]
    fn a_link_yields_the_channel_and_message() {
        assert_eq!(
            parse_message_ref("https://discord.com/channels/1/2/999"),
            Some(MessageRef {
                channel_id: Some("2".into()),
                message_id: "999".into()
            })
        );
        // A trailing slash is tolerated.
        assert_eq!(
            parse_message_ref("https://discord.com/channels/1/2/999/")
                .unwrap()
                .message_id,
            "999".to_string()
        );
    }

    #[test]
    fn a_dm_link_uses_the_channel_after_me() {
        // DM links are `channels/@me/<channel>/<message>`.
        assert_eq!(
            parse_message_ref("https://discord.com/channels/@me/555/999"),
            Some(MessageRef {
                channel_id: Some("555".into()),
                message_id: "999".into()
            })
        );
    }

    #[test]
    fn rejects_partial_links_and_garbage() {
        assert_eq!(parse_message_ref("https://discord.com/channels/1/2"), None);
        assert_eq!(parse_message_ref("https://discord.com/channels/1"), None);
        assert_eq!(parse_message_ref("https://discord.com/channels"), None);
        assert_eq!(
            parse_message_ref("https://discord.com/channels/1/2/abc"),
            None
        );
        assert_eq!(parse_message_ref("not-an-id"), None);
        assert_eq!(parse_message_ref(""), None);
    }

    #[test]
    fn resolves_the_link_channel_or_falls_back() {
        let fallback = ChannelId::new(77);
        let linked = MessageRef {
            channel_id: Some("42".into()),
            message_id: "1".into(),
        };
        assert_eq!(resolve_channel(&linked, fallback), ChannelId::new(42));

        let raw = MessageRef {
            channel_id: None,
            message_id: "1".into(),
        };
        assert_eq!(resolve_channel(&raw, fallback), fallback);
    }
}
