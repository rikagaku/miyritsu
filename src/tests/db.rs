#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
#![cfg(test)]
//! Integration tests for the SQLite repositories.
//!
//! Each test opens an in-memory database, so they are isolated from
//! each other and never touch a real file.

use chrono::Utc;

use crate::db::domain::{NewPunishment, PunishmentType};
use crate::db::repository::PunishmentRepository;
use crate::db::sqlite::{connect, SqlitePunishmentRepository};

async fn repository() -> SqlitePunishmentRepository {
    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    SqlitePunishmentRepository::new(pool)
}

fn new_case(user: &str, moderator: &str, guild: &str) -> NewPunishment {
    NewPunishment {
        guild_id: guild.to_string(),
        user_id: user.to_string(),
        moderator_id: moderator.to_string(),
        kind: PunishmentType::Warn,
        reason: "test".to_string(),
        created_at: Utc::now(),
        expires_at: Utc::now(),
    }
}

#[tokio::test]
async fn case_numbers_are_sequential_per_guild() {
    let repo = repository().await;

    let first = repo.add(new_case("u1", "m1", "g1")).await.unwrap();
    let second = repo.add(new_case("u1", "m1", "g1")).await.unwrap();
    let other_guild = repo.add(new_case("u1", "m1", "g2")).await.unwrap();

    assert_eq!(first.case, 1);
    assert_eq!(second.case, 2);
    assert_eq!(other_guild.case, 1);
}

#[tokio::test]
async fn multiple_punishments_per_user_and_guild_coexist() {
    // Regression test for the schema bug where a single case per
    // user/moderator/guild was the only thing allowed.
    let repo = repository().await;

    repo.add(new_case("u1", "m1", "g1")).await.unwrap();
    repo.add(new_case("u1", "m1", "g1")).await.unwrap();
    repo.add(new_case("u1", "m1", "g1")).await.unwrap();

    let cases = repo.list_by_user("g1", "u1").await.unwrap();
    assert_eq!(cases.len(), 3);
}

#[tokio::test]
async fn undo_and_edit_reason_work() {
    let repo = repository().await;
    let case = repo.add(new_case("u1", "m1", "g1")).await.unwrap();

    repo.undo("g1", case.case).await.unwrap();
    repo.edit_reason("g1", case.case, "updated").await.unwrap();

    let stored = repo.find("g1", case.case).await.unwrap().unwrap();
    assert!(stored.undone);
    assert_eq!(stored.reason, "updated");
}

#[tokio::test]
async fn ensuring_permissions_for_an_unknown_guild_creates_the_guild() {
    // Regression: command_permissions has an FK to guilds, so boot sync
    // failed with "FOREIGN KEY constraint failed" for guilds that had not
    // been registered yet.
    use crate::db::repository::CommandPermissionRepository;
    use crate::db::sqlite::SqliteCommandPermissionRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let permissions = SqliteCommandPermissionRepository::new(pool.clone());

    permissions
        .ensure("g-unknown", &["kick", "ban"])
        .await
        .expect("ensure must create the guild first");

    let entries = permissions.list("g-unknown").await.unwrap();
    assert_eq!(entries.len(), 2);
}

#[tokio::test]
async fn creating_a_preset_for_an_unknown_guild_creates_the_guild() {
    // Regression: auto_report_presets also references guilds.
    use crate::db::domain::{AutoReportPreset, PresetKind};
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
    use crate::db::domain::{AutoReportPreset, PresetKind};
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

    presets.mark_reported("g", "test", "msg-1").await.unwrap();
    assert_eq!(presets.report_counts("g").await.unwrap().len(), 1);

    assert!(presets.unmark_reported("g", "test", "msg-1").await.unwrap());
    assert!(presets.report_counts("g").await.unwrap().is_empty());

    // Reverting twice is not an error, but reports "nothing was reverted".
    assert!(!presets.unmark_reported("g", "test", "msg-1").await.unwrap());
}

