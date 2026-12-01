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
/// Required values (`TOKEN`, `CLIENT_ID`) panic with a clear message when
/// missing, matching the previous behavior; optional values fall back.
pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Startup {
    let token = lookup("TOKEN").expect("Expected a token");
    let app_id: ApplicationId = lookup("CLIENT_ID")
        .expect("Expected a client id")
        .parse()
        .expect("CLIENT_ID must be a valid application id");
    let database_url = lookup("DATABASE_URL").unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string());
    let development_guild = optional_id(lookup("GUILD_ID").as_deref()).map(GuildId::new);
    let developer_id = optional_id(lookup("DEVELOPER_ID").as_deref()).map(serenity::UserId::new);

    Startup {
        token,
        app_id,
        database_url,
        development_guild,
        developer_id,
    }
}

/// The gateway intents the bot subscribes to.
pub fn gateway_intents() -> GatewayIntents {
    GatewayIntents::GUILDS
        | GatewayIntents::GUILD_MESSAGES
        | GatewayIntents::GUILD_MESSAGE_REACTIONS
        | GatewayIntents::GUILD_EMOJIS_AND_STICKERS
        | GatewayIntents::MESSAGE_CONTENT
        | GatewayIntents::DIRECT_MESSAGES
        | GatewayIntents::DIRECT_MESSAGE_REACTIONS
}

#[cfg(test)]
mod tests;
