//! Phase 2.1 contract and prerequisite regressions for issue #16.
use lattice_core::{
    access::{Access, AccessError},
    privacy::{safe_diagnostic, safe_text, PrivacyError},
};
use std::{fs, path::Path, process::Command};

fn git(root: &Path, args: &[&str]) {
    let result = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "Git fixture failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn registering_a_sibling_directory_cannot_expand_an_existing_grant() {
    let temp = tempfile::tempdir().unwrap();
    let checkout = temp.path().join("checkout");
    let first = checkout.join("first project");
    let second = checkout.join("second project");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir(&second).unwrap();
    git(&checkout, &["init", "-b", "main"]);
    let first_file = first.join("README.md");
    let second_file = second.join("README.md");
    fs::write(&first_file, "First project fixture").unwrap();
    fs::write(&second_file, "Second project fixture").unwrap();

    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let a = developer.register(std::slice::from_ref(&first)).unwrap();
    let grant = developer.grant(std::slice::from_ref(&a.id), false).unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();
    assert!(agent.resolve_for_project(&a.id, &first).is_ok());
    assert!(matches!(agent.resolve(&second), Err(AccessError::Denied)));

    let b = developer.register(std::slice::from_ref(&second)).unwrap();
    assert!(developer.resolve_for_project(&b.id, &second).is_ok());
    assert!(
        matches!(agent.resolve(&second), Err(AccessError::Denied)),
        "registering a sibling directory widened an existing session grant"
    );
    assert_ne!(a.id, b.id);
    assert_eq!(developer.list().unwrap().len(), 2);
    let visible = agent.list().unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].id, a.id);
    assert_eq!(visible[0].roots.len(), 1);
    assert!(matches!(
        agent.resolve_for_project(&a.id, &second),
        Err(AccessError::Denied)
    ));
    assert!(matches!(
        agent.prepare_file(&b.id, &second_file, false),
        Err(AccessError::Denied)
    ));
    assert!(matches!(
        agent.prepare_file(&a.id, &second_file, false),
        Err(AccessError::Denied)
    ));
    assert_eq!(
        agent.prepare_file(&a.id, &first_file, false).unwrap().text,
        "First project fixture"
    );
}

#[test]
fn genuine_linked_worktrees_share_project_identity_and_grants() {
    let temp = tempfile::tempdir().unwrap();
    let primary = temp.path().join("primary checkout");
    let linked = temp.path().join("linked checkout");
    fs::create_dir(&primary).unwrap();
    git(&primary, &["init", "-b", "main"]);
    git(
        &primary,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "fixture",
        ],
    );
    git(
        &primary,
        &["worktree", "add", "-b", "feature", linked.to_str().unwrap()],
    );

    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let project = developer.register(std::slice::from_ref(&primary)).unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();
    let attached = developer.register(std::slice::from_ref(&linked)).unwrap();
    assert_eq!(project.id, attached.id);
    let original = agent.resolve_for_project(&project.id, &primary).unwrap();
    let worktree = agent.resolve_for_project(&project.id, &linked).unwrap();
    assert_ne!(original.checkout_id, worktree.checkout_id);
    assert_eq!(original.branch.as_deref(), Some("main"));
    assert_eq!(worktree.branch.as_deref(), Some("feature"));
    let visible = agent.list().unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].roots.len(), 2);
}

#[test]
fn quoted_json_credentials_are_rejected_and_redacted() {
    let json = r#"{"api_key":"synthetic-fixture-value-1234567890"}"#;
    assert!(
        matches!(safe_text(json), Err(PrivacyError::Sensitive)),
        "quoted JSON credential was accepted"
    );
    assert!(!safe_diagnostic(json).contains("synthetic-fixture-value"));
}

#[test]
fn harmless_rust_identifiers_pass_screening() {
    let source = "fn lattice_integration_tests() {}";
    assert_eq!(safe_text(source).unwrap(), source);
    assert_eq!(safe_diagnostic(source), source);

    // A synthetic value matching the format of generated Lattice credentials.
    let token = format!("lattice_{}", "0123456789abcdef".repeat(4));
    assert!(matches!(safe_text(&token), Err(PrivacyError::Sensitive)));
}

