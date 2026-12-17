use poise::serenity_prelude as serenity;

use crate::{
    handlers::error::{BotErr, BotError, ErrorKind, ErrorOrigin},
    utils::matchs,
    Context,
};

use super::permissions::permissions;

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

pub(crate) async fn update_permissions(
    ctx: Context<'_>,
    guild_id: &str,
    command: &str,
    read: Option<&str>,
    exec: Option<&str>,
) -> Result<(), BotErr> {
    let repository = ctx.data().repositories.permissions.clone();
    repository.ensure(guild_id, &[command]).await?;

    if let Some(exec) = exec {
        repository.set_allowed(guild_id, command, exec).await?;
    }
    if let Some(read) = read {
        repository.set_min_viewer(guild_id, command, read).await?;
    }

    // Keep the in-memory handler in sync so the change applies immediately.
    {
        let mut handler = ctx
            .data()
            .permissions
            .write()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(exec) = exec {
            handler.set_allowed(guild_id, command, exec)?;
        }
        if let Some(read) = read {
            handler.set_min_viewer(guild_id, command, read)?;
        }
    }

    // Persist the whole table to permissions.json, atomically.
    let snapshot = {
        let handler = ctx
            .data()
            .permissions
            .read()
            .unwrap_or_else(|e| e.into_inner());
        handler.clone()
    };
    snapshot.save_to(&ctx.data().permissions_file)?;

    Ok(())
}

/// Change bot settings.
#[poise::command(
    slash_command,
    guild_only,
    subcommands("command_permissions", "log_channel", "pearl_channel", "permissions")
)]
pub async fn config(_ctx: Context<'_>) -> Result<(), BotErr> {
    Ok(())
}

/// Human-readable rendering of a configured channel (`<#id>` / `disabled`).
pub fn describe_channel(channel_id: Option<&str>) -> String {
    match channel_id {
        Some(id) => format!("<#{id}>"),
        None => "`disabled`".to_string(),
    }
}

/// Human-readable rendering of a configured log channel.
pub fn describe_log_channel(channel_id: Option<&str>) -> String {
    describe_channel(channel_id)
}

/// Human-readable rendering of the configured pearl channel (#76).
pub fn describe_pearl_channel(channel_id: Option<&str>) -> String {
    describe_channel(channel_id)
}

/// Choose where the bot publishes log events for this guild.
#[poise::command(slash_command, guild_only)]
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

/// Choose where the bot picks pearls from for this guild (#76).
#[poise::command(slash_command, guild_only)]
pub async fn pearl_channel(
    ctx: Context<'_>,
    #[description = "Channel that holds the community's memes"] channel: serenity::GuildChannel,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    let channel_id = channel.id.get().to_string();
    ctx.data()
        .repositories
        .guilds
        .set_pearl_channel(&guild_id.get().to_string(), Some(&channel_id))
        .await?;

    ctx.say(t!(
        "reply.config.pearl_channel",
        channel = describe_pearl_channel(Some(&channel_id))
    ))
    .await?;

    Ok(())
}

/// Change which roles may run a command.
///
/// The direct form of the guided `/config permissions` flow: sets the
/// `allowed` (**exec**) policy by hand. Changes persist to SQLite, the
/// in-memory handler and `permissions.json`.
#[poise::command(slash_command, guild_only)]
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
        ctx,
        &guild_id.get().to_string(),
        &command,
        None,
        Some(&allowed),
    )
    .await?;

    ctx.say(t!(
        "reply.config.command_permissions",
        command = command,
        allowed = describe_allowed(&allowed)
    ))
    .await?;

    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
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
