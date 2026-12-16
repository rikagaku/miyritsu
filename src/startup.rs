//! Startup helpers, split out of `main` so they can be tested.
//!
//! Environment reading is kept as a pure function over a lookup so tests do
//! not mutate the process environment.

use poise::serenity_prelude as serenity;
use serenity::all::{ApplicationId, GatewayIntents, GuildId};

/// Values read from the environment at startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Startup {
    pub token: String,
    pub app_id: ApplicationId,
    pub database_url: String,
    pub development_guild: Option<GuildId>,
    pub developer_id: Option<serenity::UserId>,
}

/// The default SQLite location when `DATABASE_URL` is not set.
pub const DEFAULT_DATABASE_URL: &str = "sqlite://miyritsu.db";

/// Parse an optional numeric id from an environment value.
pub fn optional_id(raw: Option<&str>) -> Option<u64> {
    raw.and_then(|id| id.parse::<u64>().ok())
}

/// Build the startup values from a lookup function.
///
/// Returns an error instead of panicking (#83): boot failure is a clean,
/// explicit exit with a message, never a panic. Required values (`TOKEN`,
/// `CLIENT_ID`) error when missing; optional values fall back.
pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Startup, String> {
    let token = lookup("TOKEN").ok_or("TOKEN is required")?;
    let app_id: ApplicationId = lookup("CLIENT_ID")
        .ok_or("CLIENT_ID is required")?
        .parse()
        .map_err(|_| "CLIENT_ID must be a valid application id".to_string())?;
    let database_url = lookup("DATABASE_URL").unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string());
    let development_guild = optional_id(lookup("GUILD_ID").as_deref()).map(GuildId::new);
    let developer_id = optional_id(lookup("DEVELOPER_ID").as_deref()).map(serenity::UserId::new);

    Ok(Startup {
        token,
        app_id,
        database_url,
        development_guild,
        developer_id,
    })
}

/// The gateway intents the bot subscribes to.
///
/// All interactions use slash commands and content-dependent features fetch
/// messages through the REST API, so the privileged Message Content intent is
/// not requested.
pub fn gateway_intents() -> GatewayIntents {
    GatewayIntents::GUILDS
        | GatewayIntents::GUILD_MESSAGES
        | GatewayIntents::GUILD_MESSAGE_REACTIONS
        | GatewayIntents::GUILD_EMOJIS_AND_STICKERS
        | GatewayIntents::DIRECT_MESSAGES
        | GatewayIntents::DIRECT_MESSAGE_REACTIONS
}

#[cfg(test)]
mod tests;