#[test]
fn scoped_memories_round_trip_with_evidence_and_live_branch_filters() {
    use lattice_core::memory::{
        Category, Evidence, Lifecycle, MemoryDraft, MemoryFilter, Validation,
    };
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("checkout");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-b", "main"]);
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let project = developer.register(std::slice::from_ref(&root)).unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();
    let categories = [
        Category::Fact,
        Category::Decision,
        Category::Convention,
        Category::Constraint,
        Category::Procedure,
        Category::Issue,
        Category::Solution,
        Category::Preference,
        Category::Summary,
    ];
    let mut ids = Vec::new();
    for category in categories {
        let draft = MemoryDraft {
            category,
            tags: vec!["日本語".into()],
            content: "Fixture knowledge".into(),
            author: "Fixture author".into(),
            personal: false,
            evidence: if category == Category::Preference {
                vec![]
            } else {
                vec![Evidence {
                    source: "src/lib.rs".into(),
                    revision: Some("fixture-revision".into()),
                }]
            },
        };
        let record = agent
            .create_memory(&project.id, None, draft.clone())
            .unwrap();
        assert_eq!(record.draft, draft);
        assert_eq!(record.version, 1);
        assert_eq!(record.lifecycle, Lifecycle::Active);
        assert_eq!(record.validation, Validation::Unverified);
        assert_eq!(
            agent.memory_history(&project.id, &record.id).unwrap(),
            vec![record.clone()]
        );
        ids.push(record.id);
    }
    let mut draft = MemoryDraft {
        category: Category::Fact,
        tags: vec![],
        content: "Main implementation".into(),
        author: "Fixture author".into(),
        personal: false,
        evidence: vec![],
    };
    let main = agent
        .create_memory(&project.id, Some(&root), draft.clone())
        .unwrap();
    git(&root, &["symbolic-ref", "HEAD", "refs/heads/feature"]);
    draft.content = "Feature implementation".into();
    let feature = agent
        .create_memory(&project.id, Some(&root), draft.clone())
        .unwrap();
    assert_ne!(main.id, feature.id);
    assert_eq!(main.branch.as_deref(), Some("main"));
    assert_eq!(feature.branch.as_deref(), Some("feature"));
    drop(agent);
    let agent = Access::open(&profile, &grant.token).unwrap();
    let records = agent
        .list_memory(&project.id, Some(&root), MemoryFilter::default())
        .unwrap();
    assert_eq!(records.len(), 10);
    assert!(records.contains(&feature));
    assert!(!records.contains(&main));
    assert!(ids
        .iter()
        .all(|id| records.iter().any(|record| &record.id == id)));
    let tagged = agent
        .list_memory(
            &project.id,
            None,
            MemoryFilter {
                tag: Some("日本語".into()),
                category: Some(Category::Preference),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(tagged.len(), 1);
    assert!(tagged[0].draft.evidence.is_empty());
    draft.author.clear();
    assert!(agent
        .create_memory(&project.id, None, draft.clone())
        .is_err());
    draft.author = "Fixture author".into();
    draft.content.clear();
    assert!(agent.create_memory(&project.id, None, draft).is_err());
    assert_eq!(
        agent
            .list_memory(&project.id, Some(&root), MemoryFilter::default())
            .unwrap()
            .len(),
        10
    );
}

#[test]
fn phase_one_stores_upgrade_by_kind_and_preserve_existing_data() {
    use lattice_core::store::{Store, StoreError, StoreKind};
    use rusqlite::Connection;

    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("profile");
    let registry = Store::open(&profile, StoreKind::Registry).unwrap();
    registry
        .write(|tx| {
            tx.execute(
                "INSERT INTO store_metadata VALUES ('fixture','registry')",
                [],
            )
        })
        .unwrap();
    for (kind, marker, table, version) in [
        (StoreKind::Global, "global", "shared_memories", 2),
        (
            StoreKind::Project("fixture-project".into()),
            "project",
            "memories",
            4,
        ),
    ] {
        let path = Store::database_path(&profile, &kind).unwrap();
        let db = Connection::open(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        db.execute_batch("CREATE TABLE store_metadata(key TEXT PRIMARY KEY,value TEXT NOT NULL); PRAGMA user_version=1;").unwrap();
        db.execute("INSERT INTO store_metadata VALUES ('fixture',?1)", [marker])
            .unwrap();
        drop(db);
        let upgraded = Store::open(&profile, kind).unwrap();
        assert_eq!(
            upgraded
                .read(|db| db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)))
                .unwrap(),
            version
        );
        assert_eq!(
            upgraded
                .read(|db| db.query_row(
                    "SELECT value FROM store_metadata WHERE key='fixture'",
                    [],
                    |row| row.get::<_, String>(0)
                ))
                .unwrap(),
            marker
        );
        assert!(upgraded
            .read(|db| db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name=?1)",
                [table],
                |row| row.get::<_, bool>(0)
            ))
            .unwrap());
        assert_eq!(
            upgraded
                .read(|db| db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='checkout_indexes')",
                    [],
                    |row| row.get::<_, bool>(0)
                ))
                .unwrap(),
            marker == "project"
        );
        assert!(!upgraded
            .read(|db| db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='credentials')",
                [],
                |row| row.get::<_, bool>(0)
            ))
            .unwrap());
    }
    assert_eq!(
        registry
            .read(|db| db.query_row(
                "SELECT value FROM store_metadata WHERE key='fixture'",
                [],
                |row| row.get::<_, String>(0)
            ))
            .unwrap(),
        "registry"
    );

    // A version-zero file of unknown ownership must never be reinitialized.
    let kind = StoreKind::Project("unknown".into());
    let path = Store::database_path(&profile, &kind).unwrap();
    let db = Connection::open(&path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    db.execute_batch("CREATE TABLE unknown_data(value TEXT); INSERT INTO unknown_data VALUES ('preserve fixture');").unwrap();
    drop(db);
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        Store::open(&profile, kind),
        Err(StoreError::Corrupt)
    ));
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn concurrent_initializers_publish_one_complete_store() {
    use lattice_core::store::{Store, StoreKind};
    use std::sync::{Arc, Barrier};

    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("profile");
    let registry = Store::open(&profile, StoreKind::Registry).unwrap();
    let abandoned = registry
        .path()
        .with_file_name(".initializing-interrupted-fixture.db");
    fs::write(&abandoned, b"interrupted initializer fixture").unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let writers: Vec<_> = (0..2)
        .map(|_| {
            let barrier = barrier.clone();
            let profile = profile.clone();
            std::thread::spawn(move || {
                barrier.wait();
                let store = Store::open(&profile, StoreKind::Project("concurrent".into())).unwrap();
                store
                    .read(|db| db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)))
                    .unwrap()
            })
        })
        .collect();
    for writer in writers {
        assert_eq!(writer.join().unwrap(), 4);
    }
    assert_eq!(
        fs::read(abandoned).unwrap(),
        b"interrupted initializer fixture"
    );
}

