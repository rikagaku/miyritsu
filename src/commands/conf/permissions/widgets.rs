//! Reusable pieces of the guided permissions session: the listing and
//! editor embeds, the component menus and the session-message update.

use poise::serenity_prelude as serenity;
use serenity::all::{
    ButtonStyle, ComponentInteractionDataKind, CreateActionRow, CreateButton, CreateEmbed,
    CreateInteractionResponse, CreateInteractionResponseMessage, CreateSelectMenu,
    CreateSelectMenuKind, CreateSelectMenuOption,
};

use std::collections::HashMap;

use super::super::config::describe_allowed;
use super::custom_id;
use super::{CommandState, Pending};
use crate::handlers::error::{BotErr, BotError, ErrorKind, ErrorOrigin};
use crate::Context;

pub(super) fn listing_line(name: &str, state: &CommandState, edited: bool) -> String {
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
pub(super) fn listing_embed(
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
pub(super) fn editor_embed(command: &str, state: &CommandState, pending: &Pending) -> CreateEmbed {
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
pub(super) fn policy_menu(custom_id: &'static str) -> CreateActionRow {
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
pub(super) fn save_row() -> CreateActionRow {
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
pub(super) fn roles_menu(
    custom_id: &'static str,
    dimension: &str,
    command: &str,
) -> CreateActionRow {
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
pub(super) fn command_menu(names: &[String]) -> CreateActionRow {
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
pub(super) fn selected_values(interaction: &serenity::ComponentInteraction) -> Vec<String> {
    match &interaction.data.kind {
        ComponentInteractionDataKind::StringSelect { values } => values.clone(),
        ComponentInteractionDataKind::RoleSelect { values } => {
            values.iter().map(|role| role.get().to_string()).collect()
        }
        _ => vec![],
    }
}

/// Acknowledge an interaction by replacing the session message.
pub(super) async fn update_session(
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
