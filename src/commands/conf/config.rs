use std::collections::HashMap;

use poise::serenity_prelude as serenity;
use serenity::all::{
    ButtonStyle, ComponentInteractionDataKind, CreateActionRow, CreateButton, CreateEmbed,
    CreateInteractionResponse, CreateInteractionResponseMessage, CreateSelectMenu,
    CreateSelectMenuKind, CreateSelectMenuOption,
};

use crate::{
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

/// How long a permissions-editing session stays open.
const SESSION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// Custom ids of the interactive components, one per decision point.
mod custom_id {
    pub const COMMAND: &str = "perms.command";
    pub const READ: &str = "perms.read";
    pub const EXEC: &str = "perms.exec";
    pub const ROLES_READ: &str = "perms.roles.read";
    pub const ROLES_EXEC: &str = "perms.roles.exec";
    pub const SAVE: &str = "perms.save";
    pub const BACK: &str = "perms.back";
    pub const CANCEL: &str = "perms.cancel";
}

/// Edits waiting to be saved, in the storage form.
#[derive(Default, Clone, PartialEq, Eq)]
struct Pending {
    read: Option<String>,
    exec: Option<String>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.read.is_none() && self.exec.is_none()
    }
}

/// Current read/exec of one command, in the storage form.
#[derive(Clone, PartialEq, Eq)]
struct CommandState {
    read: String,
    exec: String,
}

/// The command picked in the session, plus its unapplied edits.
///
/// Edits are keyed per command and survive navigation: going back to the
/// listing and picking another command keeps the first command's edits
/// until they are saved (or the session ends with Cancel).
#[derive(Default)]
struct Session {
    command: Option<String>,
    edits: HashMap<String, Pending>,
}

impl Session {
    /// The pending edits of `command`, when any.
    fn pending_for(&self, command: &str) -> Pending {
        self.edits.get(command).cloned().unwrap_or_default()
    }
}

/// One line of the listing embed for a command.
fn listing_line(name: &str, state: &CommandState, edited: bool) -> String {
    let read = t!("reply.config.permissions.read_label").to_string();
    let exec = t!("reply.config.permissions.exec_label").to_string();
    let mut line = format!(
        "• **{name}** — {read}: {}, {exec}: {}",
        describe_allowed(&state.read),
        describe_allowed(&state.exec),
    );

    if edited {
        line.push(' ');
        line.push_str(t!("reply.config.permissions.unsaved").as_ref());
    }

    line
}

/// The listing embed shown when the session opens.
///
/// Commands with unsaved edits are marked, since those edits survive
/// navigating back and forth but only persist on Save.
fn listing_embed(
    states: &HashMap<String, CommandState>,
    edits: &HashMap<String, Pending>,
) -> CreateEmbed {
    let edited: std::collections::HashSet<&String> = edits
        .iter()
        .filter(|(_, pending)| !pending.is_empty())
        .map(|(command, _)| command)
        .collect();

    let mut lines: Vec<String> = states
        .iter()
        .map(|(name, state)| listing_line(name, state, edited.contains(name)))
        .collect();
    lines.sort();

    let intro = t!("reply.config.permissions.list").to_string();
    CreateEmbed::new()
        .title(t!("reply.config.permissions.title").to_string())
        .description(format!("{}\n\n{}", intro, lines.join("\n")))
}

/// The embed of the command editing view, with pending edits applied.
fn editor_embed(command: &str, state: &CommandState, pending: &Pending) -> CreateEmbed {
    let read = pending.read.clone().unwrap_or_else(|| state.read.clone());
    let exec = pending.exec.clone().unwrap_or_else(|| state.exec.clone());

    CreateEmbed::new()
        .title(t!("reply.config.permissions.command_title", command = command).to_string())
        .field(
            t!("reply.config.permissions.read_label").to_string(),
            describe_allowed(&read),
            true,
        )
        .field(
            t!("reply.config.permissions.exec_label").to_string(),
            describe_allowed(&exec),
            true,
        )
}

/// A select menu offering the three policies of one dimension.
fn policy_menu(custom_id: &'static str) -> CreateActionRow {
    CreateActionRow::SelectMenu(
        CreateSelectMenu::new(
            custom_id,
            CreateSelectMenuKind::String {
                options: vec![
                    CreateSelectMenuOption::new(
                        t!("reply.config.permissions.public").to_string(),
                        "public",
                    ),
                    CreateSelectMenuOption::new(
                        t!("reply.config.permissions.private").to_string(),
                        "private",
                    ),
                    CreateSelectMenuOption::new(
                        t!("reply.config.permissions.roles").to_string(),
                        "roles",
                    ),
                ],
            },
        )
        .placeholder(if custom_id == custom_id::READ {
            t!("reply.config.permissions.select_read").to_string()
        } else {
            t!("reply.config.permissions.select_exec").to_string()
        }),
    )
}

