#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)

use super::*;

fn lookup_from(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let owned: Vec<(String, String)> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |key: &str| owned.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

#[test]
fn required_values_are_read() {
    let startup = from_lookup(lookup_from(&[("TOKEN", "secret"), ("CLIENT_ID", "42")])).unwrap();

    assert_eq!(startup.token, "secret");
    assert_eq!(startup.app_id.get(), 42);
}

#[test]
fn database_url_falls_back_to_the_default() {
    let startup = from_lookup(lookup_from(&[("TOKEN", "secret"), ("CLIENT_ID", "42")])).unwrap();
    assert_eq!(startup.database_url, DEFAULT_DATABASE_URL);

    let explicit = from_lookup(lookup_from(&[
        ("TOKEN", "secret"),
        ("CLIENT_ID", "42"),
        ("DATABASE_URL", "sqlite::memory:"),
    ]))
    .unwrap();
    assert_eq!(explicit.database_url, "sqlite::memory:");
}

#[test]
fn optional_ids_are_parsed_or_ignored() {
    let startup = from_lookup(lookup_from(&[
        ("TOKEN", "secret"),
        ("CLIENT_ID", "42"),
        ("GUILD_ID", "7"),
        ("DEVELOPER_ID", "not-a-number"),
    ]))
    .unwrap();
    assert_eq!(startup.development_guild.map(|g| g.get()), Some(7));
    assert_eq!(startup.developer_id, None);
}

#[test]
fn missing_optional_ids_stay_none() {
    let startup = from_lookup(lookup_from(&[("TOKEN", "secret"), ("CLIENT_ID", "42")])).unwrap();
    assert!(startup.development_guild.is_none());
    assert!(startup.developer_id.is_none());
}

#[test]
fn optional_id_rejects_garbage() {
    assert_eq!(optional_id(None), None);
    assert_eq!(optional_id(Some("")), None);
    assert_eq!(optional_id(Some("12")), Some(12));
    assert_eq!(optional_id(Some("x")), None);
}

#[test]
fn missing_token_is_an_error_not_a_panic() {
    // #83: boot failures are clean errors, never panics.
    let err = from_lookup(lookup_from(&[("CLIENT_ID", "42")])).unwrap_err();
    assert_eq!(err, "TOKEN is required");
}

#[test]
fn missing_client_id_is_an_error_not_a_panic() {
    let err = from_lookup(lookup_from(&[("TOKEN", "secret")])).unwrap_err();
    assert_eq!(err, "CLIENT_ID is required");
}

#[test]
fn a_non_numeric_client_id_is_an_error() {
    let err = from_lookup(lookup_from(&[
        ("TOKEN", "secret"),
        ("CLIENT_ID", "not-a-number"),
    ]))
    .unwrap_err();
    assert_eq!(err, "CLIENT_ID must be a valid application id");
}

#[test]
fn intents_include_every_required_bit() {
    let intents = gateway_intents();
    // Every bit we depend on must be present; asserting the whole set pins
    // the exact value so toggling any single flag is caught.
    assert_eq!(
        intents.bits(),
        (GatewayIntents::GUILDS
            | GatewayIntents::GUILD_MESSAGES
            | GatewayIntents::GUILD_MESSAGE_REACTIONS
            | GatewayIntents::GUILD_EMOJIS_AND_STICKERS
            | GatewayIntents::DIRECT_MESSAGES
            | GatewayIntents::DIRECT_MESSAGE_REACTIONS)
            .bits()
    );
    assert!(!intents.contains(GatewayIntents::MESSAGE_CONTENT));
    assert!(!intents.contains(GatewayIntents::GUILD_PRESENCES));
}
