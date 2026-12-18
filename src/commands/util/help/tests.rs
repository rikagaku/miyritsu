#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)

use std::collections::{BTreeSet, HashMap};

use poise::serenity_prelude as serenity;

use super::catalog::{self, Category};
use super::view::{self, build_model, lookup, parse_action, Action, Model, Session, View};
use super::widgets;
use crate::handlers::permission::CommandAccess as Access;
use crate::{commands, BotData};

type Command = poise::Command<BotData, crate::handlers::error::BotErr>;

fn access(read: bool, exec: bool) -> Access {
    Access { read, exec }
}

fn all_commands() -> Vec<Command> {
    commands::get_commands()
}

fn model_with(cases: &[(&str, Access)], locale: &str) -> Model {
    let commands = all_commands();
    let map: HashMap<&str, Access> = cases.iter().copied().collect();
    build_model(&commands, locale, |root| {
        map.get(root).copied().unwrap_or(Access {
            read: false,
            exec: false,
        })
    })
}

fn model_all(locale: &str) -> Model {
    let commands = all_commands();
    build_model(&commands, locale, |_| access(true, true))
}

fn walk<'a>(command: &'a Command, path: &str, f: &mut impl FnMut(&str, &'a Command)) {
    f(path, command);
    for sub in &command.subcommands {
        walk(sub, &format!("{path}.{}", sub.name), f);
    }
}

fn for_each_command(mut f: impl FnMut(&str, &Command)) {
    let commands = all_commands();
    for command in &commands {
        walk(command, &command.name, &mut f);
    }
}

fn command_tree_paths() -> Vec<String> {
    let mut paths = Vec::new();
    for_each_command(|path, _| paths.push(path.to_string()));
    paths
}

#[test]
fn every_registered_command_and_subcommand_has_a_catalog_entry() {
    let command_paths: BTreeSet<String> = command_tree_paths().into_iter().collect();
    let catalog_paths: BTreeSet<String> = catalog::CATALOG
        .iter()
        .map(|meta| meta.path.to_string())
        .collect();

    assert_eq!(
        command_paths, catalog_paths,
        "the help catalog must match the registered command tree exactly"
    );

    let mut seen = BTreeSet::new();
    for meta in catalog::CATALOG {
        assert!(
            seen.insert(meta.path),
            "duplicate catalog path {}",
            meta.path
        );
        for related in meta.related {
            assert!(
                catalog::meta(related).is_some(),
                "{} links to unknown related page {related}",
                meta.path
            );
        }
    }
}

#[test]
fn subcommands_share_their_root_category() {
    for path in command_tree_paths() {
        let Some(meta) = catalog::meta(&path) else {
            continue;
        };
        if let Some((root, _)) = path.split_once('.') {
            let root_meta = catalog::meta(root).unwrap();
            assert_eq!(
                meta.category, root_meta.category,
                "{path} must share the category of its root {root}"
            );
        }
    }
}

#[test]
fn every_page_has_complete_text_in_both_locales() {
    for meta in catalog::CATALOG {
        for locale in ["en", "pt-BR"] {
            for field in ["detail", "how", "examples"] {
                let key = format!("help.commands.{}.{field}", meta.path);
                let value = lookup(&key, locale)
                    .unwrap_or_else(|| panic!("missing translation {key} [{locale}]"));
                let limit = if field == "detail" { 4096 } else { 1024 };
                assert!(
                    value.chars().count() <= limit,
                    "{key} [{locale}] exceeds the Discord embed field/description limit of {limit}"
                );
            }

            let notes_key = format!("help.commands.{}.notes", meta.path);
            if let Some(notes) = lookup(&notes_key, locale) {
                assert!(
                    notes.chars().count() <= 1024,
                    "{notes_key} [{locale}] exceeds the Discord embed field limit"
                );
            }
        }
    }
}

#[test]
fn every_category_has_name_and_description_in_both_locales() {
    for category in Category::ALL {
        for locale in ["en", "pt-BR"] {
            for suffix in ["name", "description"] {
                let key = format!("help.category.{}.{suffix}", category.id());
                assert!(
                    lookup(&key, locale).is_some(),
                    "missing translation {key} [{locale}]"
                );
            }
        }
    }
}

