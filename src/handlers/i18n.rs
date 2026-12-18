use crate::{utils::values::enums, BotData};
use strum::IntoEnumIterator;

// Implement internationalization
type Commands = Vec<poise::Command<BotData, crate::handlers::error::BotErr>>;

/// Discord's rule for command/option names: 1-32 chars, no spaces.
fn is_valid_localized_name(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 32
        && value
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// Resolve a translation key, returning `None` when it is missing.
///
/// `t!` yields the key itself when a translation is absent, which must
/// never be sent to Discord (it fails name validation).
fn lookup(key: &str, locale: &str) -> Option<String> {
    let value = t!(key, locale = locale).to_string();
    if value == key || value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// Applies localization to poise commands.
pub struct I18nHandler;
impl I18nHandler {
    /// Fill name/description localizations from `locales/`.
    ///
    /// Entries that are missing or would be rejected by Discord (invalid
    /// characters or length) are skipped, leaving the default in place.
    pub fn internationalize_slash(commands: Commands) -> Commands {
        let mut new_commands = vec![];

        for mut command in commands {
            let top_level = command.name.clone();
            Self::localize(&mut command, &top_level);

            // Subcommands use their own prefix: `command.<parent>.<sub>.name`.
            for sub in command.subcommands.iter_mut() {
                let prefix = format!("{}.{}", command.name, sub.name);
                Self::localize(sub, &prefix);
            }

            new_commands.push(command);
        }

        new_commands
    }

    /// Apply name/description/parameter localizations for one command level.
    fn localize(
        command: &mut poise::Command<BotData, crate::handlers::error::BotErr>,
        key_prefix: &str,
    ) {
        for locale in enums::SupportedLocales::iter() {
            let locale = locale.to_string();
            localize_command(command, key_prefix, &locale);

            for param in command.parameters.iter_mut() {
                localize_param(param, key_prefix, &locale);
            }
        }
    }
}

/// Localize a command's own name and description.
fn localize_command(
    command: &mut poise::Command<BotData, crate::handlers::error::BotErr>,
    key_prefix: &str,
    locale: &str,
) {
    if let Some(name) = valid_name(&format!("command.{key_prefix}.name"), locale) {
        command.name_localizations.insert(locale.to_string(), name);
    }

    if let Some(description) = lookup(&format!("command.{key_prefix}.description"), locale) {
        command
            .description_localizations
            .insert(locale.to_string(), description);
    }
}

/// Localize a single parameter's name and description.
fn localize_param(
    param: &mut poise::CommandParameter<BotData, crate::handlers::error::BotErr>,
    key_prefix: &str,
    locale: &str,
) {
    let param_key = format!("command.{key_prefix}.{}", param.name);

    if let Some(name) = valid_name(&format!("{param_key}.name"), locale) {
        param.name_localizations.insert(locale.to_string(), name);
    }

    if let Some(description) = lookup(&format!("{param_key}.description"), locale) {
        param
            .description_localizations
            .insert(locale.to_string(), description);
    }
}

/// Resolve a key only when the result is a valid Discord name.
fn valid_name(key: &str, locale: &str) -> Option<String> {
    lookup(key, locale).filter(|name| is_valid_localized_name(name))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;

    fn commands() -> Commands {
        crate::commands::get_commands()
    }

    #[test]
    fn locale_files_are_loaded() {
        let locales = rust_i18n::available_locales!();
        assert!(locales.contains(&"en"));
        assert!(locales.contains(&"pt-BR"));
    }

    #[test]
    fn every_localized_name_is_discord_valid() {
        for command in I18nHandler::internationalize_slash(commands()) {
            for (locale, name) in &command.name_localizations {
                assert!(
                    is_valid_localized_name(name),
                    "invalid localized name for `{}` [{}]: {:?}",
                    command.name,
                    locale,
                    name
                );
            }
            for sub in &command.subcommands {
                for (locale, name) in &sub.name_localizations {
                    assert!(
                        is_valid_localized_name(name),
                        "invalid localized subcommand name for `{}.{}` [{}]: {:?}",
                        command.name,
                        sub.name,
                        locale,
                        name
                    );
                }
            }
        }
    }

    #[test]
    fn placeholders_interpolate() {
        // rust-i18n only substitutes `%{name}`; a plain `{name}` is emitted
        // verbatim. This guards against regressing to brace-only placeholders.
        let rendered = t!("reply.punishment.success", case = 7, action = "warn").to_string();
        assert!(rendered.contains("7"), "{rendered}");
        assert!(rendered.contains("warn"), "{rendered}");
        assert!(!rendered.contains('%'), "{rendered}");
        assert!(!rendered.contains("{case}"), "{rendered}");
    }

    #[test]
    fn translations_actually_resolve() {
        assert_eq!(
            lookup("command.kick.name", "pt-BR").as_deref(),
            Some("remover")
        );
        // A missing key must not resolve to itself.
        assert_eq!(lookup("command.does_not_exist.name", "en"), None);
    }

    #[test]
    fn both_locales_define_the_same_key_set() {
        // The standard requires both locales to ship complete and updated
        // together: no string may land in only one catalog. Every key that
        // exists must resolve in both locales.
        let mut keys = std::collections::BTreeSet::new();
        for file in [
            "locales/command.yml",
            "locales/error.yml",
            "locales/help.yml",
            "locales/log.yml",
        ] {
            for line in std::fs::read_to_string(file).unwrap().lines() {
                let line = line.trim_end();
                if line.starts_with('#') {
                    continue;
                }
                // Top-level `key:` lines carry the full translation key.
                if let Some(key) = line.strip_suffix(':') {
                    if !line.starts_with(' ') && key.contains('.') {
                        keys.insert(key.to_string());
                    }
                }
            }
        }

        assert!(!keys.is_empty(), "no translation keys were parsed");

        for key in keys {
            assert!(
                lookup(&key, "en").is_some(),
                "missing en translation for `{key}`"
            );
            assert!(
                lookup(&key, "pt-BR").is_some(),
                "missing pt-BR translation for `{key}`"
            );
        }
    }

    #[test]
    fn invalid_names_are_rejected() {
        assert!(is_valid_localized_name("kick"));
        assert!(is_valid_localized_name("ação"));
        assert!(!is_valid_localized_name("command.kick.name"));
        assert!(!is_valid_localized_name("with space"));
        assert!(!is_valid_localized_name(&"a".repeat(33)));
        assert!(!is_valid_localized_name(""));
    }
}
