//! Scoped search and deterministic ranking contract for #25.
use lattice_core::{
    access::Access,
    index::IndexLimits,
    memory::{Category, Lifecycle, MemoryDraft},
    retrieval::{ItemKind, SearchRequest},
};
use std::{fs, path::Path, process::Command};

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

fn draft(category: Category, content: &str) -> MemoryDraft {
    MemoryDraft {
        category,
        tags: vec!["formatting".into()],
        content: content.into(),
        author: "Fixture author".into(),
        evidence: vec![],
        personal: false,
    }
}

#[test]
fn search_respects_scope_history_warning_groups_and_project_precedence() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let other = temp.path().join("other");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&other).unwrap();
    git(&root, &["init", "-b", "main"]);
    fs::write(root.join("lib.rs"), "fn formatting() {}\n").unwrap();
    git(&root, &["add", "."]);
    git(
        &root,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-m",
            "Initial",
        ],
    );
    let profile = temp.path().join("profile");
    let token = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &token).unwrap();
    let project = developer.register(std::slice::from_ref(&root)).unwrap();
    let unrelated = developer.register(std::slice::from_ref(&other)).unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&project.id), true)
        .unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();
    let rule = developer
        .create_memory(
            &project.id,
            None,
            draft(Category::Convention, "formatting requires two spaces"),
        )
        .unwrap();
    developer
        .confirm_memory(&project.id, &rule.id, 1, None)
        .unwrap();
    let global = developer
        .create_memory(
            &unrelated.id,
            None,
            draft(Category::Preference, "formatting prefers tabs"),
        )
        .unwrap();
    let proposal = developer
        .propose_promotion(&unrelated.id, &global.id, 1)
        .unwrap();
    developer
        .approve_promotion(&unrelated.id, &proposal.id, 1)
        .unwrap();
    let hidden = developer
        .create_memory(
            &unrelated.id,
            None,
            draft(Category::Fact, "formatting unrelated project only"),
        )
        .unwrap();
    let archived = developer
        .create_memory(
            &project.id,
            None,
            draft(Category::Fact, "formatting historical"),
        )
        .unwrap();
    developer
        .set_memory_lifecycle(
            &project.id,
            &archived.id,
            1,
            Lifecycle::Archived,
            "Replaced",
        )
        .unwrap();
    let conflict = developer
        .create_memory(
            &project.id,
            None,
            draft(Category::Fact, "formatting accepts tabs"),
        )
        .unwrap();
    let contrary = developer
        .create_memory(
            &project.id,
            None,
            draft(Category::Fact, "formatting rejects tabs"),
        )
        .unwrap();
    developer
        .link_memory_conflict(
            &project.id,
            (&conflict.id, 1),
            (&contrary.id, 1),
            "Contradictory fixture",
        )
        .unwrap();
    git(&root, &["checkout", "-b", "experiment"]);
    let branch = developer
        .create_memory(
            &project.id,
            Some(&root),
            draft(Category::Fact, "formatting experimental only"),
        )
        .unwrap();
    git(&root, &["checkout", "main"]);
    agent
        .rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();

    let mut request = SearchRequest {
        project: project.id.clone(),
        root: root.clone(),
        query: "formatting".into(),
        include_global: true,
        explain: true,
        ..Default::default()
    };
    let result = agent.search_context(&request).unwrap();
    let repeat = agent.search_context(&request).unwrap();
    assert_eq!(
        serde_json::to_value(&result).unwrap(),
        serde_json::to_value(&repeat).unwrap()
    );
    assert!(result.coverage_complete);
    let rule_index = result
        .items
        .iter()
        .position(|item| item.id == rule.id)
        .unwrap();
    if let Some(global_index) = result
        .items
        .iter()
        .position(|item| matches!(item.kind, ItemKind::GlobalMemory))
    {
        assert!(rule_index < global_index);
    }
    assert!(result
        .items
        .iter()
        .any(|item| matches!(item.kind, ItemKind::File)));
    assert!(result
        .items
        .iter()
        .any(|item| matches!(item.kind, ItemKind::Symbol)));
    assert!(result
        .items
        .iter()
        .all(|item| !item.provenance.is_empty() && item.explanation.is_some()));
    for id in [&conflict.id, &contrary.id] {
        assert!(result.warnings.iter().any(|item| &item.id == id));
        assert!(!result.items.iter().any(|item| &item.id == id));
    }
    for id in [&archived.id, &hidden.id, &branch.id] {
        assert!(!result
            .items
            .iter()
            .chain(&result.warnings)
            .any(|item| &item.id == id));
    }
    request.include_history = true;
    let history = agent.search_context(&request).unwrap();
    assert!(history
        .items
        .iter()
        .chain(&history.warnings)
        .any(|item| item.id == archived.id));
    fs::write(root.join("lib.rs"), "fn changed() {}\n").unwrap();
    assert!(!agent.search_context(&request).unwrap().coverage_complete);
    request.project = unrelated.id;
    request.root = other;
    assert!(agent.search_context(&request).is_err());
}
