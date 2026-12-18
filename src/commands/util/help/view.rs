//! Pure view model, filtering, search and navigation for `/help`.
//!
//! Everything here is synchronous and free of Discord I/O so the catalog,
//! permission filter, search and transitions can be unit tested.

use poise::serenity_prelude as serenity;

use super::catalog::{self, Category};
use crate::handlers::permission::CommandAccess;
use crate::{handlers::error::BotErr, BotData};

/// Custom ids and value prefixes used by the interactive components.
pub mod ids {
    pub const CATEGORY_MENU: &str = "help.category";
    pub const COMMAND_MENU: &str = "help.command";
    pub const SUBCOMMAND_MENU: &str = "help.subcommand";
    pub const HOME: &str = "help.home";
    pub const BACK: &str = "help.back";
    pub const CLOSE: &str = "help.close";
    pub const OPEN_PREFIX: &str = "help.open:";

    /// Custom id of a button that opens the page at `path`.
    pub fn open(path: &str) -> String {
        format!("{OPEN_PREFIX}{path}")
    }
}

/// Map a Discord locale to the catalog locale used by rust-i18n.
pub fn locale_of(discord_locale: Option<&str>) -> &'static str {
    match discord_locale {
        Some(locale) if locale.to_ascii_lowercase().starts_with("pt") => "pt-BR",
        _ => "en",
    }
}

/// Resolve a translation key, returning `None` when it is missing.
pub fn lookup(key: &str, locale: &str) -> Option<String> {
    let value = t!(key, locale = locale).to_string();
    if value == key || value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// Resolve a key with a fallback when the catalog has no entry.
pub fn lookup_or(key: &str, locale: &str, fallback: &str) -> String {
    lookup(key, locale).unwrap_or_else(|| fallback.to_string())
}

/// One command parameter rendered on the detail page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamView {
    pub name: String,
    pub description: String,
    /// Locale key suffix under `help.type`, e.g. `user` or `boolean`.
    pub kind: &'static str,
    pub required: bool,
}

/// One navigable page in the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Base command path, e.g. `config.log_channel`.
    pub path: String,
    /// Base path of the parent command when this is a subcommand.
    pub parent: Option<String>,
    pub category: Category,
    /// Localized name segments, e.g. ["config", "canal-de-log"].
    pub display_segments: Vec<String>,
    /// Base name segments, e.g. ["config", "log_channel"].
    pub base_segments: Vec<String>,
    /// Localized one-line summary from the command definition.
    pub summary: String,
    pub access: CommandAccess,
    pub params: Vec<ParamView>,
    /// Direct child pages, in catalog order.
    pub subcommands: Vec<String>,
    /// Related pages visible to the member, in metadata order.
    pub related: Vec<String>,
}

impl Entry {
    /// Localized path without a leading slash, e.g. `config canal-de-log`.
    pub fn display_path(&self) -> String {
        self.display_segments.join(" ")
    }

    /// Localized invocation, e.g. `/config canal-de-log`.
    pub fn display_full(&self) -> String {
        format!("/{}", self.display_path())
    }

    /// Last localized segment of this page.
    pub fn display_leaf(&self) -> String {
        self.display_segments
            .last()
            .cloned()
            .unwrap_or_else(|| self.path.clone())
    }

    /// Last base segment of this page.
    pub fn base_leaf(&self) -> String {
        self.base_segments
            .last()
            .cloned()
            .unwrap_or_else(|| self.path.clone())
    }
}

/// All pages visible to one member, in catalog order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub locale: String,
    entries: Vec<Entry>,
}

impl Model {
    /// Find one page by base path.
    pub fn entry(&self, path: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.path == path)
    }

    /// Every visible page (test helper for order assertions).
    #[cfg(test)]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Root commands of a category, without subcommands.
    pub fn root_entries(&self, category: Category) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|entry| entry.parent.is_none() && entry.category == category)
            .collect()
    }

    /// Direct subcommand pages of a command, in catalog order.
    pub fn child_entries(&self, path: &str) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|entry| entry.parent.as_deref() == Some(path))
            .collect()
    }

    /// Categories with at least one visible root command, in display order.
    pub fn categories(&self) -> Vec<Category> {
        Category::ALL
            .into_iter()
            .filter(|category| !self.root_entries(*category).is_empty())
            .collect()
    }

    /// Number of visible top-level commands.
    pub fn command_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.parent.is_none())
            .count()
    }

    /// Suggestions for the autocomplete of `/help comando`.
    pub fn suggestions(&self, partial: &str) -> Vec<Suggestion> {
        let query = query_key(partial);
        let tokens: Vec<String> = query.split(' ').map(str::to_string).collect();

        let mut scored: Vec<(u8, usize, &Entry)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(position, entry)| {
                let rank = suggestion_rank(entry, &query, &tokens)?;
                Some((rank, position, entry))
            })
            .collect();
        scored.sort_by_key(|(rank, position, _)| (*rank, *position));

        scored
            .into_iter()
            .take(25)
            .map(|(_, _, entry)| Suggestion {
                label: entry.display_full(),
                value: entry.path.clone(),
            })
            .collect()
    }

    /// Resolve a submitted search argument to one visible page.
    ///
    /// Full paths (base or localized, with spaces or dots) win over a bare
    /// leaf name; a bare leaf resolves only when it is unambiguous.
    pub fn resolve_search(&self, query: &str) -> Option<&Entry> {
        let query = query_key(query);
        if query.is_empty() {
            return None;
        }

        let full_matches: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| {
                query_key(&entry.base_segments.join(" ")) == query
                    || query_key(&entry.display_segments.join(" ")) == query
            })
            .collect();
        if full_matches.len() == 1 {
            return full_matches.first().copied();
        }
        if !full_matches.is_empty() {
            return None;
        }

        // A single token may name a leaf when only one page uses it.
        if query.contains(' ') {
            return None;
        }
        let leaf_matches: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| {
                normalize(&entry.base_leaf()) == query || normalize(&entry.display_leaf()) == query
            })
            .collect();
        if leaf_matches.len() == 1 {
            leaf_matches.first().copied()
        } else {
            None
        }
    }
}

