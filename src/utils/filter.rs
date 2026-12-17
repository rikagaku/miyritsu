use poise::serenity_prelude as serenity;
use regex::Regex;

use crate::handlers::error::{BotErr, BotError, ErrorKind, ErrorOrigin};

use super::{values::structs::ExtractedEmoji, verify};

/// Compile a static regex literal without a panic path (#83).
///
/// The patterns in this module are literals validated by tests — a
/// malformed literal can never come from runtime data — so instead of
/// panicking, an invalid literal degrades to a regex that matches nothing.
pub fn static_regex(pattern: &str) -> Regex {
    match Regex::new(pattern) {
        Ok(regex) => regex,
        // The fallback is a literal too; it is pinned by
        // `the_never_matching_fallback_is_valid_and_matches_nothing`.
        Err(_) => Regex::new(NEVER_MATCHING_PATTERN)
            .expect("NEVER_MATCHING_PATTERN is a valid regex; its validity is pinned by a test"),
    }
}

/// A regex pattern that is syntactically valid and matches nothing.
///
/// `[^\\s\\S]` is the complement of every character (whitespace or not),
/// so it can never match — matching would require consuming a character.
/// Used only as the degraded fallback of [`static_regex`]; its validity is
/// pinned by a dedicated test so the single `expect` above can never trip.
const NEVER_MATCHING_PATTERN: &str = r"[^\s\S]";

/// Extract an emoji
///
/// It will return an struct that will separate
/// the name from a possible id (if it's a custom emoji)
/// and will remove the characters that Discord uses to
/// identify an emoji (`<,:,>`)
///
/// # Example
///
/// ```
/// let emoji = "<:emoji:123456789>".to_string();
/// let extracted_emoji = custom_emoji(&emoji).expect("a valid emoji");
/// ```
#[allow(dead_code)]
pub fn extract_emoji(emoji: &str) -> Result<ExtractedEmoji, BotErr> {
    let re = static_regex(r"<:(\w+):(\d+)>|:(\w+):");

    let emoji_kind = verify::get_emoji_format(emoji);

    if let Some(captures) = re.captures(emoji) {
        dbg!(re.captures(emoji));

        if let (Some(name), Some(id)) = (captures.get(1), captures.get(2)) {
            return Ok(ExtractedEmoji {
                is_custom: true,
                kind: emoji_kind,
                name: name.as_str().to_string(),
                id: Some(id.as_str().to_string()),
            });
        } else if let Some(name) = captures.get(3) {
            return Ok(ExtractedEmoji {
                is_custom: false,
                kind: emoji_kind,
                name: name.as_str().to_string(),
                id: None,
            });
        }
    }

    Err(BotError::new(
        t!("syntax.emoji.is_not").to_string(),
        ErrorKind::InvalidValue,
        ErrorOrigin::User,
    ))
}

/// Split a raw emoji string into the stored preset representation:
/// `(emoji, emoji_id, is_custom)`.
///
/// Custom emojis look like `<:name:123>`; unicode emojis are kept as-is.
pub fn split_emoji(raw: &str) -> (String, Option<String>, bool) {
    let custom = static_regex(r"<a?:(\w+):(\d+)>");

    if let Some(captures) = custom.captures(raw) {
        let id = captures.get(2).map(|m| m.as_str().to_string());
        return (raw.to_string(), id, true);
    }

    (raw.to_string(), None, false)
}

/// Turn a stored preset emoji back into a Discord reaction.
///
/// The shared reaction primitive of autoreport and autoemote (#77/#78):
/// both kinds of preset only differ in what reacting leads to, so the
/// construction lives here, used by the commands and the event router.
pub fn reaction_type(
    emoji: &str,
    emoji_id: Option<&str>,
    custom: bool,
) -> Option<serenity::all::ReactionType> {
    use serenity::all::ReactionType;

    if custom {
        let id = emoji_id?.parse().ok()?;
        // A custom emoji needs its name; fall back to a placeholder if absent.
        return Some(ReactionType::Custom {
            animated: false,
            id,
            name: Some(emoji.to_string()),
        });
    }

    Some(ReactionType::Unicode(emoji.to_string()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;
    use ::serenity::all::ReactionType;

    #[test]
    fn unicode_emoji_becomes_unicode_reaction() {
        let reaction = reaction_type("⭐", None, false).unwrap();
        assert!(matches!(reaction, ReactionType::Unicode(ref e) if e == "⭐"));
    }

    #[test]
    fn custom_emoji_requires_an_id() {
        assert!(reaction_type("name", None, true).is_none());
        let reaction = reaction_type("name", Some("123"), true).unwrap();
        match reaction {
            ReactionType::Custom { id, .. } => assert_eq!(id.get(), 123),
            _ => panic!("expected a custom reaction"),
        }
    }

    #[test]
    fn extract_emoji_reads_custom_and_short_forms() {
        let custom = extract_emoji("<:name:123>").unwrap();
        assert!(custom.is_custom);
        assert_eq!(custom.name, "name");
        assert_eq!(custom.id.as_deref(), Some("123"));

        let short = extract_emoji(":name:").unwrap();
        assert!(!short.is_custom);
        assert_eq!(short.name, "name");

        assert!(extract_emoji("no emoji here").is_err());
    }

    #[test]
    fn the_never_matching_fallback_is_valid_and_matches_nothing() {
        // The single `expect` in `static_regex` sits on this constant; its
        // validity is pinned here so it can never trip (#83).
        let regex = Regex::new(NEVER_MATCHING_PATTERN).unwrap();
        assert!(!regex.is_match("anything"));
        assert!(!regex.is_match(""));
        assert!(!regex.is_match("⭐<:emoji:123456789>"));
    }

    #[test]
    fn static_regex_compiles_valid_literals() {
        let regex = static_regex(r"<:(\w+):(\d+)>");
        assert!(regex.is_match("<:emoji:123456789>"));
        assert!(!regex.is_match("no emoji here"));
    }

    #[test]
    fn a_malformed_literal_degrades_to_never_matching_instead_of_panicking() {
        // #83: an invalid pattern would panic with Regex::new().unwrap();
        // it must degrade instead.
        let regex = static_regex(r"<:(\w+:[invalid");
        assert!(!regex.is_match("anything at all"));
        assert!(!regex.is_match(""));
    }
}
