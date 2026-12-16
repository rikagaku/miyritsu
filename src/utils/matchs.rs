use poise::Context;
use serenity::all::GuildId;

use crate::{
    handlers::error::{BotErr, BotError, ErrorKind, ErrorOrigin},
    BotData,
};

/// Defer the reply, ephemeral by default.
pub async fn ephemeral(
    ctx: &Context<'_, BotData, BotErr>,
    ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    // `unwrap_or(true)` keeps the default without a panic path (#83).
    if ephemeral.unwrap_or(true) {
        ctx.defer_ephemeral().await?;
    } else {
        ctx.defer().await?;
    }

    Ok(())
}

/// Return the guild id or a localized user error.
pub async fn required_guild_id(
    ctx: &Context<'_, BotData, BotErr>,
    error_msg: &str,
) -> Result<GuildId, BotErr> {
    let guild_id = match ctx.guild_id() {
        Some(guild_id) => guild_id,
        None => {
            return Err(BotError::new(
                error_msg.to_string(),
                ErrorKind::Other,
                ErrorOrigin::User,
            ))
        }
    };

    Ok(guild_id)
}