/// One autocomplete suggestion (localized label, stable base path value).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub label: String,
    pub value: String,
}

fn suggestion_rank(entry: &Entry, query: &str, tokens: &[String]) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }

    let display_full = query_key(&entry.display_segments.join(" "));
    let base_full = query_key(&entry.base_segments.join(" "));

    if display_full.starts_with(query) || base_full.starts_with(query) {
        Some(0)
    } else if display_full.contains(query) || base_full.contains(query) {
        Some(1)
    } else if tokens
        .iter()
        .all(|token| display_full.contains(token) || base_full.contains(token))
    {
        Some(2)
    } else {
        None
    }
}

/// Normalize user text for search: lowercase, no leading slash, accent
/// folding, underscores treated like hyphens.
fn normalize(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('/')
        .to_lowercase()
        .replace('_', "-")
        .chars()
        .map(fold_accent)
        .collect()
}

/// Turn separators (spaces, dots, slashes) into one canonical space.
fn query_key(raw: &str) -> String {
    normalize(raw)
        .split(|c: char| c.is_whitespace() || c == '.' || c == '/')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn fold_accent(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        other => other,
    }
}

fn param_kind(param: &poise::CommandParameter<BotData, BotErr>) -> &'static str {
    let Some(builder) = param.create_as_slash_command_option() else {
        return "unknown";
    };
    let Ok(value) = serde_json::to_value(builder) else {
        return "unknown";
    };
    let Ok(option) = serde_json::from_value::<serenity::CommandOption>(value) else {
        return "unknown";
    };

    match option.kind {
        serenity::CommandOptionType::String => "string",
        serenity::CommandOptionType::Integer => "integer",
        serenity::CommandOptionType::Boolean => "boolean",
        serenity::CommandOptionType::User => "user",
        serenity::CommandOptionType::Channel => "channel",
        serenity::CommandOptionType::Role => "role",
        serenity::CommandOptionType::Mentionable => "mentionable",
        serenity::CommandOptionType::Number => "number",
        serenity::CommandOptionType::Attachment => "attachment",
        _ => "unknown",
    }
}

fn localized_name(key: &str, locale: &str, fallback: &str) -> String {
    lookup_or(key, locale, fallback)
}

/// Build the visible model from the registered commands and one access
/// resolver.
pub fn build_model<F>(
    commands: &[poise::Command<BotData, BotErr>],
    locale: &str,
    access_for: F,
) -> Model
where
    F: Fn(&str) -> CommandAccess,
{
    let mut entries: Vec<Entry> = Vec::new();
    for command in commands {
        push_root(command, locale, &access_for, &mut entries);
    }
    let mut collected = entries;
    resolve_links(&mut collected);
    collected.sort_by_key(|entry| catalog::position(&entry.path).unwrap_or(usize::MAX));

    Model {
        locale: locale.to_string(),
        entries: collected,
    }
}

fn push_root<F>(
    command: &poise::Command<BotData, BotErr>,
    locale: &str,
    access_for: &F,
    out: &mut Vec<Entry>,
) where
    F: Fn(&str) -> CommandAccess,
{
    let root_path = command.name.clone();
    let Some(meta) = catalog::meta(&root_path) else {
        return;
    };
    let access = access_for(&root_path);
    if !access.read {
        return;
    }
    let display = localized_name(&format!("command.{root_path}.name"), locale, &command.name);
    visit(
        command,
        &root_path,
        None,
        meta.category,
        access,
        vec![display],
        vec![command.name.clone()],
        locale,
        out,
    );
}

