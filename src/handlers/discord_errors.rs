//! Mapping Discord API failures to user-facing moderation errors (#97).
//!
//! Discord rejects an action the bot may not perform with 403 Missing
//! Permissions (code 50013) — and never names the permission. Each
//! moderation action determines it deterministically, so the user gets a
//! localized error naming exactly what to grant instead of a generic
//! internal failure.

use poise::serenity_prelude as serenity;
use serenity::http::HttpError;

use crate::handlers::error::{BotErr, ErrorKind};

/// Discord's error code for 403 Missing Permissions.
const MISSING_PERMISSIONS_CODE: isize = 50013;

/// The moderation action the bot tried to perform on Discord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotAction {
    /// Timeout a member (mute/prevent).
    Timeout,
    /// Ban a member.
    Ban,
    /// Kick a member.
    Kick,
}

/// Whether a Discord refusal is a Missing Permissions one.
///
/// The pure rule: HTTP 403 carrying the 50013 code.
#[cfg_attr(not(test), allow(dead_code))] // the serenity-facing path is missing_permissions_from
pub fn missing_permissions(status: u16, discord_code: isize) -> bool {
    status == 403 && discord_code == MISSING_PERMISSIONS_CODE
}

/// Whether the serenity error is Discord's Missing Permissions refusal.
pub fn missing_permissions_from(error: &serenity::Error) -> bool {
    matches!(error, serenity::Error::Http(HttpError::UnsuccessfulRequest(response))
        if response.status_code.as_u16() == 403 && response.error.code == MISSING_PERMISSIONS_CODE)
}

/// The localized user error for a Discord permission refusal (#97).
///
/// User errors are answered to the invoker and are not reported to the
/// developer: a missing permission is a server configuration matter, not
/// a bot defect.
pub fn user_error(action: BotAction) -> BotErr {
    let permission = match action {
        BotAction::Timeout => t!("reply.moderation.permission_timeout").to_string(),
        BotAction::Ban => t!("reply.moderation.permission_ban").to_string(),
        BotAction::Kick => t!("reply.moderation.permission_kick").to_string(),
    };

    BotErr::user(
        t!(
            "reply.moderation.bot_missing_permission",
            permission = permission
        )
        .to_string(),
        ErrorKind::BlockedAction,
    )
}

/// Convert a Discord failure into the error the command should surface.
///
/// Permission refusals become the localized user error; everything else
/// keeps the raw failure (and its developer report).
pub fn wrap(action: BotAction, error: serenity::Error) -> BotErr {
    if missing_permissions_from(&error) {
        return user_error(action);
    }

    error.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_the_missing_permissions_refusal() {
        assert!(missing_permissions(403, 50013));
    }

    #[test]
    fn other_refusals_are_not_permission_failures() {
        // 403 with a different Discord code (e.g. Missing Access).
        assert!(!missing_permissions(403, 50001));
        // The same code on another status.
        assert!(!missing_permissions(400, 50013));
    }

    #[test]
    fn the_user_error_names_the_permission_of_the_action() {
        let timeout = user_error(BotAction::Timeout);
        assert_eq!(timeout.kind, ErrorKind::BlockedAction);
        let timeout_message = timeout.message.clone();
        assert!(timeout_message.contains("**"), "{timeout_message}");

        // The three actions name three different permissions.
        let ban = user_error(BotAction::Ban);
        let kick = user_error(BotAction::Kick);
        assert_ne!(ban.message, kick.message);
        assert_ne!(timeout_message, ban.message);
    }
}
