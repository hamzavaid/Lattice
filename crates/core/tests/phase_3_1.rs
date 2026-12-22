//! Public bounded indexing contract for issue #20.
use lattice_core::{
    access::Access,
    index::{IndexLimits, SkipReason},
};
use std::{fs, path::Path, process::Command};

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "Git fixture failed");
}

#[test]
fn authorized_scan_indexes_unicode_and_text_without_retaining_excluded_content() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    fs::create_dir_all(root.join("target")).unwrap();
    git(&root, &["init", "-b", "main"]);
    fs::write(root.join(".gitignore"), "ignored.txt\n").unwrap();
    let allowed_path = Path::new("café.txt");
    let allowed = "first line with ordinary text\nsecond line with λunique\nlast line of fixture\n";
    fs::write(root.join(allowed_path), allowed).unwrap();
    fs::write(root.join(".hidden"), "hiddenmarker\n").unwrap();
    fs::write(root.join("ignored.txt"), "ignoredmarker").unwrap();
    fs::write(root.join("target/build.txt"), "buildmarker").unwrap();
    fs::write(root.join(".env"), "environmentmarker").unwrap();
    fs::write(root.join("binary.dat"), b"\0binarymarker").unwrap();
    fs::write(root.join("huge.txt"), "oversizedmarker".repeat(100_000)).unwrap();
    fs::write(
        root.join("credential.md"),
        "api_key = 'ghp_SYNTHETIC012345678901234567890123456789'",
    )
    .unwrap();
    let other = temp.path().join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("private.txt"), "othermarker").unwrap();

    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let project = developer.register(std::slice::from_ref(&root)).unwrap();
    let other_project = developer.register(std::slice::from_ref(&other)).unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();
    assert!(agent
        .rebuild_index(&other_project.id, &other, IndexLimits::default(), |_| true)
        .is_err());
    let result = agent
        .rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    assert!(!result.cancelled);
    let manifest = agent.index_manifest(&project.id, &root).unwrap();
    let indexed = manifest
        .files
        .iter()
        .find(|file| file.path == allowed_path)
        .unwrap();
    assert!(!indexed.fingerprint.is_empty());
    assert!(manifest
        .files
        .iter()
        .any(|file| file.path == Path::new(".hidden")));
    for path in [
        "ignored.txt",
        "target/build.txt",
        ".env",
        "binary.dat",
        "huge.txt",
        "credential.md",
    ] {
        assert!(
            !manifest
                .files
                .iter()
                .any(|file| file.path == Path::new(path)),
            "indexed excluded path {path}"
        );
    }
    for path in ["ignored.txt", "binary.dat", "huge.txt", "credential.md"] {
        assert!(
            manifest
                .skipped
                .iter()
                .any(|file| file.path == Path::new(path)),
            "missing skip reason for {path}"
        );
    }
    let matches = agent
        .search_index(&project.id, &root, "λunique", 10)
        .unwrap();
    assert!(matches
        .iter()
        .any(|hit| hit.path == allowed_path && hit.line == 2));
    for term in [
        "ignoredmarker",
        "buildmarker",
        "environmentmarker",
        "binarymarker",
        "oversizedmarker",
        "SYNTHETIC",
        "othermarker",
    ] {
        assert!(agent
            .search_index(&project.id, &root, term, 10)
            .unwrap()
            .is_empty());
    }
    assert!(agent.index_manifest(&other_project.id, &other).is_err());
    assert!(agent
        .index_excerpt(&project.id, &root, &other.join("private.txt"), 1)
        .is_err());

    // Inspect the local persistence boundary after closing sessions. Excluded data
    // and the complete source snapshot should not occur in the stored bytes.
    drop(agent);
    drop(developer);
    for entry in fs::read_dir(profile.join("stores")).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_file() {
            let bytes = fs::read(entry.path()).unwrap();
            for text in [
                allowed,
                "ignoredmarker",
                "buildmarker",
                "environmentmarker",
                "binarymarker",
                "oversizedmarker",
                "SYNTHETIC",
                "othermarker",
            ] {
                assert!(!bytes
                    .windows(text.len())
                    .any(|window| window == text.as_bytes()));
            }
        }
    }
    let agent = Access::open(&profile, &grant.token).unwrap();
    assert!(agent
        .search_index(&project.id, &root, "λunique", 10)
        .unwrap()
        .iter()
        .any(|hit| hit.path == allowed_path));
    fs::write(root.join(allowed_path), "first line\ncurrent replacement\n").unwrap();
    let excerpt = agent
        .index_excerpt(&project.id, &root, allowed_path, 2)
        .unwrap();
    assert!(excerpt.text.contains("current replacement"));
    assert!(!excerpt.text.contains("λunique"));
    fs::write(
        root.join(allowed_path),
        "password = 'synthetic new credential'\n",
    )
    .unwrap();
    assert!(agent
        .index_excerpt(&project.id, &root, allowed_path, 1)
        .is_err());
}