#[test]
fn every_ui_string_and_parameter_type_exists_in_both_locales() {
    let keys = [
        "help.ui.title",
        "help.ui.home_intro",
        "help.ui.no_commands",
        "help.ui.command_count",
        "help.ui.select_category",
        "help.ui.select_command",
        "help.ui.select_subcommand",
        "help.ui.usage",
        "help.ui.access",
        "help.ui.can_run",
        "help.ui.view_only",
        "help.ui.category",
        "help.ui.parameters",
        "help.ui.no_parameters",
        "help.ui.required",
        "help.ui.optional",
        "help.ui.how",
        "help.ui.examples",
        "help.ui.notes",
        "help.ui.subcommands",
        "help.ui.subcommands_hint",
        "help.ui.back",
        "help.ui.home",
        "help.ui.close",
        "help.ui.only_author",
        "help.ui.session_ended",
        "help.ui.not_found",
        "help.ui.subcommand_placeholder",
        "help.type.string",
        "help.type.integer",
        "help.type.boolean",
        "help.type.user",
        "help.type.channel",
        "help.type.role",
        "help.type.mentionable",
        "help.type.number",
        "help.type.attachment",
        "help.type.unknown",
    ];

    for locale in ["en", "pt-BR"] {
        for key in keys {
            assert!(
                lookup(key, locale).is_some(),
                "missing translation {key} [{locale}]"
            );
        }
    }
}

#[test]
fn every_command_name_description_and_parameter_is_localized() {
    let mut missing = Vec::new();
    for_each_command(|path, command| {
        for locale in ["en", "pt-BR"] {
            for suffix in ["name", "description"] {
                let key = format!("command.{path}.{suffix}");
                if lookup(&key, locale).is_none() {
                    missing.push(format!("{key} [{locale}]"));
                }
            }
            for param in &command.parameters {
                for suffix in ["name", "description"] {
                    let key = format!("command.{path}.{}.{suffix}", param.name);
                    if lookup(&key, locale).is_none() {
                        missing.push(format!("{key} [{locale}]"));
                    }
                }
            }
        }
    });
    assert!(
        missing.is_empty(),
        "missing translations:\n{}",
        missing.join("\n")
    );
}

#[test]
fn model_lists_every_visible_command_in_catalog_order() {
    let model = model_all("en");
    assert_eq!(model.command_count(), 20);
    assert_eq!(model.entries().len(), 45);
    assert_eq!(model.categories(), Category::ALL.to_vec());

    let paths: Vec<&str> = model
        .entries()
        .iter()
        .map(|entry| entry.path.as_str())
        .collect();
    let mut sorted = paths.clone();
    sorted.sort_by_key(|path| catalog::position(path).unwrap());
    assert_eq!(paths, sorted);

    assert_eq!(model.entry("ban").unwrap().display_full(), "/ban");
    assert_eq!(
        model.entry("config.log_channel").unwrap().display_full(),
        "/config log-channel"
    );
    assert_eq!(model.entry("ban").unwrap().params[0].kind, "user");
    assert_eq!(model.entry("ban").unwrap().params[3].kind, "boolean");
    assert!(model.entry("ban").unwrap().params[0].required);
    assert!(!model.entry("ban").unwrap().params[3].required);
}

#[test]
fn model_uses_localized_names_and_descriptions() {
    let model = model_all("pt-BR");
    let kick = model.entry("kick").unwrap();
    assert_eq!(kick.display_full(), "/remover");
    assert_eq!(kick.params[0].name, "usuário");
    assert!(kick.params[0].description.contains("Quem"));
    assert_eq!(kick.summary, "Remova um usuário e especifique um motivo!");

    let config = model.entry("config").unwrap();
    let child = model.entry("config.log_channel").unwrap();
    assert_eq!(config.display_full(), "/config");
    assert_eq!(child.display_full(), "/config canal-de-log");
    assert!(config
        .subcommands
        .contains(&"config.log_channel".to_string()));
    assert_eq!(config.subcommands.len(), 4);
}

#[test]
fn read_permission_hides_command_and_its_subcommands() {
    let model = model_with(&[("config", access(false, true))], "en");
    assert!(model.entry("config").is_none());
    assert!(model.entry("config.log_channel").is_none());
    assert!(model.categories().is_empty());

    let visible = model_with(&[("config", access(true, false))], "en");
    assert!(visible.entry("config").is_some());
    assert!(visible.entry("config.log_channel").is_some());
    assert!(!visible.entry("config.permissions").unwrap().access.exec);
    assert_eq!(visible.categories(), vec![Category::Configuration]);
}

#[test]
fn view_only_and_hidden_relations_are_filtered() {
    let model = model_with(
        &[
            ("ban", access(true, false)),
            ("kick", access(true, true)),
            ("case", access(true, true)),
        ],
        "en",
    );
    let ban = model.entry("ban").unwrap();
    assert!(!ban.access.exec);
    assert_eq!(ban.related, vec!["case", "kick"]);
    assert!(model.entry("punishment.undo").is_none());
    assert_eq!(
        model.categories(),
        vec![Category::Moderation, Category::Cases]
    );
}

