//! Discord embeds, components and interaction responses for `/help`.

use poise::serenity_prelude as serenity;
use serenity::all::{
    ButtonStyle, ComponentInteractionDataKind, CreateActionRow, CreateButton, CreateEmbed,
    CreateEmbedFooter, CreateInteractionResponse, CreateInteractionResponseMessage,
    CreateSelectMenu, CreateSelectMenuKind, CreateSelectMenuOption,
};

use super::catalog::Category;
use super::view::{self, ids, lookup_or, Entry, Model, Session, View};
use crate::handlers::error::{BotErr, BotError, ErrorKind, ErrorOrigin};
use crate::Context;

/// Embed color shared with the case embeds.
const HELP_COLOR: u32 = 0x5865f2;

fn truncate_chars(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        return value.to_string();
    }
    let mut out: String = value.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn category_name(category: Category, locale: &str) -> String {
    lookup_or(
        &format!("help.category.{}.name", category.id()),
        locale,
        category.id(),
    )
}

fn category_description(category: Category, locale: &str) -> String {
    lookup_or(
        &format!("help.category.{}.description", category.id()),
        locale,
        "",
    )
}

/// Generated usage line for a page.
pub fn usage(entry: &Entry, locale: &str) -> String {
    let mut usage = entry.display_full();
    if !entry.subcommands.is_empty() {
        let placeholder = lookup_or("help.ui.subcommand_placeholder", locale, "subcommand");
        usage.push_str(&format!(" <{placeholder}>"));
        return usage;
    }
    for param in &entry.params {
        if param.required {
            usage.push_str(&format!(" <{}>", param.name));
        } else {
            usage.push_str(&format!(" [{}]", param.name));
        }
    }
    usage
}

fn parameter_lines(entry: &Entry, locale: &str) -> Vec<String> {
    entry
        .params
        .iter()
        .map(|param| {
            let kind = lookup_or(&format!("help.type.{}", param.kind), locale, param.kind);
            let requirement = if param.required {
                lookup_or("help.ui.required", locale, "required")
            } else {
                lookup_or("help.ui.optional", locale, "optional")
            };
            format!(
                "• **{}** (`{kind}`, {requirement}) — {}",
                param.name, param.description
            )
        })
        .collect()
}