#[test]
fn unavailable_file_is_visible_as_partial_coverage_without_losing_allowed_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("allowed.txt"), "allowedmarker\n").unwrap();
    let outside = temp.path().join("outside.txt");
    fs::write(&outside, "unavailablemarker\n").unwrap();
    // A hardlink cannot be safely opened by the project's existing privacy boundary.
    // This exercises the unavailable-content path on every supported platform.
    fs::hard_link(&outside, root.join("unavailable.txt")).unwrap();
    #[cfg(unix)]
    let permission_denied = {
        use std::os::unix::fs::PermissionsExt;
        let path = root.join("unreadable.txt");
        fs::write(&path, "unreadablemarker\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        // Privileged test users can read mode-000 files, so require the skip only
        // where the OS actually denies file access.
        fs::File::open(&path).is_err()
    };

    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let access = Access::open(&profile, &key).unwrap();
    let project = access.register(std::slice::from_ref(&root)).unwrap();
    let report = access
        .rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            root.join("unreadable.txt"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
    }
    assert!(!report.cancelled);
    let manifest = access.index_manifest(&project.id, &root).unwrap();
    assert!(!manifest.complete);
    assert!(manifest.skipped.iter().any(|file| {
        file.path == Path::new("unavailable.txt") && file.reason == SkipReason::Unavailable
    }));
    assert!(!manifest
        .files
        .iter()
        .any(|file| file.path == Path::new("unavailable.txt")));
    #[cfg(unix)]
    if permission_denied {
        assert!(manifest.skipped.iter().any(|file| {
            file.path == Path::new("unreadable.txt") && file.reason == SkipReason::Unavailable
        }));
        assert!(!manifest
            .files
            .iter()
            .any(|file| file.path == Path::new("unreadable.txt")));
    }
    assert!(manifest
        .files
        .iter()
        .any(|file| file.path == Path::new("allowed.txt")));
    assert!(access
        .search_index(&project.id, &root, "allowedmarker", 10)
        .unwrap()
        .iter()
        .any(|hit| hit.path == Path::new("allowed.txt")));
    assert!(access
        .search_index(&project.id, &root, "unavailablemarker", 10)
        .unwrap()
        .is_empty());
}

#[test]
fn interrupted_or_resource_limited_rebuild_preserves_last_complete_generation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    fs::create_dir(&root).unwrap();
    for file in ["one.txt", "two.txt", "three.txt"] {
        fs::write(root.join(file), "original marker\n").unwrap();
    }
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let access = Access::open(&profile, &key).unwrap();
    let project = access.register(std::slice::from_ref(&root)).unwrap();
    access
        .rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    let original = access.index_manifest(&project.id, &root).unwrap();
    assert!(original.complete);
    assert_eq!(original.files.len(), 3);
    fs::write(root.join("four.txt"), "new generation\n").unwrap();
    let mut saw_progress = false;
    let cancelled = access
        .rebuild_index(&project.id, &root, IndexLimits::default(), |progress| {
            saw_progress |= progress.visited >= 1;
            progress.visited < 1
        })
        .unwrap();
    assert!(saw_progress);
    assert!(cancelled.cancelled);
    let preserved = access.index_manifest(&project.id, &root).unwrap();
    assert_eq!(preserved.generation, original.generation);
    assert_eq!(preserved.files.len(), 3);
    assert!(!preserved
        .files
        .iter()
        .any(|file| file.path == Path::new("four.txt")));
    let mut visited = 0;
    let bounded = IndexLimits {
        max_files: 1,
        ..IndexLimits::default()
    };
    access
        .rebuild_index(&project.id, &root, bounded, |progress| {
            visited = visited.max(progress.visited);
            true
        })
        .unwrap();
    assert!(visited <= 1, "scan exceeded its file budget");
    let limited = access.index_manifest(&project.id, &root).unwrap();
    assert!(!limited.complete, "limited coverage must be visible");
    access
        .rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    let rebuilt = access.index_manifest(&project.id, &root).unwrap();
    assert!(rebuilt.complete);
    assert_eq!(rebuilt.files.len(), 4);
    assert_ne!(rebuilt.generation, original.generation);
}
