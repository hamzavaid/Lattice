//! Scoped incremental delivery and invalidation contract for #27.
use lattice_core::{
    access::Access,
    index::IndexLimits,
    memory::{Category, Lifecycle, MemoryDraft},
    retrieval::{ContextRequest, DeliveryMode, SearchRequest},
};
use std::{collections::BTreeSet, fs, path::Path, process::Command};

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
fn incremental_delivery_is_independent_recoverable_and_invalidates_old_versions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let project = developer.register(std::slice::from_ref(&root)).unwrap();
    let first = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let second = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let agent = Access::open(&profile, &first.token).unwrap();
    let other = Access::open(&profile, &second.token).unwrap();
    let draft = MemoryDraft {
        category: Category::Fact,
        tags: vec![],
        content: "incrementalneedle original".into(),
        author: "Fixture author".into(),
        evidence: vec![],
        personal: false,
    };
    let memory = developer
        .create_memory(&project.id, None, draft.clone())
        .unwrap();
    let memory = developer
        .confirm_memory(&project.id, &memory.id, 1, None)
        .unwrap();
    agent
        .rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    let mut request = ContextRequest {
        search: SearchRequest {
            project: project.id.clone(),
            root: root.clone(),
            query: "incrementalneedle".into(),
            ..Default::default()
        },
        budget: Some(1),
        mode: DeliveryMode::Incremental,
    };
    assert!(agent.retrieve_context(&request).is_err());
    request.budget = Some(4000);
    let initial = agent.retrieve_context(&request).unwrap();
    let original = initial
        .items
        .iter()
        .find(|item| item.id == memory.id)
        .unwrap();
    for _ in 0..5 {
        let repeat = agent.retrieve_context(&request).unwrap();
        assert!(repeat.items.is_empty());
        assert!(repeat.invalidated.is_empty());
    }
    let agent = Access::open(&profile, &first.token).unwrap();
    assert!(agent.retrieve_context(&request).unwrap().items.is_empty());
    assert!(other
        .retrieve_context(&request)
        .unwrap()
        .items
        .iter()
        .any(|item| item.id == memory.id));

    let mut revision = draft;
    revision.content = "incrementalneedle changed".into();
    let changed = developer
        .update_memory(&project.id, &memory.id, memory.version, revision)
        .unwrap();
    let changed = developer
        .confirm_memory(&project.id, &memory.id, changed.version, None)
        .unwrap();
    let delta = agent.retrieve_context(&request).unwrap();
    assert!(delta.invalidated.contains(&original.reference));
    let replaced = delta
        .items
        .iter()
        .find(|item| item.id == memory.id)
        .unwrap();
    assert_ne!(replaced.reference, original.reference);
    assert!(replaced.summary.contains("changed"));
    request.mode = DeliveryMode::Full;
    let refreshed = agent.retrieve_context(&request).unwrap();
    assert!(refreshed
        .items
        .iter()
        .any(|item| item.reference == replaced.reference));

    developer
        .set_memory_lifecycle(
            &project.id,
            &memory.id,
            changed.version,
            Lifecycle::Archived,
            "Removed from active use",
        )
        .unwrap();
    request.mode = DeliveryMode::Incremental;
    let delta = agent.retrieve_context(&request).unwrap();
    assert!(delta.invalidated.contains(&replaced.reference));
    assert!(!delta.items.iter().any(|item| item.id == memory.id));
    developer.revoke(&first.session_id).unwrap();
    assert!(agent.retrieve_context(&request).is_err());
    assert!(other.retrieve_context(&request).is_ok());
}

#[test]
fn branch_switch_invalidates_old_scope_and_omitted_items_remain_undelivered() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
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
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let project = developer.register(std::slice::from_ref(&root)).unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();
    let create = |content: String| {
        let memory = developer
            .create_memory(
                &project.id,
                Some(&root),
                MemoryDraft {
                    category: Category::Fact,
                    tags: vec![],
                    content,
                    author: "Fixture author".into(),
                    evidence: vec![],
                    personal: false,
                },
            )
            .unwrap();
        developer
            .confirm_memory(&project.id, &memory.id, memory.version, None)
            .unwrap()
    };
    let main_ids: BTreeSet<_> = (0..8)
        .map(|index| create(format!("branchneedle main evidence {index}")).id)
        .collect();
    git(&root, &["checkout", "-b", "experiment"]);
    let experiment = create("branchneedle experiment evidence".into());
    git(&root, &["checkout", "main"]);
    agent
        .rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    let mut request = ContextRequest {
        search: SearchRequest {
            project: project.id.clone(),
            root: root.clone(),
            query: "branchneedle".into(),
            ..Default::default()
        },
        budget: Some(1024),
        mode: DeliveryMode::Incremental,
    };
    let partial = agent.retrieve_context(&request).unwrap();
    let partial_ids: BTreeSet<_> = partial.items.iter().map(|item| item.id.clone()).collect();
    assert!(partial_ids.is_subset(&main_ids));
    assert!(partial_ids.len() < main_ids.len());
    assert!(partial.omitted > 0);
    request.budget = Some(20_000);
    let rest = agent.retrieve_context(&request).unwrap();
    let rest_ids: BTreeSet<_> = rest.items.iter().map(|item| item.id.clone()).collect();
    assert!(partial_ids.is_disjoint(&rest_ids));
    assert_eq!(
        partial_ids
            .union(&rest_ids)
            .cloned()
            .collect::<BTreeSet<_>>(),
        main_ids
    );

    git(&root, &["checkout", "experiment"]);
    agent
        .sync_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    let switched = agent.retrieve_context(&request).unwrap();
    assert!(switched.items.iter().any(|item| item.id == experiment.id));
    assert!(switched
        .items
        .iter()
        .all(|item| !main_ids.contains(&item.id)));
    for previous in partial.items.iter().chain(&rest.items) {
        assert!(switched.invalidated.contains(&previous.reference));
    }
}
