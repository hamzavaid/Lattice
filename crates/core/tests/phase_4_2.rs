//! Provenance-inclusive budgets and scoped expansion contract for #26.
use lattice_core::{
    access::Access,
    index::IndexLimits,
    memory::{Category, MemoryDraft},
    retrieval::{ContextRequest, SearchRequest},
};
use std::fs;

#[test]
fn estimated_budget_bounds_the_serialized_response_and_expansion_checks_scope() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let project = developer.register(std::slice::from_ref(&root)).unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();
    let draft = MemoryDraft {
        category: Category::Fact,
        tags: vec![],
        content: format!(
            "contextneedle {}",
            "\u{03bb}\u{00e9} Unicode detail ".repeat(150)
        ),
        author: "Fixture author".into(),
        evidence: vec![],
        personal: false,
    };
    let memory = developer
        .create_memory(&project.id, None, draft.clone())
        .unwrap();
    let memory = developer
        .confirm_memory(&project.id, &memory.id, memory.version, None)
        .unwrap();
    agent
        .rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    let search = SearchRequest {
        project: project.id.clone(),
        root: root.clone(),
        query: "contextneedle".into(),
        ..Default::default()
    };
    let default = agent
        .retrieve_context(&ContextRequest {
            search: search.clone(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(default.tokens.budget, 4000);
    assert!(serde_json::to_vec(&default).unwrap().len() <= default.tokens.estimated);
    assert!(default.tokens.estimated <= 4000);

    let compact = agent
        .retrieve_context(&ContextRequest {
            search: search.clone(),
            budget: Some(1600),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(compact.tokens.budget, 1600);
    assert!(serde_json::to_vec(&compact).unwrap().len() <= compact.tokens.estimated);
    assert!(compact.tokens.estimated <= 1600);
    let reference = &compact
        .items
        .iter()
        .find(|item| item.id == memory.id)
        .unwrap()
        .reference;
    let expanded = agent.expand_context(&search, reference, 20_000).unwrap();
    assert!(expanded
        .items
        .iter()
        .any(|item| item.id == memory.id && item.summary.contains(&draft.content)));
    assert!(serde_json::to_vec(&expanded).unwrap().len() <= expanded.tokens.estimated);
    assert!(expanded.tokens.estimated <= 20_000);
    assert!(agent
        .retrieve_context(&ContextRequest {
            search: search.clone(),
            budget: Some(1),
            ..Default::default()
        })
        .is_err());

    let outsider = developer.grant(&[], true).unwrap();
    let outsider = Access::open(&profile, &outsider.token).unwrap();
    assert!(outsider.expand_context(&search, reference, 20_000).is_err());
    let mut revised = draft;
    revised.content = "contextneedle revised statement".into();
    developer
        .update_memory(&project.id, &memory.id, memory.version, revised)
        .unwrap();
    assert!(agent.expand_context(&search, reference, 20_000).is_err());
}
