#![cfg(test)]
#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
//! Preset repository tests: report claims, embed references, migrations.

use crate::db::domain::{AutoReportPreset, PresetKind};
use crate::db::sqlite::{connect, SqlitePresetRepository};

/// Build the pre-#87 shape: presets with the JSON array column.
async fn create_legacy_report_db(url: &str) -> Result<(), sqlx::Error> {
    use sqlx::sqlite::SqlitePoolOptions;

    let old = SqlitePoolOptions::new()
        .connect(&format!("{url}?mode=rwc"))
        .await?;
    sqlx::query(
        "CREATE TABLE guilds (id TEXT PRIMARY KEY, name TEXT NOT NULL);
         CREATE TABLE auto_report_presets (
             id TEXT PRIMARY KEY, guild_id TEXT NOT NULL, name TEXT NOT NULL,
             kind TEXT NOT NULL DEFAULT 'report', chat_id TEXT NOT NULL,
             log_chat_id TEXT NOT NULL, emoji TEXT NOT NULL, emoji_id TEXT,
             custom_emoji INTEGER NOT NULL DEFAULT 0,
             react_new_messages INTEGER NOT NULL DEFAULT 1,
             already_reported TEXT NOT NULL DEFAULT '[]'
         )",
    )
    .execute(&old)
    .await?;
    sqlx::query(
        "INSERT INTO auto_report_presets
             (id, guild_id, name, chat_id, log_chat_id, emoji, already_reported)
         VALUES ('p1', 'g', 'test', '1', '2', '⭐', '[\"m1\",\"m2\"]')",
    )
    .execute(&old)
    .await?;
    old.close().await;
    Ok(())
}

#[tokio::test]
async fn creating_a_preset_for_an_unknown_guild_creates_the_guild() {
    // Regression: auto_report_presets also references guilds.
    use crate::db::domain::PresetKind;
    use crate::db::repository::PresetRepository;
    use crate::db::sqlite::SqlitePresetRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let presets = SqlitePresetRepository::new(pool.clone());

    presets
        .create(AutoReportPreset {
            id: "p1".into(),
            guild_id: "g-unknown".into(),
            name: "test".into(),
            kind: PresetKind::Report,
            chat_id: "1".into(),
            log_chat_id: "2".into(),
            emoji: "⭐".into(),
            emoji_id: None,
            custom_emoji: false,
            react_new_messages: true,
        })
        .await
        .expect("create must ensure the guild first");

    assert_eq!(presets.list("g-unknown").await.unwrap().len(), 1);
}

#[tokio::test]
async fn report_can_be_reverted() {
    // #36: a reported message must be reportable again after a revert.
    use crate::db::domain::PresetKind;
    use crate::db::repository::PresetRepository;
    use crate::db::sqlite::SqlitePresetRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let presets = SqlitePresetRepository::new(pool);

    presets
        .create(AutoReportPreset {
            id: "p1".into(),
            guild_id: "g".into(),
            name: "test".into(),
            kind: PresetKind::Report,
            chat_id: "1".into(),
            log_chat_id: "2".into(),
            emoji: "⭐".into(),
            emoji_id: None,
            custom_emoji: false,
            react_new_messages: true,
        })
        .await
        .unwrap();

    presets
        .mark_reported("g", "test", "msg-1", "u1")
        .await
        .unwrap();
    assert_eq!(presets.report_counts("g").await.unwrap().len(), 1);

    assert!(presets.unmark_reported("g", "test", "msg-1").await.unwrap());
    assert!(presets.report_counts("g").await.unwrap().is_empty());

    // Reverting twice is not an error, but reports "nothing was reverted".
    assert!(!presets.unmark_reported("g", "test", "msg-1").await.unwrap());
}

#[tokio::test]
async fn reporting_a_message_is_an_atomic_claim() {
    // #87: the first mark wins the report; later ones report nothing new.
    use crate::db::domain::PresetKind;
    use crate::db::repository::PresetRepository;
    use crate::db::sqlite::SqlitePresetRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let presets = SqlitePresetRepository::new(pool);

    presets
        .create(AutoReportPreset {
            id: "p1".into(),
            guild_id: "g".into(),
            name: "test".into(),
            kind: PresetKind::Report,
            chat_id: "1".into(),
            log_chat_id: "2".into(),
            emoji: "⭐".into(),
            emoji_id: None,
            custom_emoji: false,
            react_new_messages: true,
        })
        .await
        .unwrap();

    assert!(presets
        .mark_reported("g", "test", "msg-1", "u1")
        .await
        .unwrap());
    // The second claim for the same message is a no-op.
    assert!(!presets
        .mark_reported("g", "test", "msg-1", "u1")
        .await
        .unwrap());
    // Other messages claim freely, per preset and per guild.
    assert!(presets
        .mark_reported("g", "test", "msg-2", "u2")
        .await
        .unwrap());
    assert_eq!(
        presets.report_counts("g").await.unwrap(),
        vec![("test".into(), 2)]
    );

    // Renaming a preset keeps its report history.
    presets.move_reports("g", "test", "renamed").await.unwrap();
    assert_eq!(
        presets.report_counts("g").await.unwrap(),
        vec![("renamed".into(), 2)]
    );

    // Deleting the preset drops its report history with it.
    presets.clear_reports("g", "renamed").await.unwrap();
    assert!(presets.report_counts("g").await.unwrap().is_empty());
}

