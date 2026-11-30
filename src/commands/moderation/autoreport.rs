use poise::serenity_prelude as serenity;
use serenity::all::{ChannelId, GuildId};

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
    Ok(PresetHandler::new(
        ctx.data().repositories.presets.clone(),
        guild_id.get().to_string(),
    ))
}

fn describe(presets: &[crate::db::domain::AutoReportPreset]) -> serenity::CreateEmbed {
    if presets.is_empty() {
        return serenity::CreateEmbed::new()
            .title("Autoreport presets")
            .description("No presets configured.");
    }

    let mut description = String::new();
    for preset in presets {
        description.push_str(&format!(
            "### {}\n**Chat**: <#{}>\n**Log**: <#{}>\n**Emoji**: {}\n**Reportados**: {}\n\n",
            preset.name,
            preset.chat_id,
            preset.log_chat_id,
            preset.emoji,
            preset.already_reported.len()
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
    subcommands("create", "edit", "remove", "list")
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

    let presets = handler.list().await?;
    ctx.send(poise::CreateReply::default().embed(describe(&presets)))
        .await?;
    Ok(())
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
