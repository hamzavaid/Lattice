//! Incremental index synchronization and evidence revalidation contract for #24.
use lattice_core::{
    access::Access,
    index::{IndexLimits, IndexManifest},
    memory::{Category, Evidence, Lifecycle, MemoryDraft, Validation},
};
use std::{collections::BTreeMap, fs, path::Path, path::PathBuf, process::Command};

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

fn commit(root: &Path, message: &str) {
    git(root, &["add", "."]);
    git(
        root,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-m",
            message,
        ],
    );
}

fn fingerprints(manifest: &IndexManifest) -> BTreeMap<PathBuf, String> {
    manifest
        .files
        .iter()
        .map(|file| (file.path.clone(), file.fingerprint.clone()))
        .collect()
}

#[test]
fn incremental_and_fresh_index_agree_across_changes_and_interruption() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("primary");
    let linked = temp.path().join("linked");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-b", "main"]);
    git(&root, &["config", "core.autocrlf", "false"]);
    for index in 0..8 {
        fs::write(root.join(format!("stable-{index}.txt")), "stable fixture\n").unwrap();
    }
    fs::write(root.join("edit.txt"), "originalneedle\n").unwrap();
    fs::write(root.join("rename.txt"), "renameneedle\n").unwrap();
    fs::write(root.join("delete.txt"), "deleteneedle\n").unwrap();
    commit(&root, "initial fixture");
    git(
        &root,
        &[
            "worktree",
            "add",
            "-b",
            "independent",
            linked.to_str().unwrap(),
        ],
    );

    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let project = developer.register(std::slice::from_ref(&root)).unwrap();
    assert_eq!(
        developer
            .register(std::slice::from_ref(&linked))
            .unwrap()
            .id,
        project.id
    );
    let grant = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();

    for checkout in [&root, &linked] {
        agent
            .rebuild_index(&project.id, checkout, IndexLimits::default(), |_| true)
            .unwrap();
    }
    let initial = agent.index_manifest(&project.id, &root).unwrap();
    let other = agent.index_manifest(&project.id, &linked).unwrap();
    assert!(initial.complete && other.complete);
    assert_eq!(fingerprints(&initial), fingerprints(&other));

    git(&root, &["checkout", "-b", "feature"]);
    fs::write(root.join("edit.txt"), "changedneedle\n").unwrap();
    fs::rename(root.join("rename.txt"), root.join("renamed.txt")).unwrap();
    fs::remove_file(root.join("delete.txt")).unwrap();
    commit(&root, "changed fixture");

    let cancelled = agent
        .sync_index(&project.id, &root, IndexLimits::default(), |progress| {
            progress.visited < 1
        })
        .unwrap();
    assert!(cancelled.cancelled);
    let after_cancel = agent.index_manifest(&project.id, &root).unwrap();
    assert_eq!(after_cancel.generation, initial.generation);
    assert_eq!(fingerprints(&after_cancel), fingerprints(&initial));
    assert!(!after_cancel.complete);

    let report = agent
        .sync_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    assert!(!report.cancelled);
    assert!(
        report.reindexed < initial.files.len(),
        "unchanged files need not be reindexed"
    );
    let incremental = agent.index_manifest(&project.id, &root).unwrap();
    assert!(incremental.complete);
    let changed = fingerprints(&incremental);
    assert_ne!(
        changed[Path::new("edit.txt")],
        fingerprints(&initial)[Path::new("edit.txt")]
    );
    assert!(changed.contains_key(Path::new("renamed.txt")));
    assert!(!changed.contains_key(Path::new("rename.txt")));
    assert!(!changed.contains_key(Path::new("delete.txt")));
    assert!(agent
        .search_index(&project.id, &root, "originalneedle", 20)
        .unwrap()
        .is_empty());
    assert_eq!(
        agent
            .search_index(&project.id, &root, "changedneedle", 20)
            .unwrap()
            .len(),
        1
    );
    let unrelated = agent.index_manifest(&project.id, &linked).unwrap();
    assert!(unrelated.complete);
    assert_eq!(unrelated.generation, other.generation);
    assert_eq!(fingerprints(&unrelated), fingerprints(&other));
    assert_eq!(
        agent
            .search_index(&project.id, &linked, "originalneedle", 20)
            .unwrap()
            .len(),
        1
    );

    agent
        .rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    assert_eq!(
        changed,
        fingerprints(&agent.index_manifest(&project.id, &root).unwrap())
    );

    git(&root, &["checkout", "main"]);
    agent
        .sync_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    let back = agent.index_manifest(&project.id, &root).unwrap();
    assert!(back.complete);
    assert_eq!(fingerprints(&back), fingerprints(&initial));

    // No event is delivered for this last edit: successful reads must not silently serve old text.
    fs::write(root.join("edit.txt"), "missedeventneedle\n").unwrap();
    let manifest = agent.index_manifest(&project.id, &root).unwrap();
    if manifest.complete {
        assert_ne!(fingerprints(&manifest), fingerprints(&back));
    }
    if let Ok(hits) = agent.search_index(&project.id, &root, "originalneedle", 20) {
        assert!(hits.is_empty(), "successful search returned obsolete text");
    }
    agent
        .sync_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    assert_eq!(
        agent
            .search_index(&project.id, &root, "missedeventneedle", 20)
            .unwrap()
            .len(),
        1
    );
}

