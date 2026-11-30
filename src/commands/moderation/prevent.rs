use chrono::Duration;
use poise::{
    command,
    serenity_prelude::{GuildId, User},
};

use crate::{
    db::domain::PunishmentType,
    handlers::{
        error::{BotErr, BotError, ErrorKind},
        punishment::PunishmentHandler,
    },
    utils, Context,
};

/// Record a preventive mute case.
#[allow(dead_code)] // used by tests and the upcoming mute/ban commands
pub async fn action(
    ctx: Context<'_>,
    guild_id: GuildId,
    user: User,
    reason: String,
) -> Result<(), BotErr> {
    let handler = PunishmentHandler::new(guild_id, ctx.data().repositories.punishments.clone());

    handler
        .add(
            user.id,
            ctx.author().id,
            PunishmentType::Mute,
            reason,
            ctx.created_at().to_utc(),
            ctx.created_at().to_utc(),
        )
        .await?;

    Ok(())
}

/// Apply a temporary preventive timeout to a user.
#[command(
    prefix_command,
    slash_command,
    user_cooldown = "2",
    track_edits,
    guild_only,
    required_permissions = "MODERATE_MEMBERS"
)]
pub async fn prevent(
    ctx: Context<'_>,
    #[description = "User to prevent"] user: User,
    #[description = "Create a topcase"] topcase: Option<bool>,
    #[description = "Limit in minutes"] limit: Option<u8>,
) -> Result<(), BotErr> {
    let _ = topcase;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = utils::matchs::required_guild_id(&ctx, &error_msg).await?;
    let http = ctx.serenity_context().http.clone();
    let mut member = guild_id.member(&http, user.id).await?;

    let limit = limit.unwrap_or(30);
    let end_time = chrono::Utc::now()
        .checked_add_signed(Duration::minutes(limit as i64))
        .ok_or_else(|| {
            BotError::internal(
                "Error calculating the end of the timeout.",
                ErrorKind::Other,
            )
        })?;

    member
        .disable_communication_until_datetime(&http, end_time.into())
        .await?;

    tokio::spawn(async move {
        tokio::time::sleep(tokio::time::Duration::from_secs(limit as u64 * 60)).await;
        if let Ok(mut member) = guild_id.member(&http, user.id).await {
            let _ = member.enable_communication(&http).await;
        }
    });

    ctx.say(t!("reply.prevent.success")).await?;

    Ok(())
}