#[test]
fn search_resolves_canonical_localized_paths_and_leaf_names() {
    let en = model_all("en");
    assert_eq!(en.resolve_search("ban").unwrap().path, "ban");
    assert_eq!(en.resolve_search("/ban").unwrap().path, "ban");
    assert_eq!(en.resolve_search("BAN").unwrap().path, "ban");
    assert_eq!(
        en.resolve_search("config log-channel").unwrap().path,
        "config.log_channel"
    );
    assert_eq!(
        en.resolve_search("config.log_channel").unwrap().path,
        "config.log_channel"
    );
    assert_eq!(
        en.resolve_search("log-channel").unwrap().path,
        "config.log_channel"
    );
    assert_eq!(
        en.resolve_search("config command-permissions")
            .unwrap()
            .path,
        "config.command_permissions"
    );
    assert!(en.resolve_search("does-not-exist").is_none());
    assert!(
        en.resolve_search("list").is_none(),
        "ambiguous leaf must not resolve"
    );

    let pt = model_all("pt-BR");
    assert_eq!(pt.resolve_search("ajuda").unwrap().path, "help");
    assert_eq!(pt.resolve_search("remover").unwrap().path, "kick");
    assert_eq!(
        pt.resolve_search("config canal-de-log").unwrap().path,
        "config.log_channel"
    );
    assert_eq!(
        pt.resolve_search("permissões-de-comando").unwrap().path,
        "config.command_permissions"
    );
    assert!(pt.resolve_search("perfil").is_none(), "unknown pt-BR name");
    assert_eq!(pt.resolve_search("config").unwrap().path, "config");
}

#[test]
fn search_never_resolves_a_hidden_command() {
    let model = model_with(&[("kick", access(true, true))], "en");
    assert!(model.resolve_search("ban").is_none());
    assert_eq!(model.resolve_search("kick").unwrap().path, "kick");
}

#[test]
fn autocomplete_suggests_visible_matches_and_skips_hidden_ones() {
    let en = model_all("en");
    let suggestions = en.suggestions("ban");
    assert!(suggestions.iter().any(|s| s.value == "ban"));
    assert!(suggestions.iter().all(|s| s.label.starts_with('/')));

    let multi = en.suggestions("config perm");
    assert!(multi
        .iter()
        .any(|s| s.value == "config.command_permissions"));
    assert!(multi.iter().any(|s| s.value == "config.permissions"));
    assert_eq!(en.suggestions("").len(), 25);

    let pt = model_all("pt-BR");
    let pt_suggestions = pt.suggestions("canal-de");
    assert!(pt_suggestions
        .iter()
        .any(|s| s.value == "config.log_channel"));
    assert!(pt_suggestions
        .iter()
        .any(|s| s.value == "config.pearl_channel"));

    let hidden = model_with(
        &[("kick", access(true, true)), ("ban", access(false, false))],
        "en",
    );
    let hidden_suggestions = hidden.suggestions("ban");
    assert!(hidden_suggestions.iter().all(|s| s.value != "ban"));
    assert!(hidden.suggestions("kick").iter().any(|s| s.value == "kick"));
}

#[test]
fn actions_decode_from_select_values_buttons_and_related_links() {
    assert_eq!(
        parse_action("help.category", Some("moderation")),
        Some(Action::PickCategory(Category::Moderation))
    );
    assert_eq!(parse_action("help.category", Some("nope")), None);
    assert_eq!(
        parse_action("help.command", Some("ban")),
        Some(Action::Open("ban".to_string()))
    );
    assert_eq!(
        parse_action("help.subcommand", Some("config.log_channel")),
        Some(Action::Open("config.log_channel".to_string()))
    );
    assert_eq!(parse_action("help.home", None), Some(Action::Home));
    assert_eq!(parse_action("help.back", None), Some(Action::Back));
    assert_eq!(parse_action("help.close", None), Some(Action::Close));
    assert_eq!(
        parse_action(&view::ids::open("config.pearl_channel"), None),
        Some(Action::Open("config.pearl_channel".to_string()))
    );
    assert_eq!(parse_action("help.open:", None), None);
    assert_eq!(parse_action("other", None), None);
}