#[tokio::test]
async fn presets_can_be_deleted_and_report_flags_round_trip() {
    use crate::db::domain::PresetKind;
    use crate::db::repository::PresetRepository;
    use crate::db::sqlite::SqlitePresetRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let presets = SqlitePresetRepository::new(pool);

    presets
        .create(AutoReportPreset {
            id: "p1".into(),
            guild_id: "g".into(),
            name: "test".into(),
            kind: PresetKind::Report,
            chat_id: "1".into(),
            log_chat_id: "2".into(),
            emoji: "⭐".into(),
            emoji_id: Some("999".into()),
            custom_emoji: true,
            react_new_messages: true,
        })
        .await
        .unwrap();

    // The boolean/integer columns survive the round trip.
    let stored = &presets.list("g").await.unwrap()[0];
    assert!(stored.custom_emoji);
    assert!(stored.react_new_messages);
    assert_eq!(stored.emoji_id.as_deref(), Some("999"));

    // Reporting the same message twice claims once (#87).
    assert!(presets
        .mark_reported("g", "test", "m1", "u1")
        .await
        .unwrap());
    assert!(!presets
        .mark_reported("g", "test", "m1", "u1")
        .await
        .unwrap());
    assert_eq!(presets.report_counts("g").await.unwrap().len(), 1);

    presets.delete("g", "test").await.unwrap();
    assert!(presets.list("g").await.unwrap().is_empty());
}

#[tokio::test]
async fn connects_to_a_database_created_before_the_reported_table() {
    // #87: the reported ids used to live in a JSON array column; the
    // migration backfills them into reported_messages and drops the column.
    use crate::db::repository::PresetRepository;
    use crate::db::sqlite::SqlitePresetRepository;

    let path = std::env::temp_dir().join(format!(
        "miyritsu-reports-migrate-{}-{}.db",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let url = format!("sqlite://{}", path.display());

    create_legacy_report_db(&url).await.expect("legacy db");

    let pool = connect(&url).await.expect("migrated db");
    let presets = SqlitePresetRepository::new(pool);

    // The ids moved to the new table, one row each.
    assert_eq!(
        presets.report_counts("g").await.unwrap(),
        vec![("test".into(), 2)]
    );
    assert!(presets.mark_reported("g", "test", "m1", "u1").await.is_ok());
    // m1 was backfilled: claiming it again is a no-op.
    assert!(!presets
        .mark_reported("g", "test", "m1", "u1")
        .await
        .unwrap());

    // The preset itself survived, without the legacy column.
    let stored = &presets.list("g").await.unwrap()[0];
    assert_eq!(stored.name, "test");

    let _ = std::fs::remove_file(&path);
}

fn preset(kind: PresetKind) -> AutoReportPreset {
    AutoReportPreset {
        id: "p1".into(),
        guild_id: "g".into(),
        name: "test".into(),
        kind,
        chat_id: "1".into(),
        log_chat_id: "2".into(),
        emoji: "⭐".into(),
        emoji_id: None,
        custom_emoji: false,
        react_new_messages: true,
    }
}

#[tokio::test]
async fn one_message_can_be_reported_once_per_person() {
    // #94: the dedupe key is (message, reporter) - person A reporting
    // again is a no-op, person B reports freely, and the counter grows
    // with each distinct reporter.
    use crate::db::domain::PresetKind;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let presets = SqlitePresetRepository::new(pool);

    presets.create(preset(PresetKind::Report)).await.unwrap();

    use crate::db::repository::PresetRepository;

    // A reports first; their second attempt is ignored.
    assert!(presets.mark_reported("g", "test", "m1", "A").await.unwrap());
    assert!(!presets.mark_reported("g", "test", "m1", "A").await.unwrap());

    // B reports the same message freely, and so does C.
    assert!(presets.mark_reported("g", "test", "m1", "B").await.unwrap());
    assert!(presets.mark_reported("g", "test", "m1", "C").await.unwrap());
    assert_eq!(presets.reporter_count("g", "test", "m1").await.unwrap(), 3);

    // The failed-delivery compensation frees exactly one reporter's claim.
    assert!(presets
        .unmark_own_report("g", "test", "m1", "C")
        .await
        .unwrap());
    assert_eq!(presets.reporter_count("g", "test", "m1").await.unwrap(), 2);
    assert!(!presets
        .unmark_own_report("g", "test", "m1", "C")
        .await
        .unwrap());
    // C can claim again after their own unmark.
    assert!(presets.mark_reported("g", "test", "m1", "C").await.unwrap());

    // The staff revert clears every claim of the message at once.
    assert!(presets.unmark_reported("g", "test", "m1").await.unwrap());
    assert_eq!(presets.reporter_count("g", "test", "m1").await.unwrap(), 0);
}

#[tokio::test]
async fn the_report_embed_reference_is_stored_and_moved() {
    // #94: the log embed is posted once and edited in place; the reference
    // survives a rename and dies with the preset.
    use crate::db::domain::PresetKind;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let presets = SqlitePresetRepository::new(pool);

    presets.create(preset(PresetKind::Report)).await.unwrap();

    assert_eq!(presets.report_log("g", "test", "m1").await.unwrap(), None);

    presets
        .set_report_log("g", "test", "m1", "2", "5000")
        .await
        .unwrap();
    assert_eq!(
        presets.report_log("g", "test", "m1").await.unwrap(),
        Some(("2".into(), "5000".into()))
    );

    use crate::db::repository::PresetRepository;

    // A rename carries the embed reference along.
    presets.move_reports("g", "test", "renamed").await.unwrap();
    assert_eq!(
        presets.report_log("g", "renamed", "m1").await.unwrap(),
        Some(("2".into(), "5000".into()))
    );

    presets.clear_reports("g", "renamed").await.unwrap();
    assert_eq!(
        presets.report_log("g", "renamed", "m1").await.unwrap(),
        None
    );
}
