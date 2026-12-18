use poise::Context;
use serenity::all::{GuildId, User};

use crate::{
    db::domain::PunishmentType,
    handlers::{error::BotErr, punishment::PunishmentHandler},
    utils::{duration, matchs},
    BotData,
};

/// Timeout the member and record a mute case. Returns the case number.
pub async fn action(
    ctx: Context<'_, BotData, BotErr>,
    guild_id: GuildId,
    user: &User,
    reason: String,
    limit: &str,
) -> Result<i64, BotErr> {
    let created_at = ctx.created_at().to_utc();
    // Discord caps member timeouts at 28 days; longer requests are refused
    // here instead of failing at the API with an opaque error (#85).
    let expires_at = duration::timeout_expiration(created_at, limit)?;
    let http = ctx.http();

    let mut member = guild_id.member(&http, user.id).await?;
    member
        .disable_communication_until_datetime(&http, expires_at.into())
        .await
        .map_err(|err| {
            crate::handlers::discord_errors::wrap(
                crate::handlers::discord_errors::BotAction::Timeout,
                err,
            )
        })?;

    let case = PunishmentHandler::new(guild_id, ctx.data().repositories.punishments.clone())
        .add(
            user.id,
            ctx.author().id,
            PunishmentType::Mute,
            reason.clone(),
            created_at,
            expires_at,
        )
        .await?;

    crate::handlers::event_log::emit_case(
        ctx.serenity_context().http.clone(),
        ctx.data(),
        guild_id,
        case.case,
        crate::handlers::event_log::LogEvent::CaseOpened {
            case: case.case,
            kind: PunishmentType::Mute.to_string(),
            user: user.id.get().to_string(),
            moderator: ctx.author().id.get().to_string(),
            reason,
        },
    )
    .await;

    Ok(case.case)
}

/// Mute a user for a given limit and reason.
#[poise::command(slash_command, guild_only)]
pub async fn mute(
    ctx: Context<'_, BotData, BotErr>,
    #[description = "Who do you want to mute?"] user: User,
    #[description = "Why mute them?"] reason: String,
    #[description = "How long (e.g. 1h, 2d)"] limit: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    // Refuse self, the bot and members at or above the hierarchy (#90).
    crate::handlers::target::validate_moderation_target(ctx, guild_id, &user).await?;

    let case = action(ctx, guild_id, &user, reason, &limit).await?;

    ctx.say(t!("reply.punishment.success", case = case, action = "mute"))
        .await?;

    Ok(())
}
