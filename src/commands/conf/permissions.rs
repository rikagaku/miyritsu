use std::collections::HashMap;

use poise::serenity_prelude as serenity;
use serenity::all::CreateEmbed;

use super::config::update_permissions;
use crate::{handlers::error::BotErr, utils::matchs, Context};

/// How long a permissions-editing session stays open.
const SESSION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// Custom ids of the interactive components, one per decision point.
pub(super) mod custom_id {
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
pub(super) struct Pending {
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
pub(super) struct CommandState {
    pub(super) read: String,
    pub(super) exec: String,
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

pub mod widgets;

#[cfg(test)]
use widgets::listing_line;
use widgets::{
    command_menu, editor_embed, listing_embed, policy_menu, roles_menu, save_row, selected_values,
    update_session,
};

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

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;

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
