use poise::serenity_prelude as serenity;
use serenity::all::ChannelId;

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
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;
    Ok(PresetHandler::emotes(
        ctx.data().repositories.presets.clone(),
        guild_id.get().to_string(),
    ))
}

fn describe(presets: &[crate::db::domain::AutoReportPreset]) -> serenity::CreateEmbed {
    if presets.is_empty() {
        return serenity::CreateEmbed::new()
            .title(t!("autoemote.list.title").to_string())
            .description(t!("autoemote.list.empty").to_string());
    }

    let description = presets
        .iter()
        .map(|p| {
            t!(
                "autoemote.list.entry",
                name = p.name,
                chat = p.chat_id,
                emoji = p.emoji
            )
            .to_string()
        })
        .collect::<String>();

    serenity::CreateEmbed::new()
        .title(t!("autoemote.list.title").to_string())
        .description(description)
}

/// Manage autoemote presets (the bot reacts to every new message).
#[poise::command(
    slash_command,
    guild_only,
    subcommands("create", "edit", "remove", "list")
)]
pub async fn autoemote(_ctx: Context<'_>) -> Result<(), BotErr> {
    Ok(())
}

/// Create an autoemote preset.
#[poise::command(slash_command, guild_only)]
pub async fn create(
    ctx: Context<'_>,
    #[description = "Unique preset name"] name: String,
    #[description = "Channel to react in"] chat: serenity::GuildChannel,
    #[description = "Emoji to react with"] emote: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let (emoji, emoji_id, custom_emoji) = crate::utils::filter::split_emoji(&emote);

    let preset = handler
        .create(NewPreset {
            kind: PresetKind::Emote,
            name,
            // Autoemote has no report channel; reuse the watched one.
            chat_id: channel_id(chat.id),
            log_chat_id: channel_id(chat.id),
            emoji,
            emoji_id,
            custom_emoji,
        })
        .await?;

    ctx.say(t!("reply.autoemote.created", name = preset.name))
        .await?;
    Ok(())
}

/// Edit an autoemote preset.
#[poise::command(slash_command, guild_only)]
pub async fn edit(
    ctx: Context<'_>,
    #[description = "Preset to edit"] name: String,
    #[description = "New name"] new_name: Option<String>,
    #[description = "New channel"] chat: Option<serenity::GuildChannel>,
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
    let chat_id = chat.map(|c| channel_id(c.id));

    handler
        .edit(
            &name,
            PresetEdit {
                new_name,
                chat_id: chat_id.clone(),
                log_chat_id: chat_id,
                emoji,
                emoji_id,
                custom_emoji,
            },
        )
        .await?;

    ctx.say(t!("reply.autoemote.updated", name = name)).await?;
    Ok(())
}

/// Remove an autoemote preset.
#[poise::command(slash_command, guild_only)]
pub async fn remove(
    ctx: Context<'_>,
    #[description = "Preset to remove"] name: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let preset = handler.find(&name).await?.ok_or_else(|| {
        BotErr::user(
            format!("preset `{name}` was not found"),
            ErrorKind::NotFound,
        )
    })?;

    if preset.kind != PresetKind::Emote {
        return Err(BotErr::user(
            format!("`{name}` is not an autoemote preset"),
            ErrorKind::InvalidValue,
        ));
    }

    handler.remove(&name).await?;
    ctx.say(t!("reply.autoemote.removed", name = name)).await?;
    Ok(())
}

/// List autoemote presets.
#[poise::command(slash_command, guild_only)]
pub async fn list(
    ctx: Context<'_>,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let presets = handler.list().await?;
    ctx.send(poise::CreateReply::default().embed(describe(&presets)))
        .await?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;

    fn preset(name: &str, chat: &str, emoji: &str) -> crate::db::domain::AutoReportPreset {
        crate::db::domain::AutoReportPreset {
            id: "1".into(),
            guild_id: "g".into(),
            name: name.into(),
            kind: PresetKind::Emote,
            chat_id: chat.into(),
            log_chat_id: chat.into(),
            emoji: emoji.into(),
            emoji_id: None,
            custom_emoji: false,
            react_new_messages: true,
            already_reported: vec![],
        }
    }

    #[test]
    fn describe_reports_when_there_are_no_presets() {
        let json = serde_json::to_value(describe(&[])).unwrap();
        assert_eq!(json["title"], "Autoemote presets");
        assert_eq!(json["description"], "No presets configured.");
    }

    #[test]
    fn describe_lists_each_preset() {
        let presets = vec![preset("react", "100", "⭐")];
        let json = serde_json::to_value(describe(&presets)).unwrap();
        let description = json["description"].as_str().unwrap();
        assert!(description.contains("react"));
        assert!(description.contains("⭐"));
        assert!(description.contains("<#100>"));
    }
}