fn resolve_links(collected: &mut [Entry]) {
    let visible: std::collections::HashSet<String> =
        collected.iter().map(|entry| entry.path.clone()).collect();
    let parents: std::collections::HashMap<String, Option<String>> = collected
        .iter()
        .map(|entry| (entry.path.clone(), entry.parent.clone()))
        .collect();
    for entry in collected {
        let Some(meta) = catalog::meta(&entry.path) else {
            continue;
        };
        let mut children: Vec<String> = parents
            .iter()
            .filter(|(_, parent)| parent.as_deref() == Some(entry.path.as_str()))
            .map(|(path, _)| path.clone())
            .collect();
        children.sort_by_key(|path| catalog::position(path).unwrap_or(usize::MAX));
        entry.subcommands = children;

        entry.related = meta
            .related
            .iter()
            .filter(|path| visible.contains(**path))
            .map(|path| (*path).to_string())
            .collect();
    }
}

fn param_views(
    command: &poise::Command<BotData, BotErr>,
    path: &str,
    locale: &str,
) -> Vec<ParamView> {
    command
        .parameters
        .iter()
        .map(|param| {
            let name_key = format!("command.{path}.{}.name", param.name);
            let description_key = format!("command.{path}.{}.description", param.name);
            ParamView {
                name: localized_name(&name_key, locale, &param.name),
                description: localized_name(
                    &description_key,
                    locale,
                    param.description.as_deref().unwrap_or(""),
                ),
                kind: param_kind(param),
                required: param.required,
            }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn visit(
    command: &poise::Command<BotData, BotErr>,
    path: &str,
    parent: Option<&str>,
    category: Category,
    access: CommandAccess,
    display_segments: Vec<String>,
    base_segments: Vec<String>,
    locale: &str,
    out: &mut Vec<Entry>,
) {
    let summary = localized_name(
        &format!("command.{path}.description"),
        locale,
        command.description.as_deref().unwrap_or(""),
    );
    out.push(Entry {
        path: path.to_string(),
        parent: parent.map(str::to_string),
        category,
        display_segments: display_segments.clone(),
        base_segments: base_segments.clone(),
        summary,
        access,
        params: param_views(command, path, locale),
        subcommands: Vec::new(),
        related: Vec::new(),
    });

    for sub in &command.subcommands {
        let sub_path = format!("{path}.{}", sub.name);
        let Some(meta) = catalog::meta(&sub_path) else {
            continue;
        };
        let mut sub_display = display_segments.clone();
        sub_display.push(localized_name(
            &format!("command.{sub_path}.name"),
            locale,
            &sub.name,
        ));
        let mut sub_base = base_segments.clone();
        sub_base.push(sub.name.clone());
        visit(
            sub,
            &sub_path,
            Some(path),
            meta.category,
            access,
            sub_display,
            sub_base,
            locale,
            out,
        );
    }
}

/// One page currently shown in the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    Home,
    Category(Category),
    Command(String),
}

/// An action decoded from a component interaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Home,
    Back,
    Close,
    Open(String),
    PickCategory(Category),
}

/// Decode a component custom id and optional select value.
pub fn parse_action(custom_id: &str, selected: Option<&str>) -> Option<Action> {
    match custom_id {
        ids::CATEGORY_MENU => selected
            .and_then(Category::from_id)
            .map(Action::PickCategory),
        ids::COMMAND_MENU | ids::SUBCOMMAND_MENU => {
            selected.map(|path| Action::Open(path.to_string()))
        }
        ids::HOME => Some(Action::Home),
        ids::BACK => Some(Action::Back),
        ids::CLOSE => Some(Action::Close),
        other => other
            .strip_prefix(ids::OPEN_PREFIX)
            .filter(|path| !path.is_empty())
            .map(|path| Action::Open(path.to_string())),
    }
}

/// Navigation state of one interactive guide message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub view: View,
    history: Vec<View>,
    /// Friendly message shown at the top of the current page when set.
    pub notice: Option<String>,
}

impl Session {
    pub fn new(view: View) -> Self {
        Self {
            view,
            history: Vec::new(),
            notice: None,
        }
    }

    /// Apply a navigation action. Returns whether the page changed.
    pub fn apply(&mut self, model: &Model, action: Action) -> bool {
        match action {
            Action::Close => false,
            Action::Home => {
                let changed = self.view != View::Home || self.notice.is_some();
                self.history.clear();
                self.view = View::Home;
                self.notice = None;
                changed
            }
            Action::Back => {
                if self.view == View::Home && self.history.is_empty() {
                    return false;
                }
                self.view = self.history.pop().unwrap_or(View::Home);
                self.notice = None;
                true
            }
            Action::PickCategory(category) => {
                if model.categories().contains(&category) {
                    self.navigate(View::Category(category))
                } else {
                    false
                }
            }
            Action::Open(path) => {
                if model.entry(&path).is_some() {
                    self.navigate(View::Command(path))
                } else {
                    false
                }
            }
        }
    }

    fn navigate(&mut self, target: View) -> bool {
        if self.view == target && self.notice.is_none() {
            return false;
        }
        let current = std::mem::replace(&mut self.view, target);
        self.history.push(current);
        self.notice = None;
        true
    }
}
