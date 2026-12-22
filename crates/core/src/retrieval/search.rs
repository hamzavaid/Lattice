use super::*;
use crate::{
    access::Access,
    index::Confidence,
    memory::{Lifecycle, MemoryFilter, Validation},
    privacy::safe_text,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn fingerprint(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes.as_ref()))
}

fn terms(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn relevance(text: &str, query: &BTreeSet<String>) -> u64 {
    let words = terms(text);
    words.intersection(query).count() as u64
}

pub(super) struct Selection {
    pub response: SearchResponse,
    pub scope: String,
    pub baseline: Option<u64>,
    pub expanded_files: BTreeMap<String, String>,
}

struct Ranking<'a> {
    query: BTreeSet<String>,
    request: &'a SearchRequest,
    identity: String,
    response: SearchResponse,
}

impl Ranking<'_> {
    fn add(&mut self, mut item: ContextItem, matches: u64, priority: u64, warning: bool) {
        if matches == 0 {
            return;
        }
        item.score = priority + matches;
        item.explanation = self
            .request
            .explain
            .then(|| format!("{matches} distinct query terms; priority {priority}"));
        item.reference = fingerprint(
            serde_json::to_vec(&(&self.identity, &item)).expect("serializable retrieval item"),
        );
        if warning {
            self.response.warnings.push(item);
        } else {
            self.response.items.push(item);
        }
    }
}

fn item(kind: ItemKind, id: String, summary: String, provenance: String) -> ContextItem {
    ContextItem {
        reference: String::new(),
        kind,
        id,
        summary,
        provenance,
        score: 0,
        explanation: None,
        compact: false,
        source_path: None,
    }
}

fn guidance(category: Category) -> bool {
    matches!(
        category,
        Category::Constraint
            | Category::Convention
            | Category::Preference
            | Category::Procedure
            | Category::Decision
    )
}

impl Access {
    pub fn search_context(
        &self,
        request: &SearchRequest,
    ) -> Result<SearchResponse, RetrievalError> {
        let mut response = self.select_context(request)?.response;
        for item in response.items.iter_mut().chain(&mut response.warnings) {
            if item.summary.chars().count() > 240 {
                item.summary = item.summary.chars().take(240).collect();
                item.compact = true;
            }
        }
        Ok(response)
    }

