//! Project registration contract for issue #13. See QUALITY.md for verification evidence.
use lattice_core::{
    access::{Access, AccessError},
    project::{ProjectError, Resolution},
};
use std::{fs, path::Path, process::Command};

fn git(directory: &Path, arguments: &[&str]) {
    let result = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "Git fixture failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn linked_worktrees_share_knowledge_but_independent_clones_do_not() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    let origin = base.join("origin");
    fs::create_dir(&origin).unwrap();
    git(&origin, &["init", "-b", "main"]);
    git(
        &origin,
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
    let source = origin.to_str().unwrap();
    git(base, &["clone", source, "clone one"]);
    git(base, &["clone", source, "clone two"]);
    let first = base.join("clone one");
    let second = base.join("clone two");
    let linked = base.join("linked worktree");
    git(
        &first,
        &["worktree", "add", "-b", "feature", linked.to_str().unwrap()],
    );
    let profile = base.join("profile");
    let token = Access::initialize(&profile).unwrap();
    let registry = Access::open(&profile, &token).unwrap();
    let original = registry.register(&[first.clone()]).unwrap();
    let other = registry.register(&[second.clone()]).unwrap();
    let attached = registry.register(&[linked.clone()]).unwrap();
    assert_eq!(original.id, attached.id);
    assert_ne!(original.id, other.id);
    let Resolution::Found(first_resolution) = registry.resolve(&first).unwrap() else {
        panic!("primary checkout not found")
    };
    let Resolution::Found(linked_resolution) = registry.resolve(&linked).unwrap() else {
        panic!("linked checkout not found")
    };
    assert_ne!(first_resolution.checkout_id, linked_resolution.checkout_id);
    assert_eq!(first_resolution.branch.as_deref(), Some("main"));
    assert_eq!(linked_resolution.branch.as_deref(), Some("feature"));
    drop(registry);
    assert_eq!(
        Access::open(&profile, &token)
            .unwrap()
            .list()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn multi_root_resolution_and_confirmed_move_preserve_identity() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    let a = base.join("first root");
    let b = base.join("second root");
    let other = base.join("other");
    fs::create_dir_all(a.join("nested")).unwrap();
    fs::create_dir(&b).unwrap();
    fs::create_dir(&other).unwrap();
    let profile = base.join("profile");
    let token = Access::initialize(&profile).unwrap();
    let registry = Access::open(&profile, &token).unwrap();
    let project = registry.register(&[a.clone(), b.clone()]).unwrap();
    assert_eq!(project.roots.len(), 2);
    let a_resolved = registry
        .resolve_for_project(&project.id, &a.join("nested"))
        .unwrap();
    assert_eq!(a_resolved.project_id, project.id);
    assert!(registry.resolve_for_project(&project.id, &other).is_err());
    let moved = base.join("moved root");
    fs::rename(&a, &moved).unwrap();
    let Resolution::Moved(suggestion) = registry.resolve(&moved).unwrap() else {
        panic!("expected a move suggestion")
    };
    assert_eq!(suggestion.project_id, project.id);
    assert_eq!(suggestion.checkout_id, a_resolved.checkout_id);
    assert!(matches!(
        registry.relink(&project.id, &a_resolved.checkout_id, &moved, false),
        Err(AccessError::Project(ProjectError::ConfirmationRequired))
    ));
    drop(registry);
    let registry = Access::open(&profile, &token).unwrap();
    assert!(matches!(
        registry.resolve(&moved).unwrap(),
        Resolution::Moved(_)
    ));
    let result = registry
        .relink(&project.id, &a_resolved.checkout_id, &moved, true)
        .unwrap();
    assert_eq!(result.checkout_id, a_resolved.checkout_id);
    assert_eq!(
        registry
            .resolve_for_project(&project.id, &moved.join("nested"))
            .unwrap()
            .checkout_id,
        a_resolved.checkout_id
    );
}
