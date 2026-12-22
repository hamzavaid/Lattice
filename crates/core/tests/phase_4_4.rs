//! Local, deduplicated retrieval metrics contract for #28.
use lattice_core::{
    access::Access,
    index::IndexLimits,
    retrieval::{ContextRequest, DeliveryMode, SearchRequest},
};
use std::fs;

fn clock() -> i64 {
    1234
}

#[test]
fn aggregate_metrics_count_each_eligible_file_once_and_label_missing_baselines() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let source = "fn metricsneedle() {}\nfn other() { metricsneedle(); }\n";
    fs::write(root.join("lib.rs"), source).unwrap();
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open_with_clock(&profile, &key, clock).unwrap();
    let project = developer.register(std::slice::from_ref(&root)).unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let empty_grant = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let agent = Access::open_with_clock(&profile, &grant.token, clock).unwrap();
    let other = Access::open_with_clock(&profile, &empty_grant.token, clock).unwrap();
    agent
        .rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    let search = SearchRequest {
        project: project.id.clone(),
        root: root.clone(),
        query: "metricsneedle".into(),
        ..Default::default()
    };
    let request = ContextRequest {
        search: search.clone(),
        budget: Some(4000),
        mode: DeliveryMode::Incremental,
    };
    let response = agent.retrieve_context(&request).unwrap();
    assert!(response.items.len() + response.warnings.len() >= 2);
    let metrics = agent.retrieval_metrics().unwrap();
    assert_eq!(metrics.responses, 1);
    assert_eq!(
        metrics.response_bytes,
        serde_json::to_vec(&response).unwrap().len() as u64
    );
    assert_eq!(metrics.baseline_tokens, Some(source.len() as u64));
    assert_eq!(
        metrics.estimated_tokens_avoided,
        Some(source.len() as i64 - response.tokens.estimated as i64)
    );
    assert!(metrics.estimated_tokens_avoided.unwrap() < 0);
    agent.retrieve_context(&request).unwrap();
    let repeated = agent.retrieval_metrics().unwrap();
    assert_eq!(repeated.responses, 2);
    assert!(repeated.skipped_repeats > 0);
    assert_eq!(other.retrieval_metrics().unwrap().responses, 0);
    let mut empty = request;
    empty.search.query = "unmatchedfixtureword".into();
    other.retrieve_context(&empty).unwrap();
    let missing = other.retrieval_metrics().unwrap();
    assert_eq!(missing.baseline_tokens, None);
    assert_eq!(missing.estimated_tokens_avoided, None);
    let serialized = serde_json::to_string(&repeated).unwrap();
    assert!(!serialized.contains("metricsneedle"));
    assert!(!serialized.contains("lib.rs"));
}