    pub(super) fn select_context(
        &self,
        request: &SearchRequest,
    ) -> Result<Selection, RetrievalError> {
        let checkout = self.resolve_for_project(&request.project, &request.root)?;
        if std::fs::canonicalize(&request.root).ok().as_ref() != Some(&checkout.root)
            || request.query.len() > 4096
        {
            return Err(RetrievalError::Invalid);
        }
        safe_text(&request.query)?;
        if let Some(tag) = &request.tag {
            safe_text(tag)?;
        }
        let query = terms(&request.query);
        if query.is_empty() {
            return Err(RetrievalError::Invalid);
        }
        let scope = fingerprint(
            serde_json::to_vec(&(
                &checkout.checkout_id,
                &request.project,
                &request.query,
                request.include_history,
                request.include_global,
                request.explain,
                request.category,
                &request.tag,
                &request.developer_instruction,
            ))
            .map_err(|_| RetrievalError::Invalid)?,
        );
        let mut ranking = Ranking {
            query,
            request,
            identity: format!("{}:{:?}", checkout.checkout_id, checkout.branch),
            response: SearchResponse {
                items: Vec::new(),
                warnings: Vec::new(),
                coverage_complete: true,
                notice: None,
            },
        };
        if let Some(instruction) = &request.developer_instruction {
            self.memory_project(&request.project, true)?;
            safe_text(instruction)?;
            if instruction.trim().is_empty() {
                return Err(RetrievalError::Invalid);
            }
            ranking.add(
                item(
                    ItemKind::DeveloperInstruction,
                    "developer".into(),
                    instruction.clone(),
                    "Developer instruction for this request".into(),
                ),
                1,
                100_000,
                false,
            );
        }
        let branch_root = checkout
            .branch
            .as_ref()
            .filter(|branch| branch.as_str() != "[redacted]")
            .map(|_| checkout.root.as_path());
        let mut project_topics = BTreeSet::new();
        let mut offset = 0;
        loop {
            let memories = self.list_memory(
                &request.project,
                branch_root,
                MemoryFilter {
                    category: request.category,
                    tag: request.tag.clone(),
                    include_history: request.include_history,
                    offset,
                },
            )?;
            let count = memories.len();
            for record in memories {
                let matches = relevance(
                    &format!("{} {}", record.draft.content, record.draft.tags.join(" ")),
                    &ranking.query,
                );
                let verified = record.validation == Validation::Verified
                    && record.lifecycle == Lifecycle::Active;
                if matches > 0 && verified && guidance(record.draft.category) {
                    project_topics.extend(record.draft.tags.iter().cloned());
                }
                let provenance = format!(
                    "project {}; revision {}; {:?}; {:?}; category {:?}; branch {:?}; author {}; actor {}; updated {}; evidence {}",
                    record.project_id,
                    record.version,
                    record.validation,
                    record.lifecycle,
                    record.draft.category,
                    record.branch,
                    record.draft.author,
                    record.actor,
                    record.updated_at,
                    serde_json::to_string(&record.draft.evidence)
                        .map_err(|_| RetrievalError::Invalid)?
                );
                ranking.add(
                    item(
                        ItemKind::Memory,
                        record.id,
                        record.draft.content,
                        provenance,
                    ),
                    matches,
                    if guidance(record.draft.category) {
                        20_000
                    } else {
                        10_000
                    },
                    !verified,
                );
            }
            if count < 1000 {
                break;
            }
            offset += count as u32;
            if offset >= 5000 {
                ranking.response.coverage_complete = false;
                break;
            }
        }
        if request.include_global {
            for record in self.list_shared_memory()? {
                if request
                    .category
                    .is_some_and(|category| category != record.draft.category)
                    || request
                        .tag
                        .as_ref()
                        .is_some_and(|tag| !record.draft.tags.contains(tag))
                    || (guidance(record.draft.category)
                        && record
                            .draft
                            .tags
                            .iter()
                            .any(|tag| project_topics.contains(tag)))
                {
                    continue;
                }
                let matches = relevance(
                    &format!("{} {}", record.draft.content, record.draft.tags.join(" ")),
                    &ranking.query,
                );
                let provenance = format!(
                    "approved shared revision {}; origin project {}; memory {}; author {}; {:?}; approved by {}; approved at {}; evidence {}",
                    record.origin.version,
                    record.origin.project_id,
                    record.origin.memory_id,
                    record.origin.author,
                    record.origin.validation,
                    record.approved_by,
                    record.approved_at,
                    serde_json::to_string(&record.draft.evidence)
                        .map_err(|_| RetrievalError::Invalid)?
                );
                ranking.add(
                    item(
                        ItemKind::GlobalMemory,
                        record.proposal_id,
                        record.draft.content,
                        provenance,
                    ),
                    matches,
                    1000,
                    record.origin.validation != Validation::Verified,
                );
            }
        }
        let manifest = self.index_manifest(&request.project, &checkout.root)?;
        ranking.response.coverage_complete &= manifest.complete;
        let mut baseline = BTreeMap::new();
        let mut files = BTreeMap::new();
        let mut symbols = None;
        match self.index_symbols(&request.project, &checkout.root) {
            Ok(report) => {
                ranking.response.coverage_complete &= report.complete;
                symbols = Some(report);
                for entry in manifest.files {
                    let file = match self.prepare_file(
                        &request.project,
                        &checkout.root.join(&entry.path),
                        false,
                    ) {
                        Ok(file) if fingerprint(&file.text) == entry.fingerprint => file,
                        Ok(_) | Err(AccessError::Privacy(_)) => {
                            ranking.response.coverage_complete = false;
                            continue;
                        }
                        Err(error) => return Err(error.into()),
                    };
                    let path = entry.path.to_string_lossy().into_owned();
                    let matches = relevance(&format!("{path} {}", file.text), &ranking.query);
                    if matches > 0 {
                        baseline.insert(entry.path.clone(), file.text.len() as u64);
                        let (line, excerpt) = file
                            .text
                            .lines()
                            .enumerate()
                            .find(|(_, line)| relevance(line, &ranking.query) > 0)
                            .unwrap_or((0, ""));
                        let mut candidate = item(
                            ItemKind::File,
                            path.clone(),
                            excerpt.to_owned(),
                            format!(
                                "{path}:{}; checkout {}; fingerprint {}",
                                line + 1,
                                checkout.checkout_id,
                                entry.fingerprint
                            ),
                        );
                        candidate.source_path = Some(entry.path.clone());
                        ranking.add(candidate, matches, 100, false);
                    }
                    files.insert(entry.path, (entry.fingerprint, file.text));
                }
            }
            Err(IndexError::Stale) => ranking.response.coverage_complete = false,
            Err(error) => return Err(error.into()),
        }
        if let Some(report) = symbols {
            for symbol in report.symbols {
                let matches = relevance(&symbol.qualified_name, &ranking.query);
                if let Some((hash, text)) = files.get(&symbol.path) {
                    if matches > 0 {
                        baseline.insert(symbol.path.clone(), text.len() as u64);
                        let path = symbol.path.to_string_lossy();
                        let description = text
                            .get(symbol.span.start..symbol.span.end)
                            .unwrap_or(&symbol.name);
                        let mut candidate = item(
                            ItemKind::Symbol,
                            format!("{path}:{}:{}", symbol.qualified_name, symbol.span.start),
                            description.into(),
                            format!(
                                "{path}:{}-{}; fingerprint {hash}",
                                symbol.span.start, symbol.span.end
                            ),
                        );
                        candidate.source_path = Some(symbol.path.clone());
                        ranking.add(candidate, matches, 200, false);
                    }
                }
            }
            for edge in report.relationships {
                let description = format!(
                    "{} {:?} {} ({:?})",
                    edge.source, edge.kind, edge.name, edge.confidence
                );
                let matches = relevance(&description, &ranking.query);
                if let Some((hash, text)) = files.get(&edge.path) {
                    if matches > 0 {
                        baseline.insert(edge.path.clone(), text.len() as u64);
                        let path = edge.path.to_string_lossy();
                        let mut candidate = item(
                            ItemKind::Relationship,
                            format!("{path}:{}", edge.span.start),
                            description,
                            format!(
                                "{path}:{}-{}; fingerprint {hash}",
                                edge.span.start, edge.span.end
                            ),
                        );
                        candidate.source_path = Some(edge.path.clone());
                        ranking.add(
                            candidate,
                            matches,
                            150,
                            edge.confidence != Confidence::Confirmed,
                        );
                    }
                }
            }
        }
        for group in [&mut ranking.response.items, &mut ranking.response.warnings] {
            group.sort_by(|a, b| {
                b.score
                    .cmp(&a.score)
                    .then(a.kind.cmp(&b.kind))
                    .then(a.id.cmp(&b.id))
                    .then(a.reference.cmp(&b.reference))
            });
        }
        ranking.response.notice = if !ranking.response.coverage_complete {
            Some(
                "Coverage is incomplete or stale; synchronize the checkout and review evidence."
                    .into(),
            )
        } else if ranking.response.items.is_empty() && ranking.response.warnings.is_empty() {
            Some("No matching material in the authorized scope.".into())
        } else {
            None
        };
        let live = self.resolve_for_project(&request.project, &checkout.root)?;
        if live.checkout_id != checkout.checkout_id || live.branch != checkout.branch {
            return Err(IndexError::Stale.into());
        }
        let expanded_files = files
            .into_iter()
            .filter(|(path, _)| baseline.contains_key(path))
            .map(|(path, (_, text))| (path.to_string_lossy().into_owned(), text))
            .collect();
        let baseline = (ranking.response.coverage_complete && !baseline.is_empty())
            .then(|| baseline.values().sum());
        Ok(Selection {
            response: ranking.response,
            scope,
            baseline,
            expanded_files,
        })
    }
}
