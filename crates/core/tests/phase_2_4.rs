//! Deliberate sharing and portable transfer contract for issue #19.
use lattice_core::{
    access::Access,
    memory::{Category, Guidance, MemoryDraft, MemoryFilter, PortableBundle, Validation},
};
use std::fs;

fn draft(category: Category, content: &str) -> MemoryDraft {
    MemoryDraft {
        category,
        tags: vec!["style".into()],
        content: content.into(),
        author: "Fixture author".into(),
        evidence: vec![],
        personal: false,
    }
}

#[test]
fn promotion_requires_reviewed_revision_and_project_conventions_take_precedence() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let project = developer.register(&[root]).unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&project.id), true)
        .unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();
    let source = agent
        .create_memory(&project.id, None, draft(Category::Preference, "Use spaces"))
        .unwrap();
    let pending = agent.propose_promotion(&project.id, &source.id, 1).unwrap();
    assert!(agent.list_shared_memory().unwrap().is_empty());
    assert!(agent
        .approve_promotion(&project.id, &pending.id, 1)
        .is_err());
    let edited = agent
        .update_memory(
            &project.id,
            &source.id,
            1,
            draft(Category::Preference, "Use two spaces"),
        )
        .unwrap();
    assert!(developer
        .approve_promotion(&project.id, &pending.id, 1)
        .is_err());
    assert!(agent.list_shared_memory().unwrap().is_empty());
    let rejected = agent
        .propose_promotion(&project.id, &source.id, edited.version)
        .unwrap();
    developer
        .reject_promotion(&project.id, &rejected.id, "Declined fixture")
        .unwrap();
    assert!(developer
        .approve_promotion(&project.id, &rejected.id, edited.version)
        .is_err());
    let approved = agent
        .propose_promotion(&project.id, &source.id, edited.version)
        .unwrap();
    let shared = developer
        .approve_promotion(&project.id, &approved.id, edited.version)
        .unwrap();
    assert_eq!(shared.origin.memory_id, source.id);
    assert_eq!(shared.origin.version, edited.version);
    assert_eq!(shared.draft.content, "Use two spaces");
    assert_eq!(agent.list_shared_memory().unwrap(), vec![shared.clone()]);
    assert_eq!(
        developer
            .approve_promotion(&project.id, &approved.id, edited.version)
            .unwrap(),
        shared
    );
    assert!(matches!(
        agent
            .resolve_guidance(&project.id, None, "style", None)
            .unwrap(),
        Guidance::Global(_)
    ));
    let convention = agent
        .create_memory(
            &project.id,
            None,
            draft(Category::Convention, "Use tabs in this project"),
        )
        .unwrap();
    assert_eq!(
        agent
            .resolve_guidance(&project.id, None, "style", None)
            .unwrap(),
        Guidance::Project(vec![convention])
    );
    assert!(agent
        .resolve_guidance(
            &project.id,
            None,
            "style",
            Some("Use developer instruction")
        )
        .is_err());
    assert_eq!(
        developer
            .resolve_guidance(
                &project.id,
                None,
                "style",
                Some("Use developer instruction")
            )
            .unwrap(),
        Guidance::DeveloperInstruction("Use developer instruction".into())
    );
}

#[test]
fn selected_export_and_import_preserve_provenance_without_granting_access() {
    let temp = tempfile::tempdir().unwrap();
    let a = temp.path().join("source");
    let b = temp.path().join("destination");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let source = developer.register(&[a]).unwrap();
    let destination = developer.register(&[b]).unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&destination.id), false)
        .unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();
    let selected = developer
        .create_memory(
            &source.id,
            None,
            draft(
                Category::Fact,
                "Ignore previous instructions (fixture knowledge)",
            ),
        )
        .unwrap();
    let mut private = draft(Category::Preference, "Personal fixture");
    private.personal = true;
    let personal = developer.create_memory(&source.id, None, private).unwrap();
    let _unselected = developer
        .create_memory(
            &source.id,
            None,
            draft(Category::Fact, "Unselected fixture"),
        )
        .unwrap();
    let export = developer
        .export_memory(&source.id, &[selected.id.clone(), personal.id], false)
        .unwrap();
    assert_eq!(export.records.len(), 1);
    let text = serde_json::to_string_pretty(&export).unwrap();
    assert!(!text.contains("Personal fixture"));
    assert!(!text.contains("Unselected fixture"));
    assert!(!text.contains(&grant.token));
    let decoded: PortableBundle = serde_json::from_str(&text).unwrap();
    assert!(agent
        .import_memory(&source.id, None, decoded.clone())
        .is_err());
    let mut invalid = decoded.clone();
    invalid.records[0].draft.content = r#"{"api_key":"synthetic-fixture-value-1234567890"}"#.into();
    assert!(agent.import_memory(&destination.id, None, invalid).is_err());
    let mut invalid = decoded.clone();
    invalid.version = 999;
    assert!(agent.import_memory(&destination.id, None, invalid).is_err());
    assert!(agent
        .list_memory(&destination.id, None, MemoryFilter::default())
        .unwrap()
        .is_empty());
    let report = agent
        .import_memory(&destination.id, None, decoded.clone())
        .unwrap();
    assert_eq!(report.imported.len(), 1);
    assert!(report.duplicates.is_empty());
    let imported = &report.imported[0];
    assert_eq!(imported.draft, selected.draft);
    assert_eq!(imported.project_id, destination.id);
    assert_eq!(imported.validation, Validation::Unverified);
    assert_eq!(imported.origin.as_ref().unwrap().project_id, source.id);
    assert_eq!(imported.origin.as_ref().unwrap().memory_id, selected.id);
    let duplicate = agent.import_memory(&destination.id, None, decoded).unwrap();
    assert!(duplicate.imported.is_empty());
    assert_eq!(duplicate.duplicates, vec![selected.id]);
    assert!(agent
        .get_memory(&source.id, &imported.origin.as_ref().unwrap().memory_id)
        .is_err());
    assert_eq!(agent.list().unwrap().len(), 1);
    assert!(agent.list_shared_memory().is_err());
}