#[test]
fn navigation_remembers_history_and_home_resets_it() {
    let model = model_all("en");
    let mut session = Session::new(View::Home);

    assert!(session.apply(&model, Action::PickCategory(Category::Moderation)));
    assert_eq!(session.view, View::Category(Category::Moderation));

    assert!(session.apply(&model, Action::Open("ban".to_string())));
    assert_eq!(session.view, View::Command("ban".to_string()));

    assert!(session.apply(&model, Action::Back));
    assert_eq!(session.view, View::Category(Category::Moderation));

    assert!(session.apply(&model, Action::Open("config".to_string())));
    assert!(session.apply(&model, Action::Open("config.log_channel".to_string())));
    assert_eq!(
        session.view,
        View::Command("config.log_channel".to_string())
    );
    assert!(session.apply(&model, Action::Back));
    assert_eq!(session.view, View::Command("config".to_string()));

    assert!(session.apply(&model, Action::Home));
    assert_eq!(session.view, View::Home);
    assert!(!session.apply(&model, Action::Back));
    assert!(!session.apply(&model, Action::Close));

    // Jumping to the page already shown does not grow history.
    let mut same = Session::new(View::Command("ban".to_string()));
    assert!(!same.apply(&model, Action::Open("ban".to_string())));
    assert!(same.apply(&model, Action::Open("kick".to_string())));
    assert!(same.apply(&model, Action::Back));
    assert_eq!(same.view, View::Command("ban".to_string()));
}

#[test]
fn navigation_refuses_hidden_and_missing_targets() {
    let model = model_with(&[("kick", access(true, true))], "en");
    let mut session = Session::new(View::Home);

    assert!(!session.apply(&model, Action::Open("ban".to_string())));
    assert_eq!(session.view, View::Home);

    assert!(!session.apply(&model, Action::PickCategory(Category::Cases)));
    assert_eq!(session.view, View::Home);

    assert!(session.apply(&model, Action::Open("kick".to_string())));
    assert!(session.apply(&model, Action::Back));
    assert_eq!(session.view, View::Home);
}

#[test]
fn usage_is_generated_from_the_command_definition() {
    let en = model_all("en");
    assert_eq!(
        widgets::usage(en.entry("ban").unwrap(), "en"),
        "/ban <user> <reason> <limit> [ephemeral]"
    );
    assert_eq!(
        widgets::usage(en.entry("config").unwrap(), "en"),
        "/config <subcommand>"
    );
    assert_eq!(
        widgets::usage(en.entry("config.log_channel").unwrap(), "en"),
        "/config log-channel <channel> [ephemeral]"
    );

    let pt = model_all("pt-BR");
    assert_eq!(
        widgets::usage(pt.entry("ban").unwrap(), "pt-BR"),
        "/banir <usuário> <motivo> <limite> [efêmero]"
    );
    assert_eq!(
        widgets::usage(pt.entry("config").unwrap(), "pt-BR"),
        "/config <subcomando>"
    );
}

#[test]
fn home_and_category_embeds_and_components_render() {
    let model = model_all("en");
    let session = Session::new(View::Home);
    let embed = serde_json::to_value(widgets::render_embed(&model, &session, "en", false)).unwrap();
    assert_eq!(embed["title"], "Help center");
    let description = embed["description"].as_str().unwrap();
    assert!(description.contains("Moderation"));
    assert!(description.contains("Configuration"));
    assert_eq!(embed["footer"]["text"], "20 visible commands");

    let components = widgets::render_components(&model, &session, "en", false);
    let text = serde_json::to_string(&components).unwrap();
    assert!(text.contains("help.category"));
    assert!(text.contains("help.close"));
    assert!(!text.contains("help.command"));

    let category = Session::new(View::Category(Category::Moderation));
    let category_embed =
        serde_json::to_value(widgets::render_embed(&model, &category, "en", false)).unwrap();
    assert_eq!(category_embed["title"], "Moderation");
    let category_description = category_embed["description"].as_str().unwrap();
    assert!(category_description.contains("/kick"));
    assert!(category_description.contains("/ban"));
    let category_components =
        serde_json::to_string(&widgets::render_components(&model, &category, "en", false)).unwrap();
    assert!(category_components.contains("help.category"));
    assert!(category_components.contains("help.command"));
    assert!(category_components.contains("help.back"));
}

