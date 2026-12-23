//! Concurrent session and startup briefing contract for issue #29.
use lattice_core::{
    access::{Access, AccessError},
    index::IndexLimits,
    memory::{Category, MemoryDraft},
    retrieval::{ContextRequest, DeliveryMode, SearchRequest},
    store::{Store, StoreKind},
};
use rusqlite::Connection;
use std::{cell::Cell, fs, path::Path, process::Command};

thread_local! {
    static TIME: Cell<i64> = const { Cell::new(1_000) };
}

fn clock() -> i64 {
    TIME.get()
}

fn git(root: &Path, args: &[&str]) {
    assert!(Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
        .status
        .success());
}

#[test]
fn persistent_identity_has_independent_scoped_sessions_and_briefings() {
    TIME.set(1_000);
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("profile");
    let root = temp.path().join("project");
    let other_root = temp.path().join("other");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&other_root).unwrap();
    git(&root, &["init", "-b", "main"]);
    git(
        &root,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "Initial",
        ],
    );
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open_with_clock(&profile, &key, clock).unwrap();
    let project = developer.register(std::slice::from_ref(&root)).unwrap();
    let other = developer
        .register(std::slice::from_ref(&other_root))
        .unwrap();
    let identity = developer.create_agent("Same display name").unwrap();
    let outsider_identity = developer.create_agent("Same display name").unwrap();
    assert_eq!(identity.display_name, outsider_identity.display_name);
    assert_ne!(identity.id, outsider_identity.id);

    let first = developer
        .grant_session(
            &identity.id,
            std::slice::from_ref(&project.id),
            false,
            1_100,
        )
        .unwrap();
    let second = developer
        .grant_session(
            &identity.id,
            &[project.id.clone(), other.id.clone()],
            true,
            1_200,
        )
        .unwrap();
    let outsider = developer
        .grant_session(
            &outsider_identity.id,
            std::slice::from_ref(&other.id),
            false,
            1_200,
        )
        .unwrap();
    assert_ne!(first.session_id, second.session_id);
    assert_ne!(first.token, second.token);

    let a = Access::open_with_clock(&profile, &first.token, clock).unwrap();
    let b = Access::open_with_clock(&profile, &second.token, clock).unwrap();
    let c = Access::open_with_clock(&profile, &outsider.token, clock).unwrap();
    assert_eq!(a.list().unwrap().len(), 1);
    assert_eq!(b.list().unwrap().len(), 2);
    assert!(a.require_global_read().is_err());
    assert!(b.require_global_read().is_ok());
    assert!(a.create_agent("Unauthorized identity").is_err());
    assert!(a
        .grant_session(&identity.id, std::slice::from_ref(&other.id), true, 1_200)
        .is_err());
    assert!(a.session_briefing(&other.id, &other_root).is_err());
    assert!(c.session_briefing(&project.id, &root).is_err());

    for (id, content) in [
        (&project.id, "briefingneedle retain project fixtures"),
        (&other.id, "unrelatedneedle hidden project constraint"),
    ] {
        let memory = developer
            .create_memory(
                id,
                None,
                MemoryDraft {
                    category: Category::Constraint,
                    tags: vec![],
                    content: content.into(),
                    author: "Fixture author".into(),
                    evidence: vec![],
                    personal: false,
                },
            )
            .unwrap();
        developer
            .confirm_memory(id, &memory.id, memory.version, None)
            .unwrap();
    }

    c.session_briefing(&other.id, &other_root).unwrap();
    b.session_briefing(&project.id, &root).unwrap();
    let before = a.session_briefing(&project.id, &root).unwrap();
    assert!(before.coordination_available);
    assert_eq!(before.session_id, first.session_id);
    assert_eq!(before.agent_id, identity.id);
    assert_eq!(before.checkout.checkout_id, project.roots[0].checkout_id);
    assert_eq!(before.branch.as_deref(), Some("main"));
    let peers = serde_json::to_string(&before.peers).unwrap();
    assert!(peers.contains(&second.session_id));
    assert!(!peers.contains(&outsider.session_id));
    assert!(!peers.contains(&first.token));
    assert!(!peers.contains(&second.token));
    let constraints = serde_json::to_string(&before.constraints).unwrap();
    assert!(constraints.contains("briefingneedle retain project fixtures"));
    assert!(!constraints.contains("unrelatedneedle"));

    a.rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    let after = a.session_briefing(&project.id, &root).unwrap();
    assert_ne!(
        serde_json::to_value(before.index_health).unwrap(),
        serde_json::to_value(after.index_health).unwrap()
    );
    let request = ContextRequest {
        search: SearchRequest {
            project: project.id.clone(),
            root: root.clone(),
            query: "briefingneedle".into(),
            ..Default::default()
        },
        budget: Some(4_000),
        mode: DeliveryMode::Incremental,
    };
    assert!(!a.retrieve_context(&request).unwrap().items.is_empty());
    assert!(a.retrieve_context(&request).unwrap().items.is_empty());
    assert!(!b.retrieve_context(&request).unwrap().items.is_empty());

    developer.revoke(&first.session_id).unwrap();
    assert!(matches!(a.list(), Err(AccessError::Denied)));
    assert!(a.session_briefing(&project.id, &root).is_err());
    assert!(a.retrieve_context(&request).is_err());
    let surviving = b.session_briefing(&project.id, &root).unwrap();
    assert!(!serde_json::to_string(&surviving.peers)
        .unwrap()
        .contains(&first.session_id));
    assert!(b.retrieve_context(&request).unwrap().items.is_empty());

    let returning = developer
        .grant_session(
            &identity.id,
            std::slice::from_ref(&project.id),
            false,
            1_200,
        )
        .unwrap();
    let returned = Access::open_with_clock(&profile, &returning.token, clock).unwrap();
    let briefing = returned.session_briefing(&project.id, &root).unwrap();
    assert_eq!(briefing.agent_id, identity.id);
    assert_ne!(briefing.session_id, first.session_id);
    assert!(!returned
        .retrieve_context(&request)
        .unwrap()
        .items
        .is_empty());
}

