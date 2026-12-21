//! Images that look sound to their own views but not to this build's, and settings that belong
//! to the machine an image came from.

use rustymem_application::{DatabaseBackup, SettingsRepository};

use super::*;

// A database with one topic and one memory, opened by this build.
fn source(dir: &Path) -> SqliteStore {
    let store = SqliteStore::open(&dir.join("source.db")).unwrap();
    store
        .connection
        .execute_batch(
            "INSERT INTO topics (name, created_at, updated_at) VALUES ('work', 1, 1);
             INSERT INTO memories (name, topic_id, kind, description, body, created_at, updated_at)
             VALUES ('kept-note', 1, 'reference', 'Kept', 'Body', 5, 6);",
        )
        .unwrap();
    store
}

#[test]
fn a_row_the_image_hides_behind_its_own_view_is_refused_and_nothing_changes() {
    let dir = tempfile::tempdir().unwrap();
    let source = source(dir.path());
    // A memory no reader of this build accepts, hidden by a view the image redefined.
    source
        .connection
        .execute_batch(
            "INSERT INTO memories (name, topic_id, kind, description, body, created_at, updated_at)
             VALUES ('Not A Slug', 1, 'reference', 'Bad', 'Body', 5, 6);
             DROP VIEW memory_rows;
             CREATE VIEW memory_rows AS
             SELECT m.id, m.name, t.name AS topic, m.kind, m.description, m.body, m.pinned,
                 m.archived, m.created_at, m.updated_at
             FROM memories AS m JOIN topics AS t ON t.id = m.topic_id
             WHERE m.name <> 'Not A Slug';",
        )
        .unwrap();
    let image = source.snapshot().unwrap();
    let target = SqliteStore::open(&dir.path().join("target.db")).unwrap();
    assert!(matches!(
        target.inspect(&image),
        Err(AppError::Bundle(BundleFailure::DatabaseImage))
    ));
    assert!(matches!(
        target.restore(&image),
        Err(AppError::Bundle(BundleFailure::DatabaseImage))
    ));
    assert_eq!(target.all().unwrap().len(), 0);
}

#[test]
fn a_backup_folder_of_another_system_never_stops_a_restore_and_stays_behind() {
    let dir = tempfile::tempdir().unwrap();
    let source = source(dir.path());
    let foreign = if cfg!(windows) {
        "/home/someone/backups"
    } else {
        "C:\\Users\\someone\\backups"
    };
    source
        .connection
        .execute(
            "INSERT INTO settings (key, value) VALUES ('backup-dir', ?1), ('backup-keep', '3')",
            [foreign],
        )
        .unwrap();
    let image = source.snapshot().unwrap();
    let target = SqliteStore::open(&dir.path().join("target.db")).unwrap();
    target.restore(&image).unwrap();
    assert_eq!(target.all().unwrap().len(), 1);
    let settings = target.load().unwrap();
    assert_eq!(
        settings.value_of(SettingKey::BackupDir),
        rustymem_domain::Settings::default().value_of(SettingKey::BackupDir)
    );
}

#[test]
fn an_image_with_a_setting_name_that_only_looks_like_one_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let source = source(dir.path());
    source
        .connection
        .execute_batch(
            "DROP TRIGGER settings_keys_are_exact;
             INSERT INTO settings (key, value) VALUES ('mcp ', 'on');
             CREATE TRIGGER settings_keys_are_exact BEFORE INSERT ON settings
             WHEN NEW.key <> trim(NEW.key) BEGIN SELECT RAISE(ABORT, 'spaces'); END;",
        )
        .unwrap();
    let image = source.snapshot().unwrap();
    let target = SqliteStore::open(&dir.path().join("target.db")).unwrap();
    assert!(matches!(
        target.inspect(&image),
        Err(AppError::Bundle(BundleFailure::DatabaseImage))
    ));
}
