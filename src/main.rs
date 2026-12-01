#[macro_use]
extern crate rust_i18n;

use dotenv::dotenv;

use handlers::error::BotErr;
use poise::serenity_prelude as serenity;

use serenity::all::{ApplicationId, ClientBuilder, GatewayIntents, GuildId};
use std::env;

mod commands;
mod db;
mod handlers;
mod tests;
mod utils;

/// Shared state handed to every command and event handler.
pub struct BotData {
    pub repositories: db::repository::Repositories,
    pub developer_id: Option<serenity::UserId>,
    pub permissions: std::sync::Arc<std::sync::RwLock<handlers::permission::PermissionsHandler>>,
}

/// Convenience alias for poise's command context.
pub type Context<'a> = poise::Context<'a, BotData, BotErr>;

rust_i18n::i18n!();

#[tokio::main]
async fn main() {
    dotenv().ok();
    handlers::log::init();

    let intents = GatewayIntents::GUILDS
        | GatewayIntents::GUILD_MESSAGES
        | GatewayIntents::GUILD_MESSAGE_REACTIONS
        | GatewayIntents::GUILD_EMOJIS_AND_STICKERS
        | GatewayIntents::MESSAGE_CONTENT
        | GatewayIntents::DIRECT_MESSAGES
        | GatewayIntents::DIRECT_MESSAGE_REACTIONS;

    let token = env::var("TOKEN").expect("Expected a token");
    let app_id: ApplicationId = env::var("CLIENT_ID")
        .expect("Expected a client id")
        .parse()
        .expect("CLIENT_ID must be a valid application id");
    let database_url =
        env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://miyritsu.db".to_string());
    let development_guild = env::var("GUILD_ID")
        .ok()
        .and_then(|id| id.parse::<u64>().ok())
        .map(GuildId::new);
    let developer_id = env::var("DEVELOPER_ID")
        .ok()
        .and_then(|id| id.parse::<u64>().ok())
        .map(serenity::UserId::new);

    env::remove_var("TOKEN");
    env::remove_var("CLIENT_ID");

    let pool = db::sqlite::connect(&database_url)
        .await
        .expect("failed to open the database");
    let repositories = db::build_sqlite_repositories(pool);

    let permissions_path =
        env::var("PERMISSIONS_FILE").unwrap_or_else(|_| "permissions.json".to_string());
    let permissions = handlers::permission::PermissionsHandler::load_from(&permissions_path)
        .expect("failed to load permissions.json");
    let permissions = std::sync::Arc::new(std::sync::RwLock::new(permissions));
    let check_permissions = permissions.clone();

    let get_commands = commands::get_commands();
    let commands = handlers::i18n::I18nHandler::internationalize_slash(get_commands);
    let command_names: Vec<String> = commands.iter().map(|c| c.name.clone()).collect();

    let framework = poise::Framework::<BotData, BotErr>::builder()
        .options(poise::FrameworkOptions {
            commands,
            prefix_options: poise::PrefixFrameworkOptions {
                prefix: Some("f.".to_string()),
                ..Default::default()
            },
            event_handler: |ctx, event, framework, _err| {
                Box::pin(async move {
                    let data = framework.user_data().await;
                    handlers::event::dispatch(ctx, data, event).await;
                    Ok(())
                })
            },
            command_check: Some(|ctx| {
                Box::pin(async move {
                    let Some(guild_id) = ctx.guild_id() else {
                        return Ok(true);
                    };
                    let member = ctx.author_member().await;
                    let Some(member) = member else {
                        return Ok(true);
                    };

                    let is_admin = member
                        .permissions
                        .map(|p| p.administrator())
                        .unwrap_or(false);
                    let roles: Vec<String> =
                        member.roles.iter().map(|r| r.get().to_string()).collect();

                    // Scope the lock so the guard never crosses an await point.
                    let allowed = {
                        let permissions = ctx.data().permissions.clone();
                        let permissions = permissions.read().unwrap_or_else(|e| e.into_inner());
                        permissions.is_allowed(
                            &guild_id.get().to_string(),
                            &ctx.command().name,
                            &roles,
                            is_admin,
                        )
                    };

                    if !allowed {
                        let _ = ctx.say(t!("reply.permission.denied").to_string()).await;
                    }

                    Ok(allowed)
                })
            }),
            on_error: |error| {
                Box::pin(async move {
                    handlers::error_hook::handle(error).await;
                })
            },
            ..Default::default()
        })
        .setup(move |ctx, _ready, framework| {
            let check_permissions = check_permissions.clone();
            Box::pin(async move {
                if let Some(guild_id) = development_guild {
                    poise::builtins::register_in_guild(
                        ctx,
                        &framework.options().commands,
                        guild_id,
                    )
                    .await?;
                } else {
                    poise::builtins::register_globally(ctx, &framework.options().commands).await?;
                }

                // Make sure every command has a permission entry for the guild.
                if let Some(guild_id) = development_guild {
                    let guild = guild_id.to_string();
                    repositories.guilds.upsert(&guild, "").await?;
                    let names: Vec<&str> = command_names.iter().map(String::as_str).collect();
                    repositories.permissions.ensure(&guild, &names).await?;
                }
                // Collect the sync work while holding the lock, then await.
                let registry = {
                    let guard = check_permissions.read().unwrap_or_else(|e| e.into_inner());
                    guard.entries()
                };
                for (guild_id, names) in registry {
                    repositories.guilds.upsert(&guild_id, "").await?;
                    let names: Vec<&str> = names.iter().map(String::as_str).collect();
                    repositories.permissions.ensure(&guild_id, &names).await?;
                }

                Ok(BotData {
                    repositories,
                    developer_id,
                    permissions,
                })
            })
        })
        .build();

    let mut discord_client = ClientBuilder::new(&token, intents)
        .framework(framework)
        .application_id(app_id)
        .status(serenity::OnlineStatus::Online)
        .await
        .expect("Error creating client");

    if let Err(err) = discord_client.start().await {
        tracing::error!(%err, "discord client stopped");
    }
}
