//! Evidence, validation and lifecycle contract for issue #18.
use lattice_core::{
    access::Access,
    memory::{
        Category, Evidence, Lifecycle, MemoryDraft, MemoryFilter, Validation, ValidationMethod,
    },
};
use std::fs;

fn clock() -> i64 {
    1234
}

#[test]
fn evidence_location_is_not_proof_and_archiving_preserves_conflicts() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("lib.rs"), "fn operation() {}\n").unwrap();
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open_with_clock(&profile, &key, clock).unwrap();
    let project = developer.register(&[root.clone()]).unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let agent = Access::open_with_clock(&profile, &grant.token, clock).unwrap();
    let draft = MemoryDraft {
        category: Category::Fact,
        tags: vec![],
        content: "Operation is thread safe".into(),
        author: "Fixture author".into(),
        personal: false,
        evidence: vec![Evidence {
            source: "lib.rs".into(),
            revision: None,
        }],
    };
    let record = agent
        .create_memory(&project.id, None, draft.clone())
        .unwrap();
    let checked = agent
        .check_memory_evidence(&project.id, &record.id, 1, &root)
        .unwrap();
    assert_eq!(checked.validation, Validation::Unverified);
    assert_eq!(
        checked.assessment.as_ref().unwrap().method,
        ValidationMethod::EvidenceCheck
    );
    assert!(agent
        .confirm_memory(&project.id, &record.id, 2, None)
        .is_err());
    let confirmed = developer
        .confirm_memory(&project.id, &record.id, 2, Some("Reviewed behavior"))
        .unwrap();
    assert_eq!(confirmed.validation, Validation::Verified);
    assert_eq!(
        confirmed.assessment.as_ref().unwrap().method,
        ValidationMethod::DeveloperConfirmation
    );
    assert_eq!(confirmed.updated_at, 1234);
    let unchanged = agent
        .check_memory_evidence(&project.id, &record.id, confirmed.version, &root)
        .unwrap();
    assert_eq!(unchanged.validation, Validation::Verified);
    assert_eq!(
        unchanged.developer_confirmation,
        confirmed.developer_confirmation
    );
    assert_eq!(
        unchanged.assessment.as_ref().unwrap().method,
        ValidationMethod::EvidenceCheck
    );
    fs::write(root.join("lib.rs"), "fn operation() {\n}\n").unwrap();
    let rechecked = agent
        .check_memory_evidence(&project.id, &record.id, unchanged.version, &root)
        .unwrap();
    assert_ne!(
        rechecked.assessment.as_ref().unwrap().method,
        ValidationMethod::DeveloperConfirmation
    );
    assert_eq!(rechecked.validation, Validation::Stale);
    assert!(rechecked.developer_confirmation.is_none());
    fs::remove_file(root.join("lib.rs")).unwrap();
    let stale = agent
        .check_memory_evidence(&project.id, &record.id, rechecked.version, &root)
        .unwrap();
    assert_eq!(stale.validation, Validation::Stale);
    let mut contrary = draft;
    contrary.content = "Operation is not thread safe".into();
    let other = agent.create_memory(&project.id, None, contrary).unwrap();
    let (left, right) = agent
        .link_memory_conflict(
            &project.id,
            (&record.id, stale.version),
            (&other.id, 1),
            "Contradictory claims",
        )
        .unwrap();
    assert_eq!(left.validation, Validation::Conflicted);
    assert_eq!(right.validation, Validation::Conflicted);
    assert_eq!(left.conflicts, vec![other.id.clone()]);
    let archived = developer
        .set_memory_lifecycle(
            &project.id,
            &record.id,
            left.version,
            Lifecycle::Archived,
            "Historical claim",
        )
        .unwrap();
    assert_eq!(archived.validation, Validation::Conflicted);
    assert_eq!(archived.lifecycle, Lifecycle::Archived);
    assert_eq!(
        agent
            .list_memory(&project.id, None, MemoryFilter::default())
            .unwrap(),
        vec![right.clone()]
    );
    assert_eq!(
        agent
            .list_memory(
                &project.id,
                None,
                MemoryFilter {
                    include_history: true,
                    ..Default::default()
                }
            )
            .unwrap()
            .len(),
        2
    );
    let restored = developer
        .restore_memory(&project.id, &record.id, archived.version, 1, "Restorer")
        .unwrap();
    assert_eq!(restored.lifecycle, Lifecycle::Archived);
    assert_eq!(restored.validation, Validation::Conflicted);
    assert!(agent
        .resolve_memory_conflict(
            &project.id,
            (&other.id, right.version),
            (&record.id, restored.version),
            "Reviewed claims"
        )
        .is_err());
    let (winner, loser) = developer
        .resolve_memory_conflict(
            &project.id,
            (&other.id, right.version),
            (&record.id, restored.version),
            "Reviewed claims",
        )
        .unwrap();
    assert_eq!(winner.validation, Validation::Unverified);
    assert_eq!(loser.lifecycle, Lifecycle::Superseded);
    assert!(winner.conflicts.is_empty());
    assert!(developer
        .memory_history(&project.id, &record.id)
        .unwrap()
        .contains(&archived));
}
