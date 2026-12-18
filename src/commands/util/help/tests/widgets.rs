use super::super::catalog::Category;
use super::super::view::{Session, View};
use super::super::widgets;
use super::{access, model_all, model_with};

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
fn page_returns_embed_and_components_together() {
    let model = model_all("en");
    let session = Session::new(View::Home);
    let (embed, components) = widgets::page(&model, &session, "en", false);
    let embed_json = serde_json::to_value(embed).unwrap();
    assert_eq!(embed_json["title"], "Help center");
    assert!(!components.is_empty());
    let locked = widgets::page(&model, &session, "en", true);
    let locked_components = serde_json::to_string(&locked.1).unwrap();
    assert!(locked_components.contains("\"disabled\":true"));
}

#[test]
fn unknown_command_view_renders_empty_fallback() {
    let model = model_all("en");
    let session = Session::new(View::Command("does-not-exist".to_string()));
    let embed = serde_json::to_value(widgets::render_embed(&model, &session, "en", false)).unwrap();
    assert_eq!(embed["title"], "Help center");
    assert!(embed["description"]
        .as_str()
        .unwrap()
        .contains("No commands are available"));
}
