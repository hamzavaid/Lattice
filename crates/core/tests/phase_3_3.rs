//! Rust structural index contract for issue #22.
use lattice_core::{
    access::Access,
    index::{Confidence, IndexLimits, RelationshipKind, SymbolKind},
};
use std::{fs, path::Path};

#[test]
fn rust_symbols_keep_scopes_byte_spans_and_uncertain_references() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let source = r#"// π — deliberately preceding byte offsets
mod inner {
    pub trait Worker { fn work(&self); }
    pub struct First;
    pub struct Second;
    impl First { pub fn work(&self) {} }
    impl Second { pub fn work(&self) {} }
    pub fn helper() {}
    pub fn caller() { helper(); }
}
use inner::helper as alias;
fn invoke<T: inner::Worker>(value: T) { value.work(); alias(); }
"#;
    fs::write(root.join("lib.rs"), source).unwrap();
    fs::write(root.join("broken.rs"), "fn broken_marker( {\n").unwrap();
    let profile = temp.path().join("profile");
    let key = Access::initialize(&profile).unwrap();
    let developer = Access::open(&profile, &key).unwrap();
    let project = developer.register(&[root.clone()]).unwrap();
    let grant = developer
        .grant(std::slice::from_ref(&project.id), false)
        .unwrap();
    let agent = Access::open(&profile, &grant.token).unwrap();

    agent
        .rebuild_index(&project.id, &root, IndexLimits::default(), |_| true)
        .unwrap();
    let report = agent.index_symbols(&project.id, &root).unwrap();
    for (name, kind) in [
        ("inner", SymbolKind::Module),
        ("Worker", SymbolKind::Trait),
        ("First", SymbolKind::Type),
        ("Second", SymbolKind::Type),
        ("helper", SymbolKind::Function),
        ("caller", SymbolKind::Function),
    ] {
        let symbol = report
            .symbols
            .iter()
            .find(|symbol| symbol.name == name && symbol.kind == kind)
            .unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(symbol.path, Path::new("lib.rs"));
        let snippet = source
            .get(symbol.span.start..symbol.span.end)
            .expect("valid UTF-8 byte span");
        assert!(snippet.contains(name), "{name}: {snippet:?}");
    }
    let methods: Vec<_> = report
        .symbols
        .iter()
        .filter(|symbol| symbol.name == "work" && symbol.kind == SymbolKind::Method)
        .collect();
    let first = methods
        .iter()
        .find(|symbol| symbol.qualified_name.contains("First"))
        .unwrap();
    let second = methods
        .iter()
        .find(|symbol| symbol.qualified_name.contains("Second"))
        .unwrap();
    assert_ne!(first.qualified_name, second.qualified_name);
    assert_ne!(first.span.start, second.span.start);
    assert!(source
        .get(first.span.start..first.span.end)
        .unwrap()
        .contains("work"));
    assert!(source
        .get(second.span.start..second.span.end)
        .unwrap()
        .contains("work"));

    assert!(report.relationships.iter().any(|edge| edge.name == "helper"
        && edge.kind == RelationshipKind::Call
        && edge.confidence == Confidence::Confirmed
        && edge
            .target
            .as_deref()
            .is_some_and(|target| target.ends_with("helper"))));
    assert!(report
        .relationships
        .iter()
        .any(|edge| edge.kind == RelationshipKind::Import
            && edge.path == Path::new("lib.rs")
            && source
                .get(edge.span.start..edge.span.end)
                .is_some_and(|snippet| snippet.contains("helper") || snippet.contains("alias"))));
    let dynamic: Vec<_> = report
        .relationships
        .iter()
        .filter(|edge| edge.name == "work" && edge.kind == RelationshipKind::Call)
        .collect();
    assert!(!dynamic.is_empty());
    assert!(dynamic
        .iter()
        .all(|edge| edge.confidence == Confidence::Inferred));
    assert!(dynamic.iter().all(|edge| edge
        .target
        .as_deref()
        .is_none_or(|target| !target.contains("First") && !target.contains("Second"))));

    assert!(report
        .files
        .iter()
        .any(|file| file.path == Path::new("lib.rs") && file.complete));
    assert!(report
        .files
        .iter()
        .any(|file| file.path == Path::new("broken.rs") && !file.complete));
    assert!(agent
        .search_index(&project.id, &root, "broken_marker", 10)
        .unwrap()
        .iter()
        .any(|hit| hit.path == Path::new("broken.rs")));
    assert!(agent.index_symbols(&project.id, temp.path()).is_err());
}
