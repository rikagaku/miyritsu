use poise::Context;
use serenity::all::{GuildId, User};

use crate::{
    db::domain::PunishmentType,
    handlers::{error::BotErr, punishment::PunishmentHandler},
    utils::matchs,
    BotData,
};

/// Record a warning case. Returns the case number.
pub async fn action(
    ctx: Context<'_, BotData, BotErr>,
    guild_id: GuildId,
    user: &User,
    reason: String,
) -> Result<i64, BotErr> {
    let created_at = ctx.created_at().to_utc();

    let case = PunishmentHandler::new(guild_id, ctx.data().repositories.punishments.clone())
        .add(
            user.id,
            ctx.author().id,
            PunishmentType::Warn,
            reason.clone(),
            created_at,
            created_at,
        )
        .await?;

    crate::handlers::event_log::emit_case(
        ctx.serenity_context().http.clone(),
        ctx.data(),
        guild_id,
        case.case,
        crate::handlers::event_log::LogEvent::CaseOpened {
            case: case.case,
            kind: PunishmentType::Warn.to_string(),
            user: user.id.get().to_string(),
            moderator: ctx.author().id.get().to_string(),
            reason,
        },
    )
    .await;

    Ok(case.case)
}

/// Warn a user with a reason.
#[poise::command(slash_command, guild_only)]
pub async fn warn(
    ctx: Context<'_, BotData, BotErr>,
    #[description = "Who do you want to warn?"] user: User,
    #[description = "Why warn them?"] reason: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    // Refuse self, the bot and members at or above the hierarchy (#90).
    crate::handlers::target::validate_moderation_target(ctx, guild_id, &user).await?;

    let case = action(ctx, guild_id, &user, reason).await?;

    ctx.say(t!("reply.punishment.success", case = case, action = "warn"))
        .await?;

    Ok(())
}
