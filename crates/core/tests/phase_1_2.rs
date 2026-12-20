//! Store contract for issue #12. See QUALITY.md for verification evidence.

use lattice_core::store::{Store, StoreError, StoreKind};
use rusqlite::Connection;
use std::fs;

#[test]
fn transactions_survive_restart_and_failed_writes_roll_back() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("portable");
    let store = Store::open(&root, StoreKind::Registry).unwrap();
    store
        .write(|tx| {
            tx.execute_batch(
                "CREATE TABLE fixture (id INTEGER PRIMARY KEY); INSERT INTO fixture VALUES (1);",
            )
        })
        .unwrap();
    let failed = store.write(|tx| {
        tx.execute_batch("INSERT INTO fixture VALUES (2); INSERT INTO fixture VALUES (1);")
    });
    assert!(failed.is_err());
    drop(store);
    let reopened = Store::open(&root, StoreKind::Registry).unwrap();
    let count: i64 = reopened
        .read(|db| db.query_row("SELECT COUNT(*) FROM fixture", [], |row| row.get(0)))
        .unwrap();
    assert_eq!(count, 1);
    let global = Store::open(&root, StoreKind::Global).unwrap();
    let project = Store::open(&root, StoreKind::Project("example".into())).unwrap();
    assert_ne!(reopened.path(), global.path());
    assert_ne!(global.path(), project.path());
    assert!(project
        .read(
            |db| db.query_row("SELECT COUNT(*) FROM fixture", [], |row| row
                .get::<_, i64>(0))
        )
        .is_err());
}

#[test]
fn unsupported_schema_is_untouched_and_contention_is_bounded() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("profile");
    let store = Store::open(&root, StoreKind::Registry).unwrap();
    let path = store.path().to_owned();
    let other = Connection::open(&path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(matches!(
        store.write(|tx| tx.execute_batch("CREATE TABLE busy_fixture (id INTEGER)")),
        Err(StoreError::Busy)
    ));
    other
        .execute_batch("ROLLBACK; PRAGMA user_version = 999; ")
        .unwrap();
    drop(other);
    drop(store);
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        Store::open(&root, StoreKind::Registry),
        Err(StoreError::UnsupportedSchema(999))
    ));
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn unreadable_data_is_not_reinitialized() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("profile");
    let store = Store::open(&root, StoreKind::Registry).unwrap();
    let path = store.path().to_owned();
    drop(store);
    let original = b"synthetic invalid sqlite data";
    fs::write(&path, original).unwrap();
    assert!(Store::open(&root, StoreKind::Registry).is_err());
    assert_eq!(fs::read(path).unwrap(), original);
}
