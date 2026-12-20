//! Revision contract for issue #17.
use lattice_core::{
    access::Access,
    memory::{Category, MemoryDraft, MemoryError, Validation},
};
use std::{
    fs,
    sync::{Arc, Barrier},
    thread,
};

fn draft(author: &str, content: &str) -> MemoryDraft {
    MemoryDraft {
        category: Category::Fact,
        tags: vec![],
        content: content.into(),
        author: author.into(),
        evidence: vec![],
        personal: false,
    }
}

#[test]
fn concurrent_edits_reconcile_and_restore_without_losing_history() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let project = developer.register(&[root]).unwrap();
    let original = developer
        .create_memory(&project.id, None, draft("Original", "Original claim"))
        .unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let writers: Vec<_> = [("Alice", "Alice edit"), ("Bob", "Bob edit")]
        .into_iter()
        .map(|(author, content)| {
            let grant = developer
                .grant(std::slice::from_ref(&project.id), false)
                .unwrap();
            let profile = profile.clone();
            let project = project.id.clone();
            let id = original.id.clone();
            let barrier = barrier.clone();
            thread::spawn(move || {
                let access = Access::open(&profile, &grant.token).unwrap();
                barrier.wait();
                access.update_memory(&project, &id, 1, draft(author, content))
            })
        })
        .collect();
    let mut winner = None;
    let mut loser = None;
    for writer in writers {
        match writer.join().unwrap() {
            Ok(memory) => {
                assert!(winner.replace(memory).is_none());
            }
            Err(MemoryError::RevisionConflict(conflict)) => {
                assert!(loser.replace(conflict).is_none());
            }
            Err(error) => panic!("unexpected edit error: {error}"),
        }
    }
    let winner = winner.unwrap();
    let loser = loser.unwrap();
    assert_eq!(winner.version, 2);
    assert_eq!(loser.current, winner);
    assert_ne!(loser.proposed.author, winner.draft.author);
    let reconciled = developer
        .update_memory(
            &project.id,
            &original.id,
            2,
            draft(
                "Reconciler",
                &format!("{} and {}", winner.draft.content, loser.proposed.content),
            ),
        )
        .unwrap();
    assert_eq!(reconciled.version, 3);
    assert!(matches!(
        developer.restore_memory(&project.id, &original.id, 2, 1, "Restorer"),
        Err(MemoryError::RevisionConflict(_))
    ));
    let restored = developer
        .restore_memory(&project.id, &original.id, 3, 1, "Restorer")
        .unwrap();
    assert_eq!(restored.version, 4);
    assert_eq!(restored.draft.content, original.draft.content);
    assert_eq!(restored.draft.author, "Restorer");
    assert_eq!(restored.validation, Validation::Unverified);
    assert_eq!(
        developer.memory_history(&project.id, &original.id).unwrap(),
        vec![original, winner, reconciled, restored]
    );
}
