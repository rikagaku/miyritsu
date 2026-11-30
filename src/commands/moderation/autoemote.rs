use poise::serenity_prelude as serenity;
use serenity::all::{ChannelId, ReactionType};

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
    Ok(PresetHandler::new(
        ctx.data().repositories.presets.clone(),
        guild_id.get().to_string(),
    ))
}

/// Resolve a stored emoji into something serenity can react with.
pub fn reaction_type(emoji: &str, emoji_id: Option<&str>, custom: bool) -> Option<ReactionType> {
    if custom {
        let id = emoji_id?.parse().ok()?;
        // A custom emoji needs its name; fall back to a placeholder if absent.
        return Some(ReactionType::Custom {
            animated: false,
            id,
            name: Some(emoji.to_string()),
        });
    }

    Some(ReactionType::Unicode(emoji.to_string()))
}

fn describe(presets: &[crate::db::domain::AutoReportPreset]) -> serenity::CreateEmbed {
    if presets.is_empty() {
        return serenity::CreateEmbed::new()
            .title("Autoemote presets")
            .description("No presets configured.");
    }

    let description = presets
        .iter()
        .map(|p| {
            format!(
                "### {}\n**Chat**: <#{}>\n**Emoji**: {}\n",
                p.name, p.chat_id, p.emoji
            )
        })
        .collect::<String>();

    serenity::CreateEmbed::new()
        .title("Autoemote presets")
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

    let presets = handler.list_kind(PresetKind::Emote).await?;
    ctx.send(poise::CreateReply::default().embed(describe(&presets)))
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_emoji_becomes_unicode_reaction() {
        let reaction = reaction_type("⭐", None, false).unwrap();
        assert!(matches!(reaction, ReactionType::Unicode(ref e) if e == "⭐"));
    }

    #[test]
    fn custom_emoji_requires_an_id() {
        assert!(reaction_type("name", None, true).is_none());
        let reaction = reaction_type("name", Some("123"), true).unwrap();
        match reaction {
            ReactionType::Custom { id, .. } => assert_eq!(id.get(), 123),
            _ => panic!("expected a custom reaction"),
        }
    }
}
