//! Multi-language structural index contract for issue #23.
use lattice_core::{
    access::Access,
    index::{Confidence, IndexLimits, RelationshipKind, SymbolKind},
};
use std::{fs, path::Path};

#[test]
fn language_analyzers_share_byte_spans_and_isolate_partial_results() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let fixtures = [
        ("a.ts", "// café\nexport type Entry = { value: string };\nexport function shared() {}\nexport class Box { open() {} }\n"),
        ("b.ts", "import { shared as alias } from './a';\nexport function shared() { alias(); }\n"),
        ("main.js", "// π\nimport { missing as alias } from './unavailable.js';\nexport class Runner { run(value) { value.open(); } }\nfunction outer(alias) { function nested() {} alias(); nested(); }\n"),
        ("main.py", "# café\nfrom unavailable import missing as alias\nclass Runner:\n    def run(self, value):\n        value.open()\ndef outer(alias):\n    def nested():\n        return 1\n    alias()\n    return nested()\n"),
        ("broken.ts", "export function broken_marker( {\n"),
        ("notes.txt", "ordinary_search_marker\n"),
    ];
    for (name, source) in fixtures {
        fs::write(root.join(name), source).unwrap();
    }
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

    for (path, name, kind) in [
        ("a.ts", "Entry", SymbolKind::Type),
        ("a.ts", "Box", SymbolKind::Class),
        ("a.ts", "shared", SymbolKind::Function),
        ("b.ts", "shared", SymbolKind::Function),
        ("main.js", "Runner", SymbolKind::Class),
        ("main.js", "nested", SymbolKind::Function),
        ("main.py", "Runner", SymbolKind::Class),
        ("main.py", "nested", SymbolKind::Function),
    ] {
        let symbol = report
            .symbols
            .iter()
            .find(|symbol| {
                symbol.path == Path::new(path) && symbol.name == name && symbol.kind == kind
            })
            .unwrap_or_else(|| panic!("missing {path}:{name}"));
        let disk = fs::read_to_string(root.join(path)).unwrap();
        assert!(disk
            .get(symbol.span.start..symbol.span.end)
            .expect("valid UTF-8 byte span")
            .contains(name));
        if name == "nested" {
            assert!(symbol.qualified_name.contains("outer"));
        }
    }
    let exports: Vec<_> = report
        .symbols
        .iter()
        .filter(|symbol| {
            symbol.name == "shared"
                && (symbol.path == Path::new("a.ts") || symbol.path == Path::new("b.ts"))
        })
        .collect();
    assert_eq!(exports.len(), 2);
    assert_ne!(exports[0].path, exports[1].path);

    for path in ["main.js", "main.py"] {
        let disk = fs::read_to_string(root.join(path)).unwrap();
        assert!(report
            .relationships
            .iter()
            .any(|edge| edge.path == Path::new(path)
                && edge.kind == RelationshipKind::Import
                && edge.confidence == Confidence::Inferred));
        let calls: Vec<_> = report
            .relationships
            .iter()
            .filter(|edge| {
                edge.path == Path::new(path)
                    && edge.kind == RelationshipKind::Call
                    && edge.name == "open"
            })
            .collect();
        assert!(!calls.is_empty(), "{path}: missing dynamic call");
        assert!(calls
            .iter()
            .all(|edge| edge.confidence == Confidence::Inferred));
        assert!(calls.iter().all(|edge| disk
            .get(edge.span.start..edge.span.end)
            .is_some_and(|snippet| snippet.contains("open"))));
        assert!(report
            .relationships
            .iter()
            .any(|edge| edge.path == Path::new(path)
                && edge.kind == RelationshipKind::Call
                && edge.name == "alias"
                && edge.confidence == Confidence::Inferred));
        assert!(report
            .relationships
            .iter()
            .any(|edge| edge.path == Path::new(path)
                && edge.kind == RelationshipKind::Call
                && edge.name == "nested"));
    }
    assert!(report
        .relationships
        .iter()
        .any(|edge| edge.path == Path::new("b.ts") && edge.kind == RelationshipKind::Import));
    for path in ["a.ts", "b.ts", "main.js", "main.py"] {
        assert!(report
            .files
            .iter()
            .any(|file| file.path == Path::new(path) && file.complete));
    }
    assert!(report
        .files
        .iter()
        .any(|file| file.path == Path::new("broken.ts") && !file.complete));
    for (path, query) in [
        ("broken.ts", "broken_marker"),
        ("notes.txt", "ordinary_search_marker"),
    ] {
        assert!(agent
            .search_index(&project.id, &root, query, 10)
            .unwrap()
            .iter()
            .any(|hit| hit.path == Path::new(path)));
    }
}
