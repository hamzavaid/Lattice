use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use tree_sitter::{Language, Node, Parser};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SymbolKind {
    Function,
    Method,
    Trait,
    Type,
    Module,
    Class,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Symbol {
    pub name: String,
    pub qualified_name: String,
    pub kind: SymbolKind,
    pub path: PathBuf,
    pub span: Span,
    pub definition: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Confidence {
    Confirmed,
    Inferred,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelationshipKind {
    Import,
    Reference,
    Call,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relationship {
    pub path: PathBuf,
    pub span: Span,
    pub name: String,
    pub source: String,
    pub kind: RelationshipKind,
    pub target: Option<String>,
    pub confidence: Confidence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolFile {
    pub path: PathBuf,
    pub complete: bool,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct SymbolReport {
    pub complete: bool,
    pub symbols: Vec<Symbol>,
    pub relationships: Vec<Relationship>,
    pub files: Vec<SymbolFile>,
}

fn language(path: &Path) -> Option<Language> {
    Some(match path.extension()?.to_str()? {
        "rs" => tree_sitter_rust::LANGUAGE.into(),
        "js" | "jsx" | "mjs" | "cjs" => tree_sitter_javascript::LANGUAGE.into(),
        "ts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        "tsx" => tree_sitter_typescript::LANGUAGE_TSX.into(),
        "py" | "pyi" => tree_sitter_python::LANGUAGE.into(),
        _ => return None,
    })
}

fn span(node: Node<'_>) -> Span {
    Span {
        start: node.start_byte(),
        end: node.end_byte(),
    }
}

fn text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    source.get(node.byte_range()).unwrap_or_default()
}

fn definition(node: Node<'_>, owner: Option<SymbolKind>) -> Option<SymbolKind> {
    Some(match node.kind() {
        "function_item"
        | "function_signature_item"
        | "function_definition"
        | "function_declaration"
        | "generator_function_declaration" => {
            if matches!(
                owner,
                Some(SymbolKind::Class | SymbolKind::Trait | SymbolKind::Type)
            ) {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }
        }
        "method_definition" => SymbolKind::Method,
        "trait_item" => SymbolKind::Trait,
        "struct_item"
        | "enum_item"
        | "union_item"
        | "type_item"
        | "type_alias_declaration"
        | "interface_declaration"
        | "enum_declaration" => SymbolKind::Type,
        "mod_item" | "internal_module" => SymbolKind::Module,
        "class_definition" | "class_declaration" | "abstract_class_declaration" => {
            SymbolKind::Class
        }
        "variable_declarator"
            if node.child_by_field_name("value").is_some_and(|value| {
                matches!(value.kind(), "arrow_function" | "function_expression")
            }) =>
        {
            SymbolKind::Function
        }
        _ => return None,
    })
}

fn edge(
    path: &Path,
    node: Node<'_>,
    name: &str,
    scope: &str,
    kind: RelationshipKind,
) -> Relationship {
    Relationship {
        path: path.to_owned(),
        span: span(node),
        name: name.chars().take(256).collect(),
        source: scope.into(),
        kind,
        target: None,
        confidence: Confidence::Inferred,
    }
}

pub(super) fn analyze(path: &Path, source: &str) -> SymbolReport {
    let Some(language) = language(path) else {
        return SymbolReport::default();
    };
    let mut report = SymbolReport {
        files: vec![SymbolFile {
            path: path.to_owned(),
            complete: false,
        }],
        ..Default::default()
    };
    let mut parser = Parser::new();
    if parser.set_language(&language).is_err() {
        return report;
    }
    parser.set_timeout_micros(250_000);
    let Some(tree) = parser.parse(source, None) else {
        return report;
    };
    if tree.root_node().has_error() {
        return report;
    }
    let root = path.to_string_lossy().into_owned();
    let mut stack = vec![(tree.root_node(), root, None)];
    let mut direct_calls = Vec::new();
    let mut shadowed = BTreeSet::new();
    let mut visited = 0;
    while let Some((node, mut scope, mut owner)) = stack.pop() {
        visited += 1;
        if visited > 30_000 || stack.len() > 30_000 {
            return report;
        }
        if node.kind() == "impl_item" {
            if let Some(name) = node.child_by_field_name("type") {
                let name = text(name, source);
                if name.len() > 256 || scope.len() > 2048 {
                    return report;
                }
                scope = format!("{scope}::{name}");
                owner = Some(SymbolKind::Type);
            }
        }
        if let Some(kind) = definition(node, owner) {
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = text(name_node, source);
                if name.len() <= 256 && scope.len() <= 2048 {
                    scope = format!("{scope}::{name}");
                    report.symbols.push(Symbol {
                        name: name.into(),
                        qualified_name: scope.clone(),
                        kind,
                        path: path.to_owned(),
                        span: span(name_node),
                        definition: span(node),
                    });
                    owner = Some(kind);
                }
            }
        }
        match node.kind() {
            "use_declaration" | "import_statement" | "import_from_statement" => {
                report.relationships.push(edge(
                    path,
                    node,
                    text(node, source),
                    &scope,
                    RelationshipKind::Import,
                ));
            }
            "call_expression" | "call" => {
                if let Some(function) = node.child_by_field_name("function") {
                    let direct = function.kind() == "identifier";
                    let name = function
                        .child_by_field_name("field")
                        .or_else(|| function.child_by_field_name("property"))
                        .or_else(|| function.child_by_field_name("attribute"))
                        .or_else(|| function.child_by_field_name("name"))
                        .unwrap_or(function);
                    if direct && path.extension().is_some_and(|ext| ext == "rs") {
                        direct_calls.push((report.relationships.len(), scope.clone()));
                    }
                    report.relationships.push(edge(
                        path,
                        name,
                        text(name, source),
                        &scope,
                        RelationshipKind::Call,
                    ));
                }
            }
            "let_declaration" | "parameter" | "closure_parameters" => {
                // Local bindings may shadow a callable. Be conservative even across scopes.
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    if matches!(
                        child.kind(),
                        "identifier" | "mutable_pattern" | "reference_pattern" | "tuple_pattern"
                    ) {
                        shadowed.extend(
                            text(child, source)
                                .split(|c: char| !c.is_alphanumeric() && c != '_')
                                .map(str::to_owned),
                        );
                    }
                }
            }
            "identifier" | "type_identifier" | "field_identifier" | "property_identifier" => {
                if node.end_byte() - node.start_byte() <= 256 {
                    report.relationships.push(edge(
                        path,
                        node,
                        text(node, source),
                        &scope,
                        RelationshipKind::Reference,
                    ));
                }
            }
            _ => {}
        }
        let mut cursor = node.walk();
        let children: Vec<_> = node.named_children(&mut cursor).collect();
        for child in children.into_iter().rev() {
            stack.push((child, scope.clone(), owner));
        }
    }
    for (index, scope) in direct_calls {
        let call = &mut report.relationships[index];
        if shadowed.contains(&call.name) {
            continue;
        }
        let module = scope
            .rsplit_once("::")
            .map_or(scope.as_str(), |(parent, _)| parent);
        let mut candidates = report.symbols.iter().filter(|symbol| {
            symbol.kind == SymbolKind::Function
                && symbol.name == call.name
                && symbol
                    .qualified_name
                    .rsplit_once("::")
                    .is_some_and(|(parent, _)| parent == module)
        });
        if let Some(candidate) = candidates.next() {
            if candidates.next().is_none() {
                call.confidence = Confidence::Confirmed;
                call.target = Some(candidate.qualified_name.clone());
            }
        }
    }
    report.files[0].complete = true;
    report.complete = true;
    report
}