fn command_lines(entries: &[&Entry], locale: &str) -> String {
    entries
        .iter()
        .map(|entry| {
            let mut line = format!("• **{}** — {}", entry.display_full(), entry.summary);
            if !entry.access.exec {
                line.push_str(&format!(
                    " · `{}`",
                    lookup_or("help.ui.view_only", locale, "view only")
                ));
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Render the embed of the current page.
pub fn render_embed(model: &Model, session: &Session, locale: &str, locked: bool) -> CreateEmbed {
    let footer = if locked {
        lookup_or("help.ui.session_ended", locale, "Session ended.")
    } else {
        String::new()
    };

    let embed = match &session.view {
        View::Home => {
            let mut description = String::new();
            if let Some(notice) = &session.notice {
                description.push_str(&format!("> {notice}\n\n"));
            }
            description.push_str(&lookup_or("help.ui.home_intro", locale, ""));

            let categories = model.categories();
            if categories.is_empty() {
                description.push_str("\n\n");
                description.push_str(&lookup_or("help.ui.no_commands", locale, ""));
            } else {
                for category in categories {
                    description.push_str(&format!(
                        "\n\n**{}** — {}",
                        category_name(category, locale),
                        category_description(category, locale)
                    ));
                }
            }

            let mut built = CreateEmbed::new()
                .title(lookup_or("help.ui.title", locale, "Help"))
                .description(description)
                .color(HELP_COLOR);
            if !locked {
                let count = t!(
                    "help.ui.command_count",
                    locale = locale,
                    count = model.command_count()
                )
                .to_string();
                built = built.footer(CreateEmbedFooter::new(count));
            }
            built
        }
        View::Category(category) => {
            let roots = model.root_entries(*category);
            let title = category_name(*category, locale);
            let description = format!(
                "{}\n\n{}",
                category_description(*category, locale),
                command_lines(&roots, locale)
            );
            CreateEmbed::new()
                .title(title)
                .description(description)
                .color(HELP_COLOR)
                .footer(CreateEmbedFooter::new(category_name(*category, locale)))
        }
        View::Command(path) => match model.entry(path) {
            Some(entry) => render_command(model, entry, locale),
            None => CreateEmbed::new()
                .title(lookup_or("help.ui.title", locale, "Help"))
                .description(lookup_or(
                    "help.ui.no_commands",
                    locale,
                    "No commands available.",
                ))
                .color(HELP_COLOR),
        },
    };

    if footer.is_empty() {
        embed
    } else {
        embed.footer(CreateEmbedFooter::new(footer))
    }
}

fn render_command(model: &Model, entry: &Entry, locale: &str) -> CreateEmbed {
    let detail_key = format!("help.commands.{}.detail", entry.path);
    let how_key = format!("help.commands.{}.how", entry.path);
    let examples_key = format!("help.commands.{}.examples", entry.path);
    let notes_key = format!("help.commands.{}.notes", entry.path);

    let detail = view::lookup(&detail_key, locale).unwrap_or_else(|| entry.summary.clone());
    let access = if entry.access.exec {
        lookup_or("help.ui.can_run", locale, "You can run this command.")
    } else {
        lookup_or("help.ui.view_only", locale, "View only.")
    };

    let mut embed = CreateEmbed::new()
        .title(entry.display_full())
        .description(detail)
        .color(HELP_COLOR)
        .field(
            lookup_or("help.ui.usage", locale, "Usage"),
            format!("`{}`", usage(entry, locale)),
            false,
        )
        .field(lookup_or("help.ui.access", locale, "Access"), access, true)
        .field(
            lookup_or("help.ui.category", locale, "Category"),
            category_name(entry.category, locale),
            true,
        );

    let params = parameter_lines(entry, locale);
    let params_text = if params.is_empty() {
        lookup_or("help.ui.no_parameters", locale, "No parameters.")
    } else {
        params.join("\n")
    };
    embed = embed.field(
        lookup_or("help.ui.parameters", locale, "Parameters"),
        truncate_chars(&params_text, 1024),
        false,
    );

    if let Some(how) = view::lookup(&how_key, locale) {
        embed = embed.field(
            lookup_or("help.ui.how", locale, "How it works"),
            truncate_chars(&how, 1024),
            false,
        );
    }
    if let Some(examples) = view::lookup(&examples_key, locale) {
        embed = embed.field(
            lookup_or("help.ui.examples", locale, "Examples"),
            truncate_chars(&examples, 1024),
            false,
        );
    }
    if let Some(notes) = view::lookup(&notes_key, locale) {
        embed = embed.field(
            lookup_or("help.ui.notes", locale, "Notes"),
            truncate_chars(&notes, 1024),
            false,
        );
    }

    if !entry.subcommands.is_empty() {
        let children = model.child_entries(&entry.path);
        let lines = children
            .iter()
            .map(|child| {
                let mut line = format!("• **{}** — {}", child.display_full(), child.summary);
                if !child.access.exec {
                    line.push_str(&format!(
                        " · `{}`",
                        lookup_or("help.ui.view_only", locale, "view only")
                    ));
                }
                line
            })
            .collect::<Vec<_>>()
            .join("\n");
        let hint = lookup_or("help.ui.subcommands_hint", locale, "");
        embed = embed.field(
            lookup_or("help.ui.subcommands", locale, "Subcommands"),
            truncate_chars(&format!("{lines}\n\n{hint}"), 1024),
            false,
        );
    }

    embed
}

fn category_select(model: &Model, locale: &str, locked: bool) -> CreateActionRow {
    let options = model
        .categories()
        .into_iter()
        .map(|category| {
            CreateSelectMenuOption::new(category_name(category, locale), category.id())
                .description(truncate_chars(&category_description(category, locale), 100))
        })
        .collect();

    CreateActionRow::SelectMenu(
        CreateSelectMenu::new(ids::CATEGORY_MENU, CreateSelectMenuKind::String { options })
            .placeholder(lookup_or(
                "help.ui.select_category",
                locale,
                "Pick a category",
            ))
            .disabled(locked),
    )
}

fn command_select(
    model: &Model,
    category: Category,
    locale: &str,
    locked: bool,
) -> CreateActionRow {
    let options = model
        .root_entries(category)
        .into_iter()
        .map(|entry| {
            CreateSelectMenuOption::new(entry.display_full(), entry.path.clone())
                .description(truncate_chars(&entry.summary, 100))
        })
        .collect();

    CreateActionRow::SelectMenu(
        CreateSelectMenu::new(ids::COMMAND_MENU, CreateSelectMenuKind::String { options })
            .placeholder(lookup_or(
                "help.ui.select_command",
                locale,
                "Pick a command",
            ))
            .disabled(locked),
    )
}

fn subcommand_select(model: &Model, entry: &Entry, locale: &str, locked: bool) -> CreateActionRow {
    let options = model
        .child_entries(&entry.path)
        .into_iter()
        .map(|child| {
            CreateSelectMenuOption::new(child.display_full(), child.path.clone())
                .description(truncate_chars(&child.summary, 100))
        })
        .collect();

    CreateActionRow::SelectMenu(
        CreateSelectMenu::new(
            ids::SUBCOMMAND_MENU,
            CreateSelectMenuKind::String { options },
        )
        .placeholder(lookup_or(
            "help.ui.select_subcommand",
            locale,
            "Pick a subcommand",
        ))
        .disabled(locked),
    )
}

fn related_row(model: &Model, entry: &Entry, locked: bool) -> Option<CreateActionRow> {
    let buttons: Vec<CreateButton> = entry
        .related
        .iter()
        .filter_map(|path| model.entry(path))
        .take(5)
        .map(|related| {
            CreateButton::new(ids::open(&related.path))
                .label(truncate_chars(&related.display_full(), 80))
                .style(ButtonStyle::Secondary)
                .disabled(locked)
        })
        .collect();

    if buttons.is_empty() {
        None
    } else {
        Some(CreateActionRow::Buttons(buttons))
    }
}

fn nav_row(view: &View, locale: &str, locked: bool) -> CreateActionRow {
    let mut buttons = Vec::new();
    if *view != View::Home {
        buttons.push(
            CreateButton::new(ids::BACK)
                .label(lookup_or("help.ui.back", locale, "Back"))
                .style(ButtonStyle::Secondary)
                .disabled(locked),
        );
        buttons.push(
            CreateButton::new(ids::HOME)
                .label(lookup_or("help.ui.home", locale, "Home"))
                .style(ButtonStyle::Primary)
                .disabled(locked),
        );
    }
    buttons.push(
        CreateButton::new(ids::CLOSE)
            .label(lookup_or("help.ui.close", locale, "Close"))
            .style(ButtonStyle::Danger)
            .disabled(locked),
    );
    CreateActionRow::Buttons(buttons)
}

/// Render the components for the current page.
pub fn render_components(
    model: &Model,
    session: &Session,
    locale: &str,
    locked: bool,
) -> Vec<CreateActionRow> {
    let mut rows = Vec::new();

    match &session.view {
        View::Home => {
            if !model.categories().is_empty() {
                rows.push(category_select(model, locale, locked));
            }
        }
        View::Category(category) => {
            if !model.categories().is_empty() {
                rows.push(category_select(model, locale, locked));
            }
            if !model.root_entries(*category).is_empty() {
                rows.push(command_select(model, *category, locale, locked));
            }
        }
        View::Command(path) => {
            if let Some(entry) = model.entry(path) {
                if !entry.subcommands.is_empty() {
                    rows.push(subcommand_select(model, entry, locale, locked));
                }
                if let Some(row) = related_row(model, entry, locked) {
                    rows.push(row);
                }
            }
        }
    }

    rows.push(nav_row(&session.view, locale, locked));
    rows
}

/// Selected value of a string select interaction, when present.
pub fn selected_value(interaction: &serenity::ComponentInteraction) -> Option<&str> {
    match &interaction.data.kind {
        ComponentInteractionDataKind::StringSelect { values } => values.first().map(String::as_str),
        _ => None,
    }
}

fn interaction_error(context: &str, error: serenity::Error) -> BotErr {
    BotError::new(
        format!("failed to {context}: {error}"),
        ErrorKind::Other,
        ErrorOrigin::Internal,
    )
}

/// Replace the guide message with another page.
pub async fn update(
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
        .map_err(|e| interaction_error("update the help page", e))
}

/// Refuse navigation by someone other than the member who opened the guide.
pub async fn refuse(
    interaction: &serenity::ComponentInteraction,
    ctx: Context<'_>,
    locale: &str,
) -> Result<(), BotErr> {
    interaction
        .create_response(
            ctx.serenity_context(),
            CreateInteractionResponse::Message(
                CreateInteractionResponseMessage::new()
                    .content(lookup_or(
                        "help.ui.only_author",
                        locale,
                        "Only the member who opened this guide can navigate it.",
                    ))
                    .ephemeral(true),
            ),
        )
        .await
        .map_err(|e| interaction_error("refuse another member's interaction", e))
}