#[test]
fn command_embed_carries_detail_syntax_parameters_and_related_buttons() {
    let model = model_all("en");
    let session = Session::new(View::Command("ban".to_string()));
    let embed = serde_json::to_value(widgets::render_embed(&model, &session, "en", false)).unwrap();
    assert_eq!(embed["title"], "/ban");
    assert!(embed["description"]
        .as_str()
        .unwrap()
        .contains("Bans a member"));
    let fields = embed["fields"].as_array().unwrap();
    assert!(fields.iter().any(|field| field["name"] == "Usage"
        && field["value"] == "`/ban <user> <reason> <limit> [ephemeral]`"));
    assert!(fields.iter().any(|field| field["name"] == "How it works"
        && field["value"].as_str().unwrap().contains("Target checks")));
    assert!(fields
        .iter()
        .any(|field| field["name"] == "Examples"
            && field["value"].as_str().unwrap().contains("/ban")));
    assert!(fields.iter().any(|field| field["name"] == "Parameters"
        && field["value"].as_str().unwrap().contains("**user**")));
    assert!(fields.iter().any(|field| field["name"] == "Your access"
        && field["value"] == "You can view and run this command."));

    let components = widgets::render_components(&model, &session, "en", false);
    let text = serde_json::to_string(&components).unwrap();
    assert!(text.contains("help.open:case"));
    assert!(text.contains("help.back"));
    assert!(text.contains("help.home"));
    assert!(!text.contains("help.subcommand"));

    let config = Session::new(View::Command("config".to_string()));
    let config_embed =
        serde_json::to_value(widgets::render_embed(&model, &config, "en", false)).unwrap();
    let fields = config_embed["fields"].as_array().unwrap();
    assert!(fields.iter().any(|field| field["name"] == "Subcommands"
        && field["value"]
            .as_str()
            .unwrap()
            .contains("/config log-channel")));
    let config_components =
        serde_json::to_string(&widgets::render_components(&model, &config, "en", false)).unwrap();
    assert!(config_components.contains("help.subcommand"));
}

#[test]
fn view_only_pages_report_the_badge_and_localized_text_renders() {
    let model = model_with(&[("kick", access(true, false))], "pt-BR");
    let session = Session::new(View::Command("kick".to_string()));
    let embed =
        serde_json::to_value(widgets::render_embed(&model, &session, "pt-BR", false)).unwrap();
    assert_eq!(embed["title"], "/remover");
    let fields = embed["fields"].as_array().unwrap();
    assert!(fields.iter().any(|field| field["name"] == "Seu acesso"
        && field["value"]
            .as_str()
            .unwrap()
            .contains("Somente visualizar")));
    assert!(embed["description"]
        .as_str()
        .unwrap()
        .contains("Remove um membro"));

    let home = serde_json::to_value(widgets::render_embed(
        &model,
        &Session::new(View::Home),
        "pt-BR",
        false,
    ))
    .unwrap();
    assert_eq!(home["title"], "Central de ajuda");
    assert!(home["description"].as_str().unwrap().contains("Moderação"));
    assert!(!home["description"].as_str().unwrap().contains("Casos"));
}

#[test]
fn locked_pages_disable_every_component_and_mark_the_session_ended() {
    let model = model_all("en");
    let session = Session::new(View::Command("config".to_string()));
    let embed = serde_json::to_value(widgets::render_embed(&model, &session, "en", true)).unwrap();
    assert_eq!(
        embed["footer"]["text"],
        "Session ended. Run `/help` again to reopen it."
    );

    let components = widgets::render_components(&model, &session, "en", true);
    let text = serde_json::to_string(&components).unwrap();
    assert!(!text.contains("\"disabled\":false"), "{text}");
    assert!(text.contains("\"disabled\":true"), "{text}");
}

#[test]
fn unknown_search_notice_is_rendered_on_home() {
    let model = model_all("pt-BR");
    let mut session = Session::new(View::Home);
    session.notice =
        Some(t!("help.ui.not_found", locale = "pt-BR", query = "inexistente").to_string());
    let embed =
        serde_json::to_value(widgets::render_embed(&model, &session, "pt-BR", false)).unwrap();
    let description = embed["description"].as_str().unwrap();
    assert!(description.contains("inexistente"));
    assert!(description.contains("Não encontrei"));
}

#[test]
fn empty_model_renders_without_a_category_menu() {
    let model = model_with(&[], "en");
    let session = Session::new(View::Home);
    let embed = serde_json::to_value(widgets::render_embed(&model, &session, "en", false)).unwrap();
    assert!(embed["description"]
        .as_str()
        .unwrap()
        .contains("No commands are available"));
    let components = widgets::render_components(&model, &session, "en", false);
    let text = serde_json::to_string(&components).unwrap();
    assert!(!text.contains("help.category"));
    assert!(text.contains("help.close"));
}

#[test]
fn command_option_type_is_reachable() {
    let _ = serenity::CommandOptionType::String;
}