/// The back/save/cancel buttons shown below every editing view.
fn save_row() -> CreateActionRow {
    CreateActionRow::Buttons(vec![
        CreateButton::new(custom_id::BACK)
            .label(t!("reply.config.permissions.back").to_string())
            .style(ButtonStyle::Secondary),
        CreateButton::new(custom_id::SAVE)
            .label(t!("reply.config.permissions.save").to_string())
            .style(ButtonStyle::Success),
        CreateButton::new(custom_id::CANCEL)
            .label(t!("reply.config.permissions.cancel").to_string())
            .style(ButtonStyle::Secondary),
    ])
}

/// The role multi-select of one dimension.
fn roles_menu(custom_id: &'static str, dimension: &str, command: &str) -> CreateActionRow {
    CreateActionRow::SelectMenu(
        CreateSelectMenu::new(
            custom_id,
            CreateSelectMenuKind::Role {
                default_roles: None,
            },
        )
        .min_values(1)
        .max_values(25)
        .placeholder(
            t!(
                "reply.config.permissions.roles_for",
                dimension = dimension,
                command = command
            )
            .to_string(),
        ),
    )
}

/// A select menu listing the root commands to edit.
fn command_menu(names: &[String]) -> CreateActionRow {
    CreateActionRow::SelectMenu(
        CreateSelectMenu::new(
            custom_id::COMMAND,
            CreateSelectMenuKind::String {
                options: names
                    .iter()
                    .take(25)
                    .map(|name| CreateSelectMenuOption::new(name.clone(), name.clone()))
                    .collect(),
            },
        )
        .placeholder(t!("reply.config.permissions.select_command").to_string()),
    )
}

/// The selected values of a select-menu interaction, as ids/keys.
///
/// Works for string selects (policy/command keys) and role selects (role
/// ids); other component types yield nothing.
fn selected_values(interaction: &serenity::ComponentInteraction) -> Vec<String> {
    match &interaction.data.kind {
        ComponentInteractionDataKind::StringSelect { values } => values.clone(),
        ComponentInteractionDataKind::RoleSelect { values } => {
            values.iter().map(|role| role.get().to_string()).collect()
        }
        _ => vec![],
    }
}

/// Acknowledge an interaction by replacing the session message.
async fn update_session(
    interaction: &serenity::ComponentInteraction,
    ctx: Context<'_>,
    embed: CreateEmbed,
    components: Vec<CreateActionRow>,
) -> Result<(), BotErr> {
    interaction
        .create_response(
            ctx.serenity_context(),
            CreateInteractionResponse::UpdateMessage(
                CreateInteractionResponseMessage::new()
                    .embed(embed)
                    .components(components),
            ),
        )
        .await
        .map_err(|e| {
            BotError::new(
                format!("failed to update the permissions session: {e}"),
                ErrorKind::Other,
                ErrorOrigin::Internal,
            )
        })
}

/// Everything one interaction arm needs to act on the session.
struct Arm<'a> {
    ctx: Context<'a>,
    interaction: &'a serenity::ComponentInteraction,
    guild: &'a str,
    names: &'a [String],
    states: &'a mut HashMap<String, CommandState>,
    session: &'a mut Session,
}

impl Arm<'_> {
    /// The command being edited and its (stored) state, if any.
    fn selected(&self) -> Option<(String, CommandState)> {
        let command = self.session.command.as_ref()?;
        let state = self.states.get(command).cloned()?;
        Some((command.clone(), state))
    }

    /// Show the listing of every command with its current state.
    async fn show_listing(&self) -> Result<(), BotErr> {
        update_session(
            self.interaction,
            self.ctx,
            listing_embed(self.states, &self.session.edits),
            vec![command_menu(self.names), save_row()],
        )
        .await
    }

    /// Show the editor of `command` with its policy menus.
    async fn show_editor(&self, command: &str, state: &CommandState) -> Result<(), BotErr> {
        update_session(
            self.interaction,
            self.ctx,
            editor_embed(command, state, &self.session.pending_for(command)),
            vec![
                policy_menu(custom_id::READ),
                policy_menu(custom_id::EXEC),
                save_row(),
            ],
        )
        .await
    }
}

/// What an arm decided about the session: keep going or end it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Continue,
    End,
}