#[tokio::test]
async fn reporting_a_message_is_an_atomic_claim() {
    // #87: the first mark wins the report; later ones report nothing new.
    use crate::db::domain::{AutoReportPreset, PresetKind};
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

    assert!(presets.mark_reported("g", "test", "msg-1").await.unwrap());
    // The second claim for the same message is a no-op.
    assert!(!presets.mark_reported("g", "test", "msg-1").await.unwrap());
    // Other messages claim freely, per preset and per guild.
    assert!(presets.mark_reported("g", "test", "msg-2").await.unwrap());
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
async fn permissions_can_be_read_and_updated() {
    use crate::db::repository::CommandPermissionRepository;
    use crate::db::sqlite::SqliteCommandPermissionRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let permissions = SqliteCommandPermissionRepository::new(pool);

    permissions.ensure("g", &["kick"]).await.unwrap();

    let stored = permissions.get("g", "kick").await.unwrap().unwrap();
    assert_eq!(stored.allowed, "private");

    permissions
        .set_allowed("g", "kick", "public")
        .await
        .unwrap();
    assert_eq!(
        permissions.get("g", "kick").await.unwrap().unwrap().allowed,
        "public"
    );

    // Unknown commands are absent.
    assert_eq!(permissions.get("g", "missing").await.unwrap(), None);
}

#[tokio::test]
async fn min_viewer_can_be_read_and_updated() {
    use crate::db::repository::CommandPermissionRepository;
    use crate::db::sqlite::SqliteCommandPermissionRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let permissions = SqliteCommandPermissionRepository::new(pool);

    permissions.ensure("g", &["kick"]).await.unwrap();

    // Defaults: both dimensions start private.
    let stored = permissions.get("g", "kick").await.unwrap().unwrap();
    assert_eq!(stored.allowed, "private");
    assert_eq!(stored.min_viewer, "private");

    // The two dimensions update independently.
    permissions
        .set_allowed("g", "kick", "public")
        .await
        .unwrap();
    permissions
        .set_min_viewer("g", "kick", "999,888")
        .await
        .unwrap();

    let stored = permissions.get("g", "kick").await.unwrap().unwrap();
    assert_eq!(stored.allowed, "public");
    assert_eq!(stored.min_viewer, "999,888");
}

#[tokio::test]
async fn presets_can_be_deleted_and_report_flags_round_trip() {
    use crate::db::domain::{AutoReportPreset, PresetKind};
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
    assert!(presets.mark_reported("g", "test", "m1").await.unwrap());
    assert!(!presets.mark_reported("g", "test", "m1").await.unwrap());
    assert_eq!(presets.report_counts("g").await.unwrap().len(), 1);

    presets.delete("g", "test").await.unwrap();
    assert!(presets.list("g").await.unwrap().is_empty());
}

#[tokio::test]
async fn connects_to_a_database_created_before_the_reported_table() {
    // #87: the reported ids used to live in a JSON array column; the
    // migration backfills them into reported_messages and drops the column.
    use crate::db::domain::PresetKind;
    use crate::db::repository::PresetRepository;
    use crate::db::sqlite::SqlitePresetRepository;
    use sqlx::sqlite::SqlitePoolOptions;

    let path = std::env::temp_dir().join(format!(
        "miyritsu-reports-migrate-{}-{}.db",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let url = format!("sqlite://{}", path.display());

    // Create the pre-#87 shape: presets with the JSON array column.
    {
        let old = SqlitePoolOptions::new()
            .connect(&format!("{url}?mode=rwc"))
            .await
            .expect("legacy db");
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
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO auto_report_presets
                 (id, guild_id, name, chat_id, log_chat_id, emoji, already_reported)
             VALUES ('p1', 'g', 'test', '1', '2', '⭐', '[\"m1\",\"m2\"]')",
        )
        .execute(&old)
        .await
        .unwrap();
        old.close().await;
    }

    let pool = connect(&url).await.expect("migrated db");
    let presets = SqlitePresetRepository::new(pool);

    // The ids moved to the new table, one row each.
    assert_eq!(
        presets.report_counts("g").await.unwrap(),
        vec![("test".into(), 2)]
    );
    assert!(presets.mark_reported("g", "test", "m1").await.is_ok());
    // m1 was backfilled: claiming it again is a no-op.
    assert!(!presets.mark_reported("g", "test", "m1").await.unwrap());

    // The preset itself survived, without the legacy column.
    let stored = &presets.list("g").await.unwrap()[0];
    assert_eq!(stored.name, "test");
    assert_eq!(stored.kind, PresetKind::Report);

    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn guild_list_returns_every_case() {
    let repo = repository().await;
    repo.add(new_case("u1", "m1", "g1")).await.unwrap();
    repo.add(new_case("u2", "m1", "g1")).await.unwrap();
    repo.add(new_case("u1", "m1", "g2")).await.unwrap();

    let cases = repo.list_by_guild("g1").await.unwrap();
    assert_eq!(cases.len(), 2);
    assert!(repo.list_by_guild("empty").await.unwrap().is_empty());
}

#[tokio::test]
async fn users_are_upserted_and_found() {
    use crate::db::repository::UserRepository;
    use crate::db::sqlite::SqliteUserRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let users = SqliteUserRepository::new(pool);

    assert_eq!(users.find("u1").await.unwrap(), None);

    let stored = users.upsert("u1", true).await.unwrap();
    assert_eq!(stored.id, "u1");
    assert!(stored.is_moderator);

    let found = users.find("u1").await.unwrap().unwrap();
    assert!(found.is_moderator);

    // Upsert flips the flag in place.
    users.upsert("u1", false).await.unwrap();
    assert!(!users.find("u1").await.unwrap().unwrap().is_moderator);

    // Unknown ids are still absent.
    assert_eq!(users.find("missing").await.unwrap(), None);
}

#[tokio::test]
async fn guild_log_channel_is_stored_and_cleared() {
    use crate::db::repository::GuildRepository;
    use crate::db::sqlite::SqliteGuildRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let guilds = SqliteGuildRepository::new(pool);

    guilds.upsert("g1", "Guild").await.unwrap();
    let guild = guilds.find("g1").await.unwrap().unwrap();
    assert_eq!(guild.log_channel_id, None);

    guilds.set_log_channel("g1", Some("900")).await.unwrap();
    let guild = guilds.find("g1").await.unwrap().unwrap();
    assert_eq!(guild.log_channel_id.as_deref(), Some("900"));

    guilds.set_log_channel("g1", None).await.unwrap();
    let guild = guilds.find("g1").await.unwrap().unwrap();
    assert_eq!(guild.log_channel_id, None);
}

#[tokio::test]
async fn guild_pearl_channel_is_stored_and_cleared() {
    // #76: /config pearl_channel persists the community's meme channel.
    use crate::db::repository::GuildRepository;
    use crate::db::sqlite::SqliteGuildRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let guilds = SqliteGuildRepository::new(pool);

    guilds.upsert("g1", "Guild").await.unwrap();
    let guild = guilds.find("g1").await.unwrap().unwrap();
    assert_eq!(guild.pearl_channel_id, None);

    guilds.set_pearl_channel("g1", Some("555")).await.unwrap();
    let guild = guilds.find("g1").await.unwrap().unwrap();
    assert_eq!(guild.pearl_channel_id.as_deref(), Some("555"));

    // The log channel is untouched by the pearl change.
    assert_eq!(guild.log_channel_id, None);

    guilds.set_pearl_channel("g1", None).await.unwrap();
    let guild = guilds.find("g1").await.unwrap().unwrap();
    assert_eq!(guild.pearl_channel_id, None);
}

#[tokio::test]
async fn setting_a_pearl_channel_creates_an_unknown_guild() {
    // The command may run before the guild was registered at boot.
    use crate::db::repository::GuildRepository;
    use crate::db::sqlite::SqliteGuildRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let guilds = SqliteGuildRepository::new(pool);

    guilds
        .set_pearl_channel("g-new", Some("555"))
        .await
        .expect("set_pearl_channel must ensure the guild first");

    let guild = guilds.find("g-new").await.unwrap().unwrap();
    assert_eq!(guild.pearl_channel_id.as_deref(), Some("555"));
}

#[tokio::test]
async fn setting_a_log_channel_creates_an_unknown_guild() {
    // The command may run before the guild was registered at boot.
    use crate::db::repository::GuildRepository;
    use crate::db::sqlite::SqliteGuildRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let guilds = SqliteGuildRepository::new(pool);

    guilds
        .set_log_channel("g-new", Some("900"))
        .await
        .expect("set_log_channel must ensure the guild first");

    let guild = guilds.find("g-new").await.unwrap().unwrap();
    assert_eq!(guild.log_channel_id.as_deref(), Some("900"));
}

#[tokio::test]
async fn feedback_is_stored_with_and_without_a_guild() {
    use crate::db::domain::NewFeedback;
    use crate::db::repository::FeedbackRepository;
    use crate::db::sqlite::SqliteFeedbackRepository;

    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    let feedback = SqliteFeedbackRepository::new(pool);

    // Distinct timestamps so "newest first" is deterministic.
    let earlier = Utc::now();
    let later = earlier + chrono::Duration::seconds(1);

    let stored = feedback
        .add(NewFeedback {
            guild_id: Some("g1".into()),
            author_id: "7".into(),
            message: "great bot".into(),
            created_at: earlier,
        })
        .await
        .unwrap();
    assert_eq!(stored.message, "great bot");
    assert_eq!(stored.guild_id.as_deref(), Some("g1"));

    // Feedback from DMs carries no guild.
    let dm = feedback
        .add(NewFeedback {
            guild_id: None,
            author_id: "8".into(),
            message: "from a DM".into(),
            created_at: later,
        })
        .await
        .unwrap();
    assert_eq!(dm.guild_id, None);

    // Every entry is listed, newest first.
    let all = feedback.list().await.unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].author_id, "8");
}

#[tokio::test]
async fn case_messages_are_stored_upserted_and_fetched() {
    use crate::db::domain::CaseMessage;

    let repo = repository().await;
    let case = repo.add(new_case("u1", "m1", "g1")).await.unwrap();

    assert_eq!(repo.case_message("g1", case.case).await.unwrap(), None);

    repo.set_case_message(CaseMessage {
        guild_id: "g1".into(),
        case: case.case,
        channel_id: "900".into(),
        message_id: "5000".into(),
    })
    .await
    .unwrap();

    let stored = repo.case_message("g1", case.case).await.unwrap().unwrap();
    assert_eq!(stored.channel_id, "900");
    assert_eq!(stored.message_id, "5000");

    // Publishing again replaces the tracked message instead of duplicating.
    repo.set_case_message(CaseMessage {
        guild_id: "g1".into(),
        case: case.case,
        channel_id: "901".into(),
        message_id: "6000".into(),
    })
    .await
    .unwrap();

    let stored = repo.case_message("g1", case.case).await.unwrap().unwrap();
    assert_eq!(stored.channel_id, "901");
    assert_eq!(stored.message_id, "6000");
}

#[tokio::test]
async fn case_messages_are_scoped_per_guild() {
    use crate::db::domain::CaseMessage;

    let repo = repository().await;
    let case = repo.add(new_case("u1", "m1", "g1")).await.unwrap();

    repo.set_case_message(CaseMessage {
        guild_id: "g1".into(),
        case: case.case,
        channel_id: "900".into(),
        message_id: "5000".into(),
    })
    .await
    .unwrap();

    // Same case number, different guild: no message.
    assert_eq!(repo.case_message("g2", case.case).await.unwrap(), None);
}

#[tokio::test]
async fn connects_to_a_database_created_before_the_log_column() {
    // Regression: CREATE TABLE IF NOT EXISTS does not add a column to an
    // existing table, so an old database must be migrated on connect.
    use crate::db::repository::GuildRepository;
    use crate::db::sqlite::SqliteGuildRepository;
    use sqlx::sqlite::SqlitePoolOptions;

    let path = std::env::temp_dir().join(format!(
        "miyritsu-migrate-{}-{}.db",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let url = format!("sqlite://{}", path.display());

    // Create the legacy shape: guilds without log_channel_id.
    {
        let old = SqlitePoolOptions::new()
            .connect(&format!("{url}?mode=rwc"))
            .await
            .expect("legacy db");
        sqlx::query("CREATE TABLE guilds (id TEXT PRIMARY KEY, name TEXT NOT NULL)")
            .execute(&old)
            .await
            .unwrap();
        sqlx::query("INSERT INTO guilds (id, name) VALUES ('g1', 'Old')")
            .execute(&old)
            .await
            .unwrap();
        old.close().await;
    }

    let pool = connect(&url).await.expect("migrated db");
    let guilds = SqliteGuildRepository::new(pool);

    // The row survived and gained a (null) log channel column.
    let guild = guilds.find("g1").await.unwrap().unwrap();
    assert_eq!(guild.log_channel_id, None);

    guilds.set_log_channel("g1", Some("900")).await.unwrap();
    assert_eq!(
        guilds.find("g1").await.unwrap().unwrap().log_channel_id,
        Some("900".to_string())
    );

    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn connects_to_a_database_created_before_the_pearl_column() {
    // #76: the same migration logic must add pearl_channel_id to a guilds
    // table from before the feature existed.
    use crate::db::repository::GuildRepository;
    use crate::db::sqlite::SqliteGuildRepository;
    use sqlx::sqlite::SqlitePoolOptions;

    let path = std::env::temp_dir().join(format!(
        "miyritsu-pearl-migrate-{}-{}.db",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let url = format!("sqlite://{}", path.display());

    // Create the pre-#76 shape: guilds without pearl_channel_id.
    {
        let old = SqlitePoolOptions::new()
            .connect(&format!("{url}?mode=rwc"))
            .await
            .expect("legacy db");
        sqlx::query(
            "CREATE TABLE guilds (id TEXT PRIMARY KEY, name TEXT NOT NULL, log_channel_id TEXT)",
        )
        .execute(&old)
        .await
        .unwrap();
        sqlx::query("INSERT INTO guilds (id, name, log_channel_id) VALUES ('g1', 'Old', '900')")
            .execute(&old)
            .await
            .unwrap();
        old.close().await;
    }

    let pool = connect(&url).await.expect("migrated db");
    let guilds = SqliteGuildRepository::new(pool);

    // The row survived, kept its log channel and gained a (null) pearl column.
    let guild = guilds.find("g1").await.unwrap().unwrap();
    assert_eq!(guild.log_channel_id.as_deref(), Some("900"));
    assert_eq!(guild.pearl_channel_id, None);

    guilds.set_pearl_channel("g1", Some("555")).await.unwrap();
    assert_eq!(
        guilds.find("g1").await.unwrap().unwrap().pearl_channel_id,
        Some("555".to_string())
    );

    let _ = std::fs::remove_file(&path);
}
