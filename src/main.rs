#[macro_use]
extern crate rust_i18n;

use dotenv::dotenv;

use handlers::error::BotErr;
use poise::serenity_prelude as serenity;

use serenity::all::{ClientBuilder, GuildId};
use std::env;

mod commands;
mod db;
mod handlers;
mod startup;
mod tests;
mod utils;

/// Shared state handed to every command and event handler.
pub struct BotData {
    pub repositories: db::repository::Repositories,
    pub developer_id: Option<serenity::UserId>,
    pub permissions: std::sync::Arc<std::sync::RwLock<handlers::permission::PermissionsHandler>>,
    /// Where `permissions.json` lives, so permission edits can persist.
    pub permissions_file: String,
}

/// Convenience alias for poise's command context.
pub type Context<'a> = poise::Context<'a, BotData, BotErr>;

rust_i18n::i18n!();

/// Authorization check shared by every command.
///
/// The whole decision lives in `handlers::authorization`, where the
/// developer bypass (#71) runs before any other rule; see that module's
/// documentation for why the Discord permission requirements moved out of
/// the `required_permissions` annotations.
async fn command_check(ctx: poise::Context<'_, BotData, BotErr>) -> Result<bool, BotErr> {
    let Some(guild_id) = ctx.guild_id() else {
        return Ok(true);
    };
    let Some(member) = ctx.author_member().await else {
        return Ok(true);
    };

    let roles: Vec<String> = member.roles.iter().map(|r| r.get().to_string()).collect();
    let root_command = ctx
        .parent_commands()
        .first()
        .map(|command| command.name.as_str())
        .unwrap_or(ctx.command().name.as_str());

    // Scope the lock so the guard never crosses an await point.
    let decision = {
        let permissions = ctx.data().permissions.clone();
        let permissions = permissions.read().unwrap_or_else(|e| e.into_inner());
        handlers::authorization::authorize(
            ctx.data().developer_id,
            ctx.author().id,
            Some(guild_id.get()),
            member.permissions,
            &roles,
            root_command,
            ctx.command().name.as_str(),
            &permissions,
        )
    };

    if decision == handlers::authorization::Decision::Deny {
        let _ = ctx.say(t!("reply.permission.denied").to_string()).await;
        return Ok(false);
    }

    Ok(true)
}

/// Register commands with Discord (in the dev guild, or globally).
async fn register(
    ctx: &serenity::Context,
    framework: &poise::Framework<BotData, BotErr>,
    development_guild: Option<GuildId>,
) -> Result<(), BotErr> {
    match development_guild {
        Some(guild_id) => {
            poise::builtins::register_in_guild(ctx, &framework.options().commands, guild_id)
                .await?;
        }
        None => poise::builtins::register_globally(ctx, &framework.options().commands).await?,
    }

    Ok(())
}

/// Ensure the guild and its command permission rows exist.
async fn sync_guild_permissions(
    repositories: &db::repository::Repositories,
    guild_id: &str,
    names: &[String],
) -> Result<(), BotErr> {
    repositories.guilds.upsert(guild_id, "").await?;
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    repositories.permissions.ensure(guild_id, &names).await
}

/// Everything the setup closure needs, moved in as a single value.
struct SetupState {
    development_guild: Option<GuildId>,
    developer_id: Option<serenity::UserId>,
    repositories: db::repository::Repositories,
    permissions: std::sync::Arc<std::sync::RwLock<handlers::permission::PermissionsHandler>>,
    permissions_file: String,
    command_names: Vec<String>,
}

/// Register commands and sync permission rows on startup.
async fn setup(
    ctx: &serenity::Context,
    framework: &poise::Framework<BotData, BotErr>,
    state: SetupState,
) -> Result<BotData, BotErr> {
    register(ctx, framework, state.development_guild).await?;

    if let Some(guild_id) = state.development_guild {
        sync_guild_permissions(
            &state.repositories,
            &guild_id.to_string(),
            &state.command_names,
        )
        .await?;
    }

    // Collect the sync work while holding the lock, then release it.
    let registry = {
        let guard = state.permissions.read().unwrap_or_else(|e| e.into_inner());
        guard.entries()
    };
    for (guild_id, names) in registry {
        sync_guild_permissions(&state.repositories, &guild_id, &names).await?;
    }

    Ok(BotData {
        repositories: state.repositories,
        developer_id: state.developer_id,
        permissions: state.permissions,
        permissions_file: state.permissions_file,
    })
}

/// Build the poise framework: options, setup closure and command sync.
fn build_framework(
    development_guild: Option<GuildId>,
    developer_id: Option<serenity::UserId>,
    repositories: db::repository::Repositories,
    permissions: std::sync::Arc<std::sync::RwLock<handlers::permission::PermissionsHandler>>,
    permissions_file: String,
    commands: Vec<poise::Command<BotData, BotErr>>,
    command_names: Vec<String>,
) -> poise::Framework<BotData, BotErr> {
    let setup_state = SetupState {
        development_guild,
        developer_id,
        repositories,
        permissions,
        permissions_file,
        command_names,
    };

    poise::Framework::<BotData, BotErr>::builder()
        .options(poise::FrameworkOptions {
            commands,
            event_handler: |ctx, event, framework, _err| {
                Box::pin(async move {
                    let data = framework.user_data().await;
                    handlers::event::dispatch(ctx, data, event).await;
                    Ok(())
                })
            },
            command_check: Some(|ctx| Box::pin(command_check(ctx))),
            on_error: |error| {
                Box::pin(async move {
                    handlers::error_hook::handle(error).await;
                })
            },
            ..Default::default()
        })
        .setup(move |ctx, _ready, framework| Box::pin(setup(ctx, framework, setup_state)))
        .build()
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv().ok();
    handlers::log::init();

    let env_values: std::collections::HashMap<String, String> = env::vars().collect();
    let startup::Startup {
        token,
        app_id,
        database_url,
        development_guild,
        developer_id,
    } = startup::from_lookup(|key| env_values.get(key).cloned())?;

    let pool = db::sqlite::connect(&database_url).await?;
    let repositories = db::build_sqlite_repositories(pool);

    let permissions_path =
        env::var("PERMISSIONS_FILE").unwrap_or_else(|_| "permissions.json".to_string());
    // A corrupted permissions.json is data corruption: boot is refused
    // with a clear error instead of running without permissions (#83).
    let loaded = handlers::permission::PermissionsHandler::load_from(&permissions_path)?;

    let permissions = std::sync::Arc::new(std::sync::RwLock::new(loaded));

    let commands = handlers::i18n::I18nHandler::internationalize_slash(commands::get_commands());
    let command_names: Vec<String> = commands.iter().map(|c| c.name.clone()).collect();

    let framework = build_framework(
        development_guild,
        developer_id,
        repositories,
        permissions,
        permissions_path,
        commands,
        command_names,
    );

    let mut discord_client = ClientBuilder::new(&token, startup::gateway_intents())
        .framework(framework)
        .application_id(app_id)
        .status(serenity::OnlineStatus::Online)
        .await?;

    if let Err(err) = discord_client.start().await {
        tracing::error!(%err, "discord client stopped");
    }

    Ok(())
}
