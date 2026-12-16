//! Central authorization for every slash command.
//!
//! `poise` evaluates a command's `required_permissions` annotation before
//! the framework-level `command_check`, so the developer bypass could never
//! reach a command annotated with it. The Discord permission requirements
//! are therefore expressed here and enforced inside `command_check` (see
//! `src/main.rs`), which runs the developer rule before anything else.
//!
//! The pure functions in this module carry no Discord I/O, so the whole
//! authorization chain is unit testable.

use poise::serenity_prelude as serenity;
use serenity::all::{Permissions, UserId};

use super::permission::PermissionsHandler;

/// Whether `user_id` is the developer configured via `DEVELOPER_ID`.
///
/// A missing or different id grants nothing.
pub fn is_developer(developer_id: Option<UserId>, user_id: UserId) -> bool {
    developer_id == Some(user_id)
}

/// Discord permission a command demands from its invoker, by command path.
///
/// The path is the parent commands joined with the command itself, dot
/// separated, using the base (non-localized) names, e.g. `config.log_channel`.
/// This mirrors the `required_permissions` annotations that used to sit on
/// the command attributes; keep both in mind when a command gains or loses
/// a requirement.
pub fn discord_requirements(path: &str) -> Permissions {
    match path {
        "ban" => Permissions::BAN_MEMBERS,
        "clear" => Permissions::MANAGE_MESSAGES,
        "mute" | "warn" | "prevent" | "autoreport.revert" | "topcase.open" | "topcase.assign"
        | "topcase.rename" | "topcase.archive" | "topcase.lock" => Permissions::MODERATE_MEMBERS,
        "movecontent"
        | "config.log_channel"
        | "config.command_permissions"
        | "config.pearl_channel"
        | "config.permissions" => Permissions::ADMINISTRATOR,
        _ => Permissions::empty(),
    }
}

/// Build the command path from the root and leaf base names.
pub fn command_path(root: &str, leaf: &str) -> String {
    if root == leaf {
        leaf.to_string()
    } else {
        format!("{root}.{leaf}")
    }
}

/// Result of an authorization decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny,
}