/// The user picked a command to edit.
async fn command_picked(arm: &mut Arm<'_>) -> Result<Outcome, BotErr> {
    let command = selected_values(arm.interaction)
        .first()
        .cloned()
        .unwrap_or_default();
    arm.session.command = Some(command.clone());

    let state = arm.states.get(&command).cloned().unwrap_or(CommandState {
        read: "private".to_string(),
        exec: "private".to_string(),
    });
    arm.show_editor(&command, &state).await?;

    Ok(Outcome::Continue)
}

/// The user picked a policy for one dimension (`public`, `private` or the
/// role picker).
async fn policy_picked(arm: &mut Arm<'_>, read: bool) -> Result<Outcome, BotErr> {
    let Some((command, state)) = arm.selected() else {
        return Ok(Outcome::Continue);
    };

    let values = selected_values(arm.interaction);
    let value = values.first().map(String::as_str);

    if value == Some("roles") {
        let dimension = if read {
            t!("reply.config.permissions.dimension_read").to_string()
        } else {
            t!("reply.config.permissions.dimension_exec").to_string()
        };
        let roles_custom_id = if read {
            custom_id::ROLES_READ
        } else {
            custom_id::ROLES_EXEC
        };
        update_session(
            arm.interaction,
            arm.ctx,
            editor_embed(&command, &state, &arm.session.pending_for(&command)),
            vec![
                roles_menu(roles_custom_id, &dimension, &command),
                save_row(),
            ],
        )
        .await?;

        return Ok(Outcome::Continue);
    }

    {
        let edit = arm.session.edits.entry(command.clone()).or_default();
        if read {
            edit.read = value.map(str::to_string);
        } else {
            edit.exec = value.map(str::to_string);
        }
    }

    arm.show_editor(&command, &state).await?;
    Ok(Outcome::Continue)
}

/// The user picked roles for one dimension.
async fn roles_picked(arm: &mut Arm<'_>, read: bool) -> Result<Outcome, BotErr> {
    let Some((command, state)) = arm.selected() else {
        return Ok(Outcome::Continue);
    };

    let roles: Vec<String> = selected_values(arm.interaction);

    // Discord already validated the roles; an empty pick is a no-op.
    if !roles.is_empty() {
        let value = roles.join(",");
        let edit = arm.session.edits.entry(command.clone()).or_default();
        if read {
            edit.read = Some(value);
        } else {
            edit.exec = Some(value);
        }
    }

    arm.show_editor(&command, &state).await?;
    Ok(Outcome::Continue)
}

/// The user saved the pending edits of the open command.
async fn save_edits(arm: &mut Arm<'_>) -> Result<Outcome, BotErr> {
    let Some(command) = arm.session.command.clone() else {
        // Nothing picked yet: back to the listing.
        return back_to_listing(arm).await;
    };

    let pending = arm.session.pending_for(&command);
    update_permissions(
        arm.ctx,
        arm.guild,
        &command,
        pending.read.as_deref(),
        pending.exec.as_deref(),
    )
    .await?;

    // Refresh the local state with what was saved.
    let fallback = CommandState {
        read: "private".to_string(),
        exec: "private".to_string(),
    };
    let state = arm
        .states
        .entry(command.clone())
        .or_insert(fallback.clone());
    if let Some(read) = &pending.read {
        state.read = read.clone();
    }
    if let Some(exec) = &pending.exec {
        state.exec = exec.clone();
    }
    arm.session.edits.remove(&command);

    update_session(
        arm.interaction,
        arm.ctx,
        editor_embed(
            &command,
            arm.states.get(&command).unwrap_or(&fallback),
            &Pending::default(),
        )
        .description(t!("reply.config.permissions.saved", command = command).to_string()),
        vec![
            policy_menu(custom_id::READ),
            policy_menu(custom_id::EXEC),
            save_row(),
        ],
    )
    .await?;

    Ok(Outcome::Continue)
}

/// Back to the listing; unsaved edits stay per command.
async fn back_to_listing(arm: &mut Arm<'_>) -> Result<Outcome, BotErr> {
    arm.session.command = None;
    arm.show_listing().await?;
    Ok(Outcome::Continue)
}

/// Close the session with the cancellation notice.
async fn end_session(arm: &mut Arm<'_>) -> Result<Outcome, BotErr> {
    update_session(
        arm.interaction,
        arm.ctx,
        CreateEmbed::new().description(t!("reply.config.permissions.canceled").to_string()),
        vec![],
    )
    .await?;

    Ok(Outcome::End)
}

