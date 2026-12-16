use super::{ensure_create_if_missing, ensure_parent_directory, sqlite_file_path};
use std::path::PathBuf;

#[test]
fn appends_mode_rwc_when_missing() {
    assert_eq!(
        ensure_create_if_missing("sqlite://miyritsu.db"),
        "sqlite://miyritsu.db?mode=rwc"
    );
    assert_eq!(
        ensure_create_if_missing("sqlite:///app/data/miyritsu.db"),
        "sqlite:///app/data/miyritsu.db?mode=rwc"
    );
}

#[test]
fn keeps_an_explicit_mode() {
    assert_eq!(
        ensure_create_if_missing("sqlite://db?mode=ro"),
        "sqlite://db?mode=ro"
    );
}

#[test]
fn appends_with_ampersand_when_query_exists() {
    assert_eq!(
        ensure_create_if_missing("sqlite://db?cache=shared"),
        "sqlite://db?cache=shared&mode=rwc"
    );
}

#[test]
fn leaves_in_memory_alone() {
    assert_eq!(
        ensure_create_if_missing("sqlite::memory:"),
        "sqlite::memory:"
    );
}

#[test]
fn extracts_file_paths() {
    assert_eq!(
        sqlite_file_path("sqlite://miyritsu.db"),
        Some(PathBuf::from("miyritsu.db"))
    );
    assert_eq!(
        sqlite_file_path("sqlite:///home/discloud/miyritsu.db?mode=rwc"),
        Some(PathBuf::from("/home/discloud/miyritsu.db"))
    );
    assert_eq!(sqlite_file_path("sqlite::memory:"), None);
}

#[test]
fn creates_missing_parent_directory() {
    let base = std::env::temp_dir().join(format!(
        "miyritsu-db-dir-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let db_dir = base.join("nested");
    let url = format!("sqlite://{}/miyritsu.db", db_dir.display());

    ensure_parent_directory(&url).expect("parent directory created");
    assert!(db_dir.is_dir());

    std::fs::remove_dir_all(&base).ok();
}

#[test]
fn ignores_relative_path_without_parent_directory() {
    let url = "sqlite://miyritsu.db";
    assert_eq!(
        sqlite_file_path(url).and_then(|p| p.parent().map(|p| p.to_path_buf())),
        Some(PathBuf::from(""))
    );
    ensure_parent_directory(url).expect("no directory to create");
}
