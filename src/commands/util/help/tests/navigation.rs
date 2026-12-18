use super::super::catalog::{self, Category};
use super::super::session;
use super::super::view::{self, parse_action, Action, Session, View};
use super::{access, model_all, model_with};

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
fn initial_session_applies_direct_lookup_and_unknown_notice() {
    let model = model_all("en");
    let opened = session::initial_session(&model, Some(" ban "), "en");
    assert_eq!(opened.view, View::Command("ban".to_string()));
    assert!(opened.notice.is_none());

    let home = session::initial_session(&model, None, "en");
    assert_eq!(home.view, View::Home);
    assert!(home.notice.is_none());

    let missing = session::initial_session(&model, Some("nope"), "pt-BR");
    assert_eq!(missing.view, View::Home);
    assert!(missing.notice.unwrap().contains("nope"));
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
