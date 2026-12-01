use std::sync::Arc;

use poise::serenity_prelude as serenity;
use serenity::all::GuildId;

use crate::{
    db::repository::CommandPermissionRepository,
    handlers::error::{BotErr, BotError, ErrorKind, ErrorOrigin},
    utils::matchs,
    Context,
};

/// Parse an `allow-list` argument into the storage representation.
///
/// Accepts `private`, `public`, or a comma-separated list of role ids.
/// Role ids that are not present in `known_roles` are dropped.
pub fn parse_allow_list(raw: &str, known_roles: &[String]) -> Result<String, BotErr> {
    let mut roles = Vec::new();

    for part in raw.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        match part {
            "private" | "public" => return Ok(part.to_string()),
            _ => {
                let is_known = known_roles.iter().any(|role| role == part);
                if is_known {
                    roles.push(part.to_string());
                }
            }
        }
    }

    if roles.is_empty() {
        return Err(BotError::new(
            "no valid roles in the allow-list",
            ErrorKind::InvalidValue,
            ErrorOrigin::User,
        ));
    }

    Ok(roles.join(","))
}

/// Human-readable rendering of the stored `allowed` value.
pub fn describe_allowed(allowed: &str) -> String {
    if allowed == "public" || allowed == "private" {
        return format!("`{allowed}`");
    }

    allowed
        .split(',')
        .map(|role| format!("<@&{role}>"))
        .collect::<Vec<_>>()
        .join(", ")
}

async fn update_permissions(
    repository: Arc<dyn CommandPermissionRepository>,
    guild_id: GuildId,
    command: &str,
    allowed: &str,
) -> Result<(), BotErr> {
    let guild = guild_id.to_string();
    repository.ensure(&guild, &[command]).await?;
    repository.set_allowed(&guild, command, allowed).await
}

/// Change bot settings.
#[poise::command(
    slash_command,
    guild_only,
    subcommands("command_permissions", "log_channel")
)]
pub async fn config(_ctx: Context<'_>) -> Result<(), BotErr> {
    Ok(())
}

/// Human-readable rendering of a configured log channel.
pub fn describe_log_channel(channel_id: Option<&str>) -> String {
    match channel_id {
        Some(id) => format!("<#{id}>"),
        None => "`disabled`".to_string(),
    }
}

/// Choose where the bot publishes log events for this guild.
#[poise::command(slash_command, guild_only, required_permissions = "ADMINISTRATOR")]
pub async fn log_channel(
    ctx: Context<'_>,
    #[description = "Channel to publish log events to"] channel: serenity::GuildChannel,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    let channel_id = channel.id.get().to_string();
    ctx.data()
        .repositories
        .guilds
        .set_log_channel(&guild_id.get().to_string(), Some(&channel_id))
        .await?;

    ctx.say(t!(
        "reply.config.log_channel",
        channel = describe_log_channel(Some(&channel_id))
    ))
    .await?;

    Ok(())
}

/// Change which roles may run a command.
#[poise::command(slash_command, guild_only, required_permissions = "ADMINISTRATOR")]
pub async fn command_permissions(
    ctx: Context<'_>,
    #[description = "Command name"] command: String,
    #[description = "private, public, or comma-separated role ids"] allow_list: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    let known_roles: Vec<String> = guild_id
        .roles(ctx.http())
        .await?
        .keys()
        .map(|id| id.get().to_string())
        .collect();

    let allowed = parse_allow_list(&allow_list, &known_roles)?;

    update_permissions(
        ctx.data().repositories.permissions.clone(),
        guild_id,
        &command,
        &allowed,
    )
    .await?;

    // Keep the in-memory handler in sync so the change applies immediately.
    ctx.data()
        .permissions
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .set_allowed(&guild_id.to_string(), &command, &allowed)?;

    ctx.say(t!(
        "reply.config.command_permissions",
        command = command,
        allowed = describe_allowed(&allowed)
    ))
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords_take_precedence() {
        assert_eq!(parse_allow_list("public", &[]).unwrap(), "public");
        assert_eq!(parse_allow_list("private", &[]).unwrap(), "private");
        // A keyword anywhere wins and stops parsing.
        assert_eq!(
            parse_allow_list("123,public", &["123".into()]).unwrap(),
            "public"
        );
    }

    #[test]
    fn keeps_only_known_roles() {
        let known = vec!["111".to_string(), "222".to_string()];
        assert_eq!(parse_allow_list("111,222", &known).unwrap(), "111,222");
        assert_eq!(parse_allow_list("111,999", &known).unwrap(), "111");
    }

    #[test]
    fn rejects_empty_or_unknown_only_lists() {
        assert!(parse_allow_list("", &[]).is_err());
        assert!(parse_allow_list("999", &["111".into()]).is_err());
        assert!(parse_allow_list(" , ", &[]).is_err());
    }

    #[test]
    fn describes_stored_values() {
        assert_eq!(describe_allowed("public"), "`public`");
        assert_eq!(describe_allowed("111,222"), "<@&111>, <@&222>");
    }

    #[test]
    fn describes_the_log_channel() {
        assert_eq!(describe_log_channel(Some("900")), "<#900>");
        assert_eq!(describe_log_channel(None), "`disabled`");
    }
}
