use poise::serenity_prelude as serenity;

use crate::{
    db::domain::PunishmentType,
    handlers::{error::BotErr, punishment::PunishmentHandler},
    utils::{duration, matchs},
    Context,
};

/// Apply a temporary preventive timeout and record the case.
#[poise::command(slash_command, user_cooldown = "2", guild_only)]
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
    // Discord caps member timeouts at 28 days (#85).
    let expires_at = duration::timeout_expiration(created_at, &limit)?;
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

    let reason = reason_or_fallback(reason, &t!("reply.prevent.default_reason"));

    // Refuse self, the bot and members at or above the hierarchy (#90).
    crate::handlers::target::validate_moderation_target(ctx, guild_id, &user).await?;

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

    log_case(ctx, guild_id, &user, case.case, reason).await;

    ctx.say(t!(
        "reply.punishment.success",
        case = case.case,
        action = "prevented"
    ))
    .await?;

    Ok(())
}

/// Use the given reason, or `fallback` when it is missing or blank.
fn reason_or_fallback(reason: Option<String>, fallback: &str) -> String {
    reason
        .filter(|r| !r.trim().is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

/// Publish the preventive case to the guild's log channel.
async fn log_case(
    ctx: Context<'_>,
    guild_id: serenity::all::GuildId,
    user: &serenity::User,
    case: i64,
    reason: String,
) {
    crate::handlers::event_log::emit_case(
        ctx.serenity_context().http.clone(),
        ctx.data(),
        guild_id,
        case,
        crate::handlers::event_log::LogEvent::CaseOpened {
            case,
            kind: PunishmentType::Mute.to_string(),
            user: user.id.get().to_string(),
            moderator: ctx.author().id.get().to_string(),
            reason,
        },
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::reason_or_fallback;

    #[test]
    fn keeps_a_meaningful_reason() {
        assert_eq!(reason_or_fallback(Some("spam".into()), "default"), "spam");
    }

    #[test]
    fn falls_back_when_the_reason_is_missing_or_blank() {
        assert_eq!(reason_or_fallback(None, "default"), "default");
        assert_eq!(reason_or_fallback(Some("   ".into()), "default"), "default");
        assert_eq!(reason_or_fallback(Some("".into()), "default"), "default");
    }
}