fn draft(content: &str, source: &str) -> MemoryDraft {
    MemoryDraft {
        category: Category::Fact,
        content: content.into(),
        author: "Fixture author".into(),
        tags: vec![],
        personal: false,
        evidence: vec![Evidence {
            source: source.into(),
            revision: None,
        }],
    }
}

#[test]
fn sync_revalidates_changed_evidence_without_discarding_claims_or_conflicts() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("changed.txt"), "initial evidence\n").unwrap();
    fs::write(root.join("stable.txt"), "stable evidence\n").unwrap();
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let project = developer.register(std::slice::from_ref(&root)).unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();

    let confirm = |content, source| {
        let record = agent
            .create_memory(&project.id, None, draft(content, source))
            .unwrap();
        let checked = agent
            .check_memory_evidence(&project.id, &record.id, record.version, &root)
            .unwrap();
        developer
            .confirm_memory(
                &project.id,
                &record.id,
                checked.version,
                Some("Reviewed fixture"),
            )
            .unwrap()
    };
    let changed = confirm("Operation uses a shared queue", "changed.txt");
    let stable = confirm("Configuration accepts a default", "stable.txt");
    let left = confirm("Operation is efficient", "changed.txt");
    let right = agent
        .create_memory(
            &project.id,
            None,
            draft("Operation is expensive", "changed.txt"),
        )
        .unwrap();
    let (conflicted, _) = agent
        .link_memory_conflict(
            &project.id,
            (&left.id, left.version),
            (&right.id, right.version),
            "Opposing claims",
        )
        .unwrap();
    let archived = developer
        .set_memory_lifecycle(
            &project.id,
            &left.id,
            conflicted.version,
            Lifecycle::Archived,
            "Historical claim",
        )
        .unwrap();
    agent
        .rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();

    fs::write(root.join("changed.txt"), "changed evidence\n").unwrap();
    agent
        .sync_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    let reviewed = agent.get_memory(&project.id, &changed.id).unwrap();
    assert_eq!(reviewed.validation, Validation::Stale);
    assert_eq!(reviewed.lifecycle, Lifecycle::Active);
    assert_eq!(reviewed.draft, changed.draft);
    assert!(reviewed.version > changed.version);
    assert!(agent
        .memory_history(&project.id, &changed.id)
        .unwrap()
        .contains(&changed));
    let unaffected = agent.get_memory(&project.id, &stable.id).unwrap();
    assert_eq!(unaffected.validation, Validation::Verified);
    assert_eq!(unaffected.version, stable.version);
    let historic = agent.get_memory(&project.id, &archived.id).unwrap();
    assert_eq!(historic.lifecycle, Lifecycle::Archived);
    assert_eq!(historic.validation, Validation::Conflicted);
    assert_eq!(historic.conflicts, archived.conflicts);
    assert_eq!(historic.draft, archived.draft);
}
