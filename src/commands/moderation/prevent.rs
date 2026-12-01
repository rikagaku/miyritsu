use poise::serenity_prelude as serenity;

use crate::{
    db::domain::PunishmentType,
    handlers::{error::BotErr, punishment::PunishmentHandler},
    utils::{duration, matchs},
    Context,
};

/// Apply a temporary preventive timeout and record the case.
#[poise::command(
    prefix_command,
    slash_command,
    user_cooldown = "2",
    track_edits,
    guild_only,
    required_permissions = "MODERATE_MEMBERS"
)]
pub async fn prevent(
    ctx: Context<'_>,
    #[description = "User to prevent"] user: serenity::User,
    #[description = "How long (e.g. 30min, 2h)"] limit: String,
    #[description = "Why prevent them?"] reason: Option<String>,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    let created_at = ctx.created_at().to_utc();
    let expires_at = duration::expiration(created_at, &limit)?;
    let http = ctx.http();

    let mut member = guild_id.member(&http, user.id).await?;
    member
        .disable_communication_until_datetime(&http, expires_at.into())
        .await?;

    let reason = reason
        .filter(|r| !r.trim().is_empty())
        .unwrap_or_else(|| t!("reply.prevent.default_reason").to_string());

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

    ctx.say(t!(
        "reply.punishment.success",
        case = case.case,
        action = "prevented"
    ))
    .await?;

    Ok(())
}