#[test]
fn expiry_ends_access_and_an_unavailable_store_is_visible() {
    TIME.set(1_000);
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open_with_clock(&profile, &key, clock).unwrap();
    let project = developer.register(std::slice::from_ref(&root)).unwrap();
    let identity = developer.create_agent("Fixture agent").unwrap();
    let expiring = developer
        .grant_session(
            &identity.id,
            std::slice::from_ref(&project.id),
            false,
            1_001,
        )
        .unwrap();
    let survivor = developer
        .grant_session(
            &identity.id,
            std::slice::from_ref(&project.id),
            false,
            1_100,
        )
        .unwrap();
    let a = Access::open_with_clock(&profile, &expiring.token, clock).unwrap();
    let b = Access::open_with_clock(&profile, &survivor.token, clock).unwrap();
    a.session_briefing(&project.id, &root).unwrap();
    let active = b.session_briefing(&project.id, &root).unwrap();
    assert!(serde_json::to_string(&active.peers)
        .unwrap()
        .contains(&expiring.session_id));

    TIME.set(1_001);
    assert!(matches!(a.list(), Err(AccessError::Denied)));
    assert!(a.session_briefing(&project.id, &root).is_err());
    assert!(matches!(
        Access::open_with_clock(&profile, &expiring.token, clock),
        Err(AccessError::Denied)
    ));
    let active = b.session_briefing(&project.id, &root).unwrap();
    assert!(!serde_json::to_string(&active.peers)
        .unwrap()
        .contains(&expiring.session_id));

    let registry = Store::database_path(&profile, &StoreKind::Registry).unwrap();
    let blocker = Connection::open(registry).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
    if let Ok(briefing) = b.session_briefing(&project.id, &root) {
        assert!(!briefing.coordination_available);
    }
    blocker.execute_batch("ROLLBACK").unwrap();
    assert!(
        b.session_briefing(&project.id, &root)
            .unwrap()
            .coordination_available
    );
}
