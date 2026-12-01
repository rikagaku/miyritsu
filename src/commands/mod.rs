use crate::BotData;

pub mod conf;
pub mod moderation;
pub mod util;

/// Every slash command exposed by the bot.
pub fn get_commands() -> Vec<poise::Command<BotData, crate::handlers::error::BotErr>> {
    vec![
        util::ping::ping(),
        util::feedback::feedback(),
        moderation::kick::kick(),
        moderation::prevent::prevent(),
        moderation::ban::ban(),
        moderation::mute::mute(),
        moderation::warn::warn(),
        moderation::case::case(),
        moderation::case::punishment(),
        moderation::clear::clear(),
        moderation::autoreport::autoreport(),
        moderation::autoemote::autoemote(),
        moderation::movecontent::movecontent(),
        conf::config::config(),
    ]
}
