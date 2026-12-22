//! Public Git history and checkout indexing contract for issue #21.
use lattice_core::{access::Access, index::IndexLimits};
use std::{fs, path::Path, process::Command};

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "Git fixture failed");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn commit(root: &Path, message: &str) -> String {
    git(root, &["add", "--all"]);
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
    git(root, &["rev-parse", "HEAD"])
}

#[test]
fn linked_worktrees_keep_current_source_history_and_changes_distinct() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-b", "main"]);
    fs::write(root.join("same.txt"), "firstrevision\n").unwrap();
    fs::write(root.join("old.txt"), "unchanged rename fixture\n").unwrap();
    fs::write(root.join("deleted.txt"), "delete fixture\n").unwrap();
    let first = commit(&root, "first fixture revision");
    fs::write(root.join("same.txt"), "secondrevision\n").unwrap();
    let second = commit(&root, "second fixture revision");
    let linked = temp.path().join("linked");
    git(
        &root,
        &[
            "worktree",
            "add",
            "-b",
            "feature",
            linked.to_str().unwrap(),
            &first,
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
    let access = Access::open(&profile, &grant.token).unwrap();

    fs::write(root.join("same.txt"), "workingrevision\n").unwrap();
    git(&root, &["mv", "old.txt", "renamed.txt"]);
    fs::remove_file(root.join("deleted.txt")).unwrap();
    for checkout in [&root, &linked] {
        access
            .rebuild_index(&project.id, checkout, IndexLimits::default(), |_| true)
            .unwrap();
    }
    let status_before = git(&root, &["status", "--porcelain=v1"]);
    let linked_before = git(&linked, &["status", "--porcelain=v1"]);
    let status = access.git_status(&project.id, &root).unwrap();
    assert!(status.available);
    assert_eq!(status.branch.as_deref(), Some("main"));
    assert_eq!(status.revision.as_deref(), Some(second.as_str()));
    assert!(status
        .changes
        .iter()
        .any(|change| change.path == Path::new("same.txt") && change.unstaged));
    assert!(status
        .changes
        .iter()
        .any(|change| change.path == Path::new("renamed.txt")
            && change.previous_path.as_deref() == Some(Path::new("old.txt"))
            && change.staged));
    assert!(status
        .changes
        .iter()
        .any(|change| change.path == Path::new("deleted.txt")
            && change.deleted
            && change.unstaged));
    let linked_status = access.git_status(&project.id, &linked).unwrap();
    assert_eq!(linked_status.branch.as_deref(), Some("feature"));
    assert_eq!(linked_status.revision.as_deref(), Some(first.as_str()));
    assert!(linked_status.changes.is_empty());

    let path = Path::new("same.txt");
    let excerpt = access.index_excerpt(&project.id, &root, path, 1).unwrap();
    assert!(excerpt.text.contains("workingrevision"));
    assert!(excerpt.uncommitted);
    let other_excerpt = access.index_excerpt(&project.id, &linked, path, 1).unwrap();
    assert!(other_excerpt.text.contains("firstrevision"));
    assert!(!other_excerpt.uncommitted);
    assert!(access
        .search_index(&project.id, &root, "workingrevision", 5)
        .unwrap()
        .iter()
        .any(|hit| hit.path == path));
    assert!(access
        .search_index(&project.id, &linked, "workingrevision", 5)
        .unwrap()
        .is_empty());
    assert!(access
        .index_excerpt(&project.id, &root, Path::new("deleted.txt"), 1)
        .is_err());

    let history = access
        .git_history(&project.id, &root, Some(path), None, 10)
        .unwrap();
    assert!(history.available);
    assert_eq!(
        history
            .commits
            .iter()
            .map(|item| item.revision.as_str())
            .collect::<Vec<_>>(),
        vec![second.as_str(), first.as_str()]
    );
    let limited = access
        .git_history(&project.id, &root, Some(path), None, 1)
        .unwrap();
    assert_eq!(limited.commits.len(), 1);
    assert_eq!(limited.commits[0].revision, second);
    let historical = access
        .git_history(&project.id, &root, Some(path), Some(&first), 10)
        .unwrap();
    assert_eq!(historical.commits.len(), 1);
    assert_eq!(historical.commits[0].revision, first);
    assert_eq!(git(&root, &["status", "--porcelain=v1"]), status_before);
    assert_eq!(git(&linked, &["status", "--porcelain=v1"]), linked_before);
    assert_eq!(git(&root, &["rev-parse", "HEAD"]), second);
    assert_eq!(git(&linked, &["rev-parse", "HEAD"]), first);

    // A detached branch change must not mix the two checkouts' content.
    git(&linked, &["checkout", "--detach", &second]);
    let detached = access.git_status(&project.id, &linked).unwrap();
    assert!(detached.branch.is_none());
    assert_eq!(detached.revision.as_deref(), Some(second.as_str()));
    access
        .rebuild_index(&project.id, &linked, IndexLimits::default(), |_| true)
        .unwrap();
    let linked_excerpt = access.index_excerpt(&project.id, &linked, path, 1).unwrap();
    assert!(linked_excerpt.text.contains("secondrevision"));
    assert!(!linked_excerpt.uncommitted);
    assert!(access
        .search_index(&project.id, &linked, "firstrevision", 5)
        .unwrap()
        .is_empty());
    assert!(access
        .search_index(&project.id, &linked, "secondrevision", 5)
        .unwrap()
        .iter()
        .any(|hit| hit.path == path));
    assert!(access
        .search_index(&project.id, &root, "workingrevision", 5)
        .unwrap()
        .iter()
        .any(|hit| hit.path == path));
}

#[test]
fn non_git_and_shallow_checkouts_expose_history_availability() {
    let temp = tempfile::tempdir().unwrap();
    let plain = temp.path().join("plain");
    let repo = temp.path().join("repo");
    fs::create_dir(&plain).unwrap();
    fs::create_dir(&repo).unwrap();
    fs::write(plain.join("readme.txt"), "plain fixture\n").unwrap();
    git(&repo, &["init", "-b", "main"]);
    fs::write(repo.join("readme.txt"), "first fixture\n").unwrap();
    commit(&repo, "first fixture revision");
    fs::write(repo.join("readme.txt"), "second fixture\n").unwrap();
    let second = commit(&repo, "second fixture revision");
    git(
        temp.path(),
        &[
            "clone",
            "--depth",
            "1",
            "--no-local",
            repo.to_str().unwrap(),
            "shallow",
        ],
    );
    let shallow = temp.path().join("shallow");
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let access = Access::open(&profile, &key).unwrap();
    let plain_project = access.register(std::slice::from_ref(&plain)).unwrap();
    let shallow_project = access.register(std::slice::from_ref(&shallow)).unwrap();
    let status = access.git_status(&plain_project.id, &plain).unwrap();
    assert!(!status.available);
    let history = access
        .git_history(&plain_project.id, &plain, None, None, 10)
        .unwrap();
    assert!(!history.available);
    access
        .rebuild_index(&plain_project.id, &plain, IndexLimits::default(), |_| true)
        .unwrap();
    assert!(!access
        .search_index(&plain_project.id, &plain, "fixture", 5)
        .unwrap()
        .is_empty());

    let status = access.git_status(&shallow_project.id, &shallow).unwrap();
    assert!(status.shallow);
    let history = access
        .git_history(&shallow_project.id, &shallow, None, None, 10)
        .unwrap();
    assert!(!history.complete);
    assert_eq!(history.commits.len(), 1);
    assert_eq!(history.commits[0].revision, second);
    assert_eq!(
        git(&shallow, &["rev-parse", "--is-shallow-repository"]),
        "true"
    );
}
