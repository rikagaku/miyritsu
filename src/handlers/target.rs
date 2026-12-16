//! Target validation for the moderation commands (#90).
//!
//! A moderator must not act on themselves, on the bot, or on a member whose
//! top role is equal or higher than their own or the bot's. The comparison
//! rules are pure (unit tested); the Discord data gathering lives in
//! [`validate_moderation_target`], which every command calls once.

use poise::serenity_prelude as serenity;
use serenity::all::{GuildId, RoleId};

use crate::handlers::error::{BotErr, ErrorKind};
use crate::Context;

/// Why a target was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Violation {
    /// The invoker picked themselves.
    SelfTarget,
    /// The invoker picked the bot.
    BotTarget,
    /// The target's top role is equal or higher than the invoker's.
    AboveInvoker,
    /// The target's top role is equal or higher than the bot's.
    AboveBot,
}

/// The pure hierarchy rules.
///
/// Positions are the guild role positions (`0` for the @everyone role).
/// `target_is_member` gates the hierarchy checks: banning a user who is
/// not in the guild anymore is legitimate, and a non-member has no role to
/// compare.
pub fn validate(
    invoker_id: u64,
    bot_id: u64,
    target_id: u64,
    target_is_member: bool,
    invoker_top: i64,
    target_top: i64,
    bot_top: Option<i64>,
) -> Result<(), Violation> {
    if target_id == invoker_id {
        return Err(Violation::SelfTarget);
    }

    if target_id == bot_id {
        return Err(Violation::BotTarget);
    }

    if target_is_member {
        if target_top >= invoker_top {
            return Err(Violation::AboveInvoker);
        }

        if bot_top.is_some_and(|bot| target_top >= bot) {
            return Err(Violation::AboveBot);
        }
    }

    Ok(())
}

/// The highest role position a member holds, from its role ids.
///
/// Roles outside `guild_roles` are ignored; a member without roles sits at
/// the @everyone position (`0`).
pub fn top_role_position(
    member_roles: &[RoleId],
    guild_roles: &std::collections::HashMap<RoleId, i64>,
) -> i64 {
    member_roles
        .iter()
        .filter_map(|role| guild_roles.get(role).copied())
        .max()
        .unwrap_or(0)
}

/// Validate a moderation target end to end.
///
/// Gathers the guild's role positions and the three members involved, runs
/// the pure rules and localizes every refusal.
pub async fn validate_moderation_target(
    ctx: Context<'_>,
    guild_id: GuildId,
    target: &serenity::User,
) -> Result<(), BotErr> {
    let guild_roles: std::collections::HashMap<RoleId, i64> = guild_id
        .roles(ctx.http())
        .await?
        .into_iter()
        .map(|(id, role)| (id, i64::from(role.position)))
        .collect();

    let invoker_top = match ctx.author_member().await {
        Some(member) => top_role_position(&member.roles, &guild_roles),
        None => 0,
    };

    let target_member = guild_id.member(ctx.http(), target.id).await.ok();
    let target_top = target_member
        .as_ref()
        .map(|member| top_role_position(&member.roles, &guild_roles))
        .unwrap_or(0);

    let bot_member = guild_id
        .member(ctx.http(), ctx.framework().bot_id)
        .await
        .ok();
    let bot_top = bot_member
        .as_ref()
        .map(|member| top_role_position(&member.roles, &guild_roles));

    match validate(
        ctx.author().id.get(),
        ctx.framework().bot_id.get(),
        target.id.get(),
        target_member.is_some(),
        invoker_top,
        target_top,
        bot_top,
    ) {
        Ok(()) => Ok(()),
        Err(Violation::SelfTarget) => Err(BotErr::user(
            t!("reply.moderation.self_target").to_string(),
            ErrorKind::BlockedAction,
        )),
        Err(Violation::BotTarget) => Err(BotErr::user(
            t!("reply.moderation.bot_target").to_string(),
            ErrorKind::BlockedAction,
        )),
        Err(Violation::AboveInvoker) => Err(BotErr::user(
            t!("reply.moderation.above_invoker").to_string(),
            ErrorKind::BlockedAction,
        )),
        Err(Violation::AboveBot) => Err(BotErr::user(
            t!("reply.moderation.above_bot").to_string(),
            ErrorKind::BlockedAction,
        )),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;

    fn roles(pairs: &[(u64, i64)]) -> std::collections::HashMap<RoleId, i64> {
        pairs
            .iter()
            .map(|(id, position)| (RoleId::new(*id), *position))
            .collect()
    }

    #[test]
    fn refuses_self_and_the_bot() {
        // Self-target, whatever the hierarchy looks like.
        assert_eq!(
            validate(10, 1, 10, true, 5, 5, Some(9)),
            Err(Violation::SelfTarget)
        );
        // The bot itself, even below the invoker.
        assert_eq!(
            validate(10, 1, 1, true, 5, 0, Some(9)),
            Err(Violation::BotTarget)
        );
    }

    #[test]
    fn refuses_equal_or_higher_targets() {
        // Equal top role: refused for the invoker and for the bot.
        assert_eq!(
            validate(10, 1, 20, true, 5, 5, Some(9)),
            Err(Violation::AboveInvoker)
        );
        assert_eq!(
            validate(10, 1, 20, true, 9, 9, Some(9)),
            Err(Violation::AboveInvoker)
        );
        // Higher than the invoker but below the bot: refused for the
        // invoker's sake.
        assert_eq!(
            validate(10, 1, 20, true, 3, 5, Some(9)),
            Err(Violation::AboveInvoker)
        );
        // Below the invoker but above the bot: the bot could not act.
        assert_eq!(
            validate(10, 1, 20, true, 9, 7, Some(5)),
            Err(Violation::AboveBot)
        );
    }

    #[test]
    fn allows_members_strictly_below_both() {
        assert_eq!(validate(10, 1, 20, true, 9, 5, Some(7)), Ok(()));
    }

    #[test]
    fn non_members_skip_the_hierarchy() {
        // Banning a user who already left the guild is legitimate; the bot
        // check still applies.
        assert_eq!(validate(10, 1, 20, false, 0, 0, Some(9)), Ok(()));
        assert_eq!(
            validate(10, 1, 1, false, 0, 0, Some(9)),
            Err(Violation::BotTarget)
        );
    }

    #[test]
    fn an_unknown_bot_top_role_skips_the_bot_check() {
        // Without the bot's member data the API enforces it later.
        assert_eq!(validate(10, 1, 20, true, 9, 8, None), Ok(()));
    }

    #[test]
    fn top_role_position_ignores_unknown_roles() {
        let guild_roles = roles(&[(100, 3), (200, 7)]);
        assert_eq!(
            top_role_position(&[RoleId::new(100), RoleId::new(200)], &guild_roles),
            7
        );
        // A role the guild no longer has contributes nothing.
        assert_eq!(top_role_position(&[RoleId::new(999)], &guild_roles), 0);
        // No roles at all: the @everyone position.
        assert_eq!(top_role_position(&[], &guild_roles), 0);
    }
}