/// Route one interaction to its arm.
async fn dispatch(arm: &mut Arm<'_>) -> Result<Outcome, BotErr> {
    match arm.interaction.data.custom_id.as_str() {
        custom_id::COMMAND => command_picked(arm).await,
        custom_id::READ => policy_picked(arm, true).await,
        custom_id::EXEC => policy_picked(arm, false).await,
        custom_id::ROLES_READ => roles_picked(arm, true).await,
        custom_id::ROLES_EXEC => roles_picked(arm, false).await,
        custom_id::SAVE => save_edits(arm).await,
        custom_id::BACK => back_to_listing(arm).await,
        custom_id::CANCEL => end_session(arm).await,
        _ => Ok(Outcome::Continue),
    }
}

/// The stored state of every editable command, keyed by name.
async fn load_states(
    ctx: Context<'_>,
    guild: &str,
) -> Result<HashMap<String, CommandState>, BotErr> {
    Ok(ctx
        .data()
        .repositories
        .permissions
        .list(guild)
        .await?
        .into_iter()
        .map(|row| {
            (
                row.command_name,
                CommandState {
                    read: row.min_viewer,
                    exec: row.allowed,
                },
            )
        })
        .collect())
}

/// Open the session: the listing with a command select menu.
async fn open_listing(
    ctx: Context<'_>,
    names: &[String],
    states: &HashMap<String, CommandState>,
    session: &Session,
) -> Result<serenity::Message, BotErr> {
    let reply = ctx
        .send(
            poise::CreateReply::default()
                .embed(listing_embed(states, &session.edits))
                .components(vec![command_menu(names), save_row()]),
        )
        .await?;

    Ok(reply.into_message().await?)
}

/// The interaction loop: await one author interaction at a time and route
/// it, until the session ends or expires.
async fn run_session(
    ctx: Context<'_>,
    guild: &str,
    names: &[String],
    states: &mut HashMap<String, CommandState>,
    session: &mut Session,
    message: &serenity::Message,
) -> Result<(), BotErr> {
    loop {
        let Some(interaction) = message
            .await_component_interaction(ctx.serenity_context())
            .author_id(ctx.author().id)
            .timeout(SESSION_TIMEOUT)
            .await
        else {
            // The session expired: disable further input with a notice.
            let _ = ctx
                .say(t!("reply.config.permissions.timeout").to_string())
                .await;
            return Ok(());
        };

        let mut arm = Arm {
            ctx,
            interaction: &interaction,
            guild,
            names,
            states,
            session,
        };

        if matches!(dispatch(&mut arm).await?, Outcome::End) {
            return Ok(());
        }
    }
}

/// View and edit per-command permissions (read/exec) in a guided flow.
#[poise::command(slash_command, guild_only)]
pub async fn permissions(
    ctx: Context<'_>,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;
    let guild = guild_id.get().to_string();

    // Every root command is editable, even on guilds never synced before.
    let mut names: Vec<String> = ctx
        .framework()
        .options()
        .commands
        .iter()
        .map(|command| command.name.clone())
        .collect();
    names.sort();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    ctx.data()
        .repositories
        .permissions
        .ensure(&guild, &refs)
        .await?;

    let mut states = load_states(ctx, &guild).await?;
    let mut session = Session::default();
    let message = open_listing(ctx, &names, &states, &session).await?;

    run_session(ctx, &guild, &names, &mut states, &mut session, &message).await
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
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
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

    #[test]
    fn listing_line_shows_both_dimensions() {
        let state = CommandState {
            read: "public".to_string(),
            exec: "111,222".to_string(),
        };

        let line = listing_line("ban", &state, false);
        assert!(line.contains("**ban**"), "{line}");
        assert!(line.contains("`public`"), "{line}");
        assert!(line.contains("<@&111>, <@&222>"), "{line}");

        // A command with unsaved edits is marked so the marker survives
        // navigating back to the listing.
        let edited = listing_line("ban", &state, true);
        assert!(edited.contains("**ban**"), "{edited}");
        assert!(edited.len() > line.len(), "{edited}");
        assert_ne!(
            t!("reply.config.permissions.unsaved").to_string(),
            "reply.config.permissions.unsaved"
        );
    }

    #[test]
    fn the_guided_flow_texts_resolve() {
        for key in [
            "reply.config.permissions.title",
            "reply.config.permissions.list",
            "reply.config.permissions.canceled",
            "reply.config.permissions.timeout",
        ] {
            let text = t!(key).to_string();
            assert_ne!(text, key, "missing translation for {key}");
        }
    }
}
