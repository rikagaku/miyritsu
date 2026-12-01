use poise::Context;
use serenity::all::{GuildId, User};

use crate::{
    db::domain::PunishmentType,
    handlers::{error::BotErr, punishment::PunishmentHandler},
    utils, BotData,
};

/// Record a kick case. Returns nothing on success.
pub async fn action(
    ctx: Context<'_, BotData, BotErr>,
    guild_id: GuildId,
    user: User,
    reason: String,
) -> Result<(), BotErr> {
    let handler = PunishmentHandler::new(guild_id, ctx.data().repositories.punishments.clone());

    handler
        .add(
            user.id,
            ctx.author().id,
            PunishmentType::Kick,
            reason,
            ctx.created_at().to_utc(),
            ctx.created_at().to_utc(),
        )
        .await?;

    Ok(())
}

/// Kick a user and specify a reason!
#[poise::command(slash_command)]
pub async fn kick(
    ctx: Context<'_, BotData, BotErr>,
    user: User,
    reason: String,
    ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    utils::matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = utils::matchs::required_guild_id(&ctx, &error_msg).await?;

    action(ctx, guild_id, user, reason).await?;

    ctx.say(t!("reply.kick.success")).await?;

    Ok(())
}
