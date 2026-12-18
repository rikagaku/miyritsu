use poise::Context;
use serenity::all::{GuildId, User};

use crate::{
    db::domain::PunishmentType,
    handlers::{error::BotErr, punishment::PunishmentHandler},
    utils::matchs,
    BotData,
};

/// Kick the member and record a case. Returns the case number.
///
/// The Discord side runs first (like ban and mute): a member who could not
/// be kicked must not get a recorded case.
pub async fn action(
    ctx: Context<'_, BotData, BotErr>,
    guild_id: GuildId,
    user: &User,
    reason: String,
) -> Result<i64, BotErr> {
    // #84: the port left the Discord side out; the member is removed here,
    // before anything is recorded.
    guild_id
        .kick_with_reason(ctx.http(), user.id, &reason)
        .await
        .map_err(|err| {
            crate::handlers::discord_errors::wrap(
                crate::handlers::discord_errors::BotAction::Kick,
                err,
            )
        })?;

    let case = PunishmentHandler::new(guild_id, ctx.data().repositories.punishments.clone())
        .add(
            user.id,
            ctx.author().id,
            PunishmentType::Kick,
            reason.clone(),
            ctx.created_at().to_utc(),
            ctx.created_at().to_utc(),
        )
        .await?;

    crate::handlers::event_log::emit_case(
        ctx.serenity_context().http.clone(),
        ctx.data(),
        guild_id,
        case.case,
        crate::handlers::event_log::LogEvent::CaseOpened {
            case: case.case,
            kind: PunishmentType::Kick.to_string(),
            user: user.id.get().to_string(),
            moderator: ctx.author().id.get().to_string(),
            reason,
        },
    )
    .await;

    Ok(case.case)
}

/// Kick a user and specify a reason!
#[poise::command(slash_command, guild_only)]
pub async fn kick(
    ctx: Context<'_, BotData, BotErr>,
    #[description = "Who do you want to kick?"] user: User,
    #[description = "Why kick them?"] reason: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    // Refuse self, the bot and members at or above the hierarchy (#90).
    crate::handlers::target::validate_moderation_target(ctx, guild_id, &user).await?;

    let case = action(ctx, guild_id, &user, reason).await?;

    ctx.say(t!("reply.punishment.success", case = case, action = "kick"))
        .await?;

    Ok(())
}