/// Decide whether a slash command invocation may run.
///
/// Rules, in order:
/// 1. the `DEVELOPER_ID` user bypasses every check, in any guild;
/// 2. outside a guild there is nothing to check (DMs);
/// 3. the command's Discord permission requirement must be met;
/// 4. the guild's own rules (`permissions.json` / DB) decide the rest, with
///    the usual administrator bypass inside `PermissionsHandler`.
///
/// When the member's permissions are unknown they are treated as empty,
/// which denies every command that carries a Discord requirement — matching
/// poise's own "better safe than sorry" behavior.
#[allow(clippy::too_many_arguments)]
pub fn authorize(
    developer_id: Option<UserId>,
    user_id: UserId,
    guild_id: Option<u64>,
    member_permissions: Option<Permissions>,
    member_roles: &[String],
    root_command: &str,
    leaf_command: &str,
    permissions: &PermissionsHandler,
) -> Decision {
    if is_developer(developer_id, user_id) {
        return Decision::Allow;
    }

    if guild_id.is_none() {
        return Decision::Allow;
    }

    let member = member_permissions.unwrap_or_else(Permissions::empty);
    let requirements = discord_requirements(&command_path(root_command, leaf_command));
    if !member.contains(requirements) {
        return Decision::Deny;
    }

    let guild_id = guild_id.unwrap_or_default().to_string();
    if permissions.is_allowed(
        &guild_id,
        root_command,
        member_roles,
        member.administrator(),
    ) {
        Decision::Allow
    } else {
        Decision::Deny
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;

    fn developer() -> Option<UserId> {
        Some(UserId::new(1))
    }

    fn permissions() -> PermissionsHandler {
        PermissionsHandler::from_json(
            r#"{
                "111": {
                    "name": "Test",
                    "commands": {
                        "config": { "roles": { "allowed": "private" } },
                        "public_cmd": { "roles": { "allowed": "public" } },
                        "role_cmd": { "roles": { "allowed": ["999"] } }
                    }
                }
            }"#,
        )
        .unwrap()
    }

    fn allowed(
        developer: Option<UserId>,
        user: u64,
        member_permissions: Option<Permissions>,
        roles: &[&str],
        root: &str,
        leaf: &str,
    ) -> Decision {
        let roles: Vec<String> = roles.iter().map(|r| r.to_string()).collect();
        authorize(
            developer,
            UserId::new(user),
            Some(111),
            member_permissions,
            &roles,
            root,
            leaf,
            &permissions(),
        )
    }

    #[test]
    fn developer_bypasses_everything() {
        // `/config` is admin-only and the member holds no permissions at all.
        assert_eq!(
            allowed(developer(), 1, None, &[], "config", "log_channel"),
            Decision::Allow
        );
        assert_eq!(
            allowed(developer(), 1, None, &[], "config", "permissions"),
            Decision::Allow
        );
    }

    #[test]
    fn a_missing_or_wrong_developer_id_grants_nothing() {
        // The user is not the developer and has no permissions: denied.
        assert_eq!(
            allowed(None, 1, None, &[], "config", "log_channel"),
            Decision::Deny
        );
        // Another user with the same access profile: denied too.
        assert_eq!(
            allowed(developer(), 2, None, &[], "config", "log_channel"),
            Decision::Deny
        );
    }

    #[test]
    fn non_developers_still_need_the_discord_requirement() {
        // Member has no permissions, command needs ADMINISTRATOR: denied,
        // even though permissions.json would allow it.
        assert_eq!(
            allowed(None, 2, None, &[], "config", "log_channel"),
            Decision::Deny
        );

        // With the permission, the guild rules take over: `config` is
        // `private`, so a non-admin is still denied.
        let mut admin = Permissions::empty();
        admin.insert(Permissions::ADMINISTRATOR);
        assert_eq!(
            allowed(None, 2, Some(admin), &[], "config", "log_channel"),
            Decision::Allow
        );

        // A non-admin with an unrelated permission stays denied.
        let mut others = Permissions::empty();
        others.insert(Permissions::SEND_MESSAGES);
        assert_eq!(
            allowed(None, 2, Some(others), &[], "config", "log_channel"),
            Decision::Deny
        );
    }

    #[test]
    fn ordinary_commands_follow_the_guild_rules() {
        assert_eq!(
            allowed(None, 2, None, &[], "public_cmd", "public_cmd"),
            Decision::Allow
        );
        assert_eq!(
            allowed(None, 2, None, &["999"], "role_cmd", "role_cmd"),
            Decision::Allow
        );
        assert_eq!(
            allowed(None, 2, None, &["123"], "role_cmd", "role_cmd"),
            Decision::Deny
        );
    }

    #[test]
    fn dms_skip_the_guild_checks() {
        let roles: Vec<String> = vec![];
        assert_eq!(
            authorize(
                None,
                UserId::new(2),
                None,
                None,
                &roles,
                "config",
                "log_channel",
                &permissions(),
            ),
            Decision::Allow
        );
    }

    #[test]
    fn requirements_match_the_former_annotations() {
        use ::serenity::all::Permissions as P;

        let cases: &[(&str, &str, P)] = &[
            ("ban", "ban", P::BAN_MEMBERS),
            ("clear", "clear", P::MANAGE_MESSAGES),
            ("mute", "mute", P::MODERATE_MEMBERS),
            ("warn", "warn", P::MODERATE_MEMBERS),
            ("prevent", "prevent", P::MODERATE_MEMBERS),
            ("autoreport", "revert", P::MODERATE_MEMBERS),
            ("topcase", "open", P::MODERATE_MEMBERS),
            ("topcase", "assign", P::MODERATE_MEMBERS),
            ("topcase", "rename", P::MODERATE_MEMBERS),
            ("topcase", "archive", P::MODERATE_MEMBERS),
            ("topcase", "lock", P::MODERATE_MEMBERS),
            ("movecontent", "movecontent", P::ADMINISTRATOR),
            ("config", "log_channel", P::ADMINISTRATOR),
            ("config", "command_permissions", P::ADMINISTRATOR),
            ("config", "permissions", P::ADMINISTRATOR),
            ("config", "pearl_channel", P::ADMINISTRATOR),
        ];

        for (root, leaf, expected) in cases {
            let path = command_path(root, leaf);
            assert_eq!(discord_requirements(&path), *expected, "path {path}");
        }

        // Commands without an annotation keep no requirement.
        assert!(discord_requirements("ping").is_empty());
        assert!(discord_requirements("topcase.view").is_empty());
        // /unsend (#82): in guilds access follows permissions.json; DMs are
        // allowed so the bot's own prompts can be cleaned there, and a
        // Discord-level requirement would deny every DM invocation.
        assert!(discord_requirements("unsend").is_empty());
    }
}
