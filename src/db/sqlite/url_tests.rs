use super::ensure_create_if_missing;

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
