use std::collections::BTreeSet;

use super::super::catalog::{self, Category};
use super::super::view::lookup;
use super::{command_tree_paths, for_each_command, Command};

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
            check_required_fields(meta.path, locale);
            check_optional_notes(meta.path, locale);
        }
    }
}

fn check_required_fields(path: &str, locale: &str) {
    for field in ["detail", "how", "examples"] {
        let key = format!("help.commands.{path}.{field}");
        let value =
            lookup(&key, locale).unwrap_or_else(|| panic!("missing translation {key} [{locale}]"));
        let limit = if field == "detail" { 4096 } else { 1024 };
        assert!(
            value.chars().count() <= limit,
            "{key} [{locale}] exceeds the Discord embed limit of {limit}"
        );
    }
}

fn check_optional_notes(path: &str, locale: &str) {
    let key = format!("help.commands.{path}.notes");
    if let Some(notes) = lookup(&key, locale) {
        assert!(
            notes.chars().count() <= 1024,
            "{key} [{locale}] exceeds the Discord embed field limit"
        );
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

const UI_KEYS: [&str; 38] = [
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

#[test]
fn every_ui_string_and_parameter_type_exists_in_both_locales() {
    for locale in ["en", "pt-BR"] {
        for key in UI_KEYS {
            assert!(
                lookup(key, locale).is_some(),
                "missing translation {key} [{locale}]"
            );
        }
    }
}

fn translation_keys(path: &str, command: &Command) -> Vec<String> {
    let mut keys = vec![
        format!("command.{path}.name"),
        format!("command.{path}.description"),
    ];
    for param in &command.parameters {
        keys.push(format!("command.{path}.{}.name", param.name));
        keys.push(format!("command.{path}.{}.description", param.name));
    }
    keys
}

fn missing_translations(keys: &[String]) -> Vec<String> {
    let mut missing = Vec::new();
    for locale in ["en", "pt-BR"] {
        for key in keys {
            if lookup(key, locale).is_none() {
                missing.push(format!("{key} [{locale}]"));
            }
        }
    }
    missing
}

#[test]
fn every_command_name_description_and_parameter_is_localized() {
    let mut missing = Vec::new();
    for_each_command(|path, command| {
        let keys = translation_keys(path, command);
        missing.extend(missing_translations(&keys));
    });
    assert!(
        missing.is_empty(),
        "missing translations:\n{}",
        missing.join("\n")
    );
}
