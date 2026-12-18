use crate::BotData;

pub mod conf;
pub mod moderation;
pub mod util;

/// Every slash command exposed by the bot.
pub fn get_commands() -> Vec<poise::Command<BotData, crate::handlers::error::BotErr>> {
    vec![
        util::ping::ping(),
        util::help::help(),
        util::feedback::feedback(),
        util::pearl::pearl(),
        util::request::ticket(),
        util::request::suggest(),
        moderation::kick::kick(),
        moderation::prevent::prevent(),
        moderation::ban::ban(),
        moderation::mute::mute(),
        moderation::warn::warn(),
        moderation::case::case(),
        moderation::case::punishment(),
        moderation::clear::clear(),
        moderation::topcase::topcase(),
        moderation::autoreport::autoreport(),
        moderation::autoemote::autoemote(),
        moderation::movecontent::movecontent(),
        moderation::unsend::unsend(),
        conf::config::config(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_command_is_registered_once() {
        let commands = get_commands();
        assert!(!commands.is_empty());

        let names: Vec<String> = commands.iter().map(|c| c.name.clone()).collect();
        let unique: HashSet<&String> = names.iter().collect();
        assert_eq!(unique.len(), names.len(), "duplicate command names");
    }

    #[test]
    fn expected_commands_are_registered() {
        let names: Vec<String> = get_commands().into_iter().map(|c| c.name).collect();
        for expected in [
            "ping",
            "help",
            "kick",
            "ban",
            "mute",
            "warn",
            "case",
            "clear",
            "autoreport",
            "autoemote",
            "topcase",
            "config",
            "feedback",
        ] {
            assert!(names.contains(&expected.to_string()), "missing {expected}");
        }
    }
}