#[test]
fn legacy_nested_root_metadata_does_not_attach_a_new_linked_checkout() {
    use lattice_core::store::{Store, StoreKind};

    let temp = tempfile::tempdir().unwrap();
    let primary = temp.path().join("primary");
    let nested = primary.join("nested project");
    let linked = temp.path().join("linked");
    fs::create_dir_all(&nested).unwrap();
    git(&primary, &["init", "-b", "main"]);
    git(
        &primary,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "fixture",
        ],
    );
    git(
        &primary,
        &["worktree", "add", "-b", "feature", linked.to_str().unwrap()],
    );

    // Obtain the same common-directory identity using a separate profile,
    // then reconstruct the nested root's legacy registry metadata.
    let reference_profile = temp.path().join("reference-profile");
    let reference_key = Access::initialize(&reference_profile).unwrap();
    Access::open(&reference_profile, &reference_key)
        .unwrap()
        .register(std::slice::from_ref(&linked))
        .unwrap();
    let reference_store = Store::open(&reference_profile, StoreKind::Registry).unwrap();
    let common: String = reference_store
        .read(|db| db.query_row("SELECT git_common FROM roots", [], |row| row.get(0)))
        .unwrap();

    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let project = developer.register(std::slice::from_ref(&nested)).unwrap();
    let store = Store::open(&profile, StoreKind::Registry).unwrap();
    store
        .write(|tx| {
            tx.execute(
                "UPDATE roots SET git_common=?1 WHERE project_id=?2",
                rusqlite::params![common, project.id],
            )
        })
        .unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();
    let other = developer.register(std::slice::from_ref(&linked)).unwrap();
    assert_ne!(project.id, other.id);
    assert!(matches!(agent.resolve(&linked), Err(AccessError::Denied)));
    assert!(agent.resolve_for_project(&project.id, &nested).is_ok());
}
