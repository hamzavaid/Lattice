//! Rebuildable, checkout-scoped index. Source excerpts are read from disk.
mod git;
mod symbols;

pub use git::{Commit, GitChange, GitStatus, History};
pub use symbols::{
    Confidence, Relationship, RelationshipKind, Span, Symbol, SymbolFile, SymbolKind, SymbolReport,
};

use crate::{
    access::{Access, AccessError},
    privacy::{self, PrivacyError},
    project::{Checkout, ProjectError},
    store::{Store, StoreError},
};
use cap_fs_ext::DirExt;
use cap_std::fs::Dir;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};
use thiserror::Error;

const MAX_FILES: usize = 4096;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_RESULT_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum IndexError {
    #[error(transparent)]
    Access(#[from] AccessError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Privacy(#[from] PrivacyError),
    #[error(transparent)]
    Project(#[from] ProjectError),
    #[error("Invalid index request")]
    Invalid,
    #[error("Index is incomplete or stale; synchronize the checkout")]
    Stale,
    #[error("Another synchronization published a newer generation; retry")]
    Concurrent,
    #[error(transparent)]
    Memory(#[from] crate::memory::MemoryError),
}

impl From<rusqlite::Error> for IndexError {
    fn from(error: rusqlite::Error) -> Self {
        StoreError::from(error).into()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct IndexLimits {
    pub max_files: usize,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for IndexLimits {
    fn default() -> Self {
        Self {
            max_files: MAX_FILES,
            max_file_bytes: MAX_FILE_BYTES,
            max_total_bytes: MAX_BYTES,
        }
    }
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct ScanProgress {
    pub visited: usize,
    pub reindexed: usize,
    pub bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct ScanReport {
    pub cancelled: bool,
    pub reindexed: usize,
    pub complete: bool,
    pub generation: u64,
    pub visited: usize,
    pub skipped: Vec<SkippedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkipReason {
    Excluded,
    Sensitive,
    Unsupported,
    Unavailable,
    Limit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedFile {
    pub path: PathBuf,
    pub reason: SkipReason,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexedFile {
    pub path: PathBuf,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndexManifest {
    pub generation: u64,
    pub complete: bool,
    pub files: Vec<IndexedFile>,
    pub skipped: Vec<SkippedFile>,
    pub last_successful_sync: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TextMatch {
    pub path: PathBuf,
    pub line: usize,
}

#[derive(Debug, Serialize)]
pub struct SearchReport {
    pub matches: Vec<TextMatch>,
    pub complete: bool,
    pub truncated: bool,
}

impl std::ops::Deref for SearchReport {
    type Target = [TextMatch];
    fn deref(&self) -> &Self::Target {
        &self.matches
    }
}

#[derive(Debug, Serialize)]
pub struct Excerpt {
    pub text: String,
    pub uncommitted: bool,
    pub git_available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    bytes: u64,
    modified: u128,
    identity: String,
}

fn stamp(file: &fs::File) -> Option<Stamp> {
    let meta = file.metadata().ok()?;
    Some(Stamp {
        bytes: meta.len(),
        modified: meta
            .modified()
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_nanos(),
        identity: crate::project::file_identity(file).ok()?.0,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    stamp: Stamp,
    file: IndexedFile,
    terms: BTreeMap<String, Vec<usize>>,
    symbols: SymbolReport,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Snapshot {
    generation: u64,
    complete: bool,
    branch: Option<String>,
    revision: Option<String>,
    entries: BTreeMap<PathBuf, Entry>,
    skipped: Vec<SkippedFile>,
    last_successful_sync: Option<i64>,
}

impl Snapshot {
    fn manifest(&self, complete: bool) -> IndexManifest {
        IndexManifest {
            generation: self.generation,
            complete,
            files: self
                .entries
                .values()
                .map(|entry| entry.file.clone())
                .collect(),
            skipped: self.skipped.clone(),
            last_successful_sync: self.last_successful_sync,
        }
    }
}

pub(super) fn relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty())
}

fn postings(text: &str) -> Option<BTreeMap<String, Vec<usize>>> {
    let mut terms = BTreeMap::<String, Vec<usize>>::new();
    let mut count = 0;
    for (line, content) in text.lines().enumerate() {
        for word in words(content) {
            count += 1;
            if count > 50_000 {
                return None;
            }
            let lines = terms.entry(hash(word)).or_default();
            if lines.last() != Some(&(line + 1)) {
                lines.push(line + 1);
            }
        }
    }
    Some(terms)
}

fn safe_path(path: &Path) -> bool {
    relative(path)
        && path
            .to_str()
            .is_some_and(|path| privacy::safe_text(path).is_ok())
}

fn skip_reason(error: PrivacyError) -> SkipReason {
    match error {
        PrivacyError::Excluded => SkipReason::Excluded,
        PrivacyError::Sensitive => SkipReason::Sensitive,
        PrivacyError::UnsupportedContent => SkipReason::Unsupported,
        PrivacyError::Unavailable => SkipReason::Unavailable,
    }
}

struct Inventory {
    paths: BTreeSet<PathBuf>,
    skipped: Vec<SkippedFile>,
    complete: bool,
}

fn inventory(
    checkout: &Checkout,
    identity: &str,
    data_root: &Path,
    limit: usize,
) -> Result<Inventory, IndexError> {
    let dir = Dir::open_ambient_dir(&checkout.root, cap_std::ambient_authority())
        .map_err(|_| PrivacyError::Unavailable)?;
    if crate::project::file_identity(
        &dir.try_clone()
            .map_err(|_| PrivacyError::Unavailable)?
            .into_std_file(),
    )?
    .0 != identity
    {
        return Err(PrivacyError::Unavailable.into());
    }
    let mut result = Inventory {
        paths: BTreeSet::new(),
        skipped: Vec::new(),
        complete: true,
    };
    let root_dir = dir.try_clone().map_err(|_| PrivacyError::Unavailable)?;
    let profile = fs::canonicalize(data_root).map_err(|_| PrivacyError::Unavailable)?;
    let mut stack = vec![(PathBuf::new(), dir)];
    let mut visited = 0;
    while let Some((prefix, dir)) = stack.pop() {
        let Ok(entries) = dir.entries() else {
            result.complete = false;
            result.skipped.push(SkippedFile {
                path: prefix,
                reason: SkipReason::Unavailable,
            });
            continue;
        };
        for entry in entries {
            if visited >= limit.saturating_mul(4).min(MAX_FILES * 4) || result.paths.len() >= limit
            {
                result.complete = false;
                return Ok(result);
            }
            visited += 1;
            let Ok(entry) = entry else {
                result.complete = false;
                continue;
            };
            let path = prefix.join(entry.file_name());
            if !safe_path(&path) {
                result.complete = false;
                continue;
            }
            if privacy::hard_excluded(&path)
                || privacy::soft_excluded(&path)
                || checkout.root.join(&path).starts_with(&profile)
            {
                result.skipped.push(SkippedFile {
                    path,
                    reason: SkipReason::Excluded,
                });
                continue;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => {
                    match privacy::ignored(&checkout.root, &path, &root_dir, true) {
                        Ok(true) => result.skipped.push(SkippedFile {
                            path,
                            reason: SkipReason::Excluded,
                        }),
                        Ok(false) if stack.len() >= 256 || path.components().count() > 64 => {
                            result.complete = false;
                            result.skipped.push(SkippedFile {
                                path,
                                reason: SkipReason::Limit,
                            });
                        }
                        Ok(false) => match dir.open_dir_nofollow(entry.file_name()) {
                            Ok(child) => stack.push((path, child)),
                            Err(_) => {
                                result.complete = false;
                                result.skipped.push(SkippedFile {
                                    path,
                                    reason: SkipReason::Unavailable,
                                });
                            }
                        },
                        Err(_) => {
                            result.complete = false;
                            result.skipped.push(SkippedFile {
                                path,
                                reason: SkipReason::Unavailable,
                            });
                        }
                    }
                }
                Ok(kind) if kind.is_file() => {
                    result.paths.insert(path);
                }
                Ok(kind) if kind.is_symlink() => result.skipped.push(SkippedFile {
                    path,
                    reason: SkipReason::Excluded,
                }),
                _ => {
                    result.complete = false;
                    result.skipped.push(SkippedFile {
                        path,
                        reason: SkipReason::Unavailable,
                    });
                }
            }
        }
    }
    Ok(result)
}

fn load(store: &Store, checkout: &Checkout) -> Result<(Snapshot, bool), IndexError> {
    let row: Option<(String, bool)> = store.read(|db| {
        db.query_row(
            "SELECT snapshot,incomplete FROM checkout_indexes WHERE checkout_id=?1",
            [&checkout.checkout_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
    })?;
    match row {
        Some((data, incomplete)) => Ok((
            serde_json::from_str(&data).map_err(|_| StoreError::Corrupt)?,
            incomplete,
        )),
        None => Ok((Snapshot::default(), true)),
    }
}

fn eligible(
    checkout: &Checkout,
    identity: &str,
    data_root: &Path,
    path: &Path,
) -> Result<fs::File, PrivacyError> {
    let (actual, file, _) = privacy::eligible_file(
        &checkout.root,
        identity,
        &checkout.root.join(path),
        data_root,
        false,
    )?;
    if actual != path {
        return Err(PrivacyError::Unavailable);
    }
    Ok(file)
}

impl Access {
    fn index_checkout(&self, project: &str, root: &Path) -> Result<Checkout, IndexError> {
        let checkout = self.resolve_for_project(project, root)?;
        if fs::canonicalize(root).ok().as_ref() != Some(&checkout.root) {
            return Err(IndexError::Invalid);
        }
        Ok(checkout)
    }

    pub fn rebuild_index(
        &self,
        project: &str,
        root: &Path,
        limits: IndexLimits,
        progress: impl FnMut(&ScanProgress) -> bool,
    ) -> Result<ScanReport, IndexError> {
        self.scan_index(project, root, limits, progress, false)
    }

    pub fn sync_index(
        &self,
        project: &str,
        root: &Path,
        limits: IndexLimits,
        progress: impl FnMut(&ScanProgress) -> bool,
    ) -> Result<ScanReport, IndexError> {
        self.scan_index(project, root, limits, progress, true)
    }

    fn scan_index(
        &self,
        project: &str,
        root: &Path,
        limits: IndexLimits,
        mut progress: impl FnMut(&ScanProgress) -> bool,
        incremental: bool,
    ) -> Result<ScanReport, IndexError> {
        let checkout = self.index_checkout(project, root)?;
        let (identity, data_root) = self.index_location(&checkout)?;
        let (store, actor, time) = self.memory_project(project, false)?;
        let (prior, _) = load(&store, &checkout)?;
        let mut state = ScanProgress::default();
        let mut cancelled = !progress(&state);
        let mut next = Snapshot {
            generation: prior.generation + 1,
            branch: checkout.branch.clone(),
            revision: git::head(&checkout),
            complete: true,
            last_successful_sync: prior.last_successful_sync,
            ..Default::default()
        };
        let initial_inventory = if cancelled {
            Inventory {
                paths: BTreeSet::new(),
                skipped: Vec::new(),
                complete: false,
            }
        } else {
            inventory(
                &checkout,
                &identity,
                &data_root,
                limits.max_files.min(MAX_FILES),
            )?
        };
        next.complete = initial_inventory.complete;
        next.skipped = initial_inventory.skipped;
        let mut retained_bytes = 0;
        for path in initial_inventory.paths {
            if cancelled {
                break;
            }
            state.visited += 1;
            let result = (|| {
                let file =
                    eligible(&checkout, &identity, &data_root, &path).map_err(skip_reason)?;
                let before = stamp(&file).ok_or(SkipReason::Unavailable)?;
                if before.bytes > limits.max_file_bytes.min(MAX_FILE_BYTES) {
                    return Err(SkipReason::Unsupported);
                }
                if state.bytes.saturating_add(before.bytes) > limits.max_total_bytes.min(MAX_BYTES)
                {
                    return Err(SkipReason::Limit);
                }
                state.bytes += before.bytes;
                if incremental {
                    if let Some(entry) = prior
                        .entries
                        .get(&path)
                        .filter(|entry| entry.stamp == before)
                    {
                        return Ok(entry.clone());
                    }
                }
                let safe =
                    privacy::read_safe_file(path.clone(), file, false).map_err(skip_reason)?;
                let after = eligible(&checkout, &identity, &data_root, &path)
                    .ok()
                    .and_then(|file| stamp(&file));
                if after.as_ref() != Some(&before) {
                    return Err(SkipReason::Unavailable);
                }
                let terms = postings(&safe.text).ok_or(SkipReason::Limit)?;
                state.reindexed += 1;
                Ok(Entry {
                    stamp: before,
                    file: IndexedFile {
                        path: path.clone(),
                        fingerprint: hash(&safe.text),
                    },
                    terms,
                    symbols: symbols::analyze(&path, &safe.text),
                })
            })();
            match result {
                Ok(entry) => {
                    let size = serde_json::to_vec(&entry)
                        .map_err(|_| IndexError::Invalid)?
                        .len();
                    retained_bytes += size;
                    if retained_bytes > MAX_RESULT_BYTES {
                        next.complete = false;
                        next.skipped.push(SkippedFile {
                            path,
                            reason: SkipReason::Limit,
                        });
                        break;
                    }
                    next.entries.insert(path, entry);
                }
                Err(reason) => {
                    if matches!(reason, SkipReason::Unavailable | SkipReason::Limit) {
                        next.complete = false;
                    }
                    next.skipped.push(SkippedFile { path, reason });
                }
            }
            cancelled = !progress(&state);
        }
        // Recheck the authorization and live branch immediately before publication.
        let current = self.index_checkout(project, root)?;
        if current.checkout_id != checkout.checkout_id
            || current.branch != next.branch
            || git::head(&current) != next.revision
        {
            next.complete = false;
        }
        if next.complete && !cancelled {
            // A scan callback or another editor may change files already processed.
            // Validate the manifest again before making the generation visible.
            let after = inventory(
                &checkout,
                &identity,
                &data_root,
                limits.max_files.min(MAX_FILES),
            )?;
            let known: BTreeSet<_> = next
                .entries
                .keys()
                .chain(next.skipped.iter().map(|skip| &skip.path))
                .collect();
            next.complete = after.complete
                && after.paths.iter().all(|path| known.contains(path))
                && next.entries.iter().all(|(path, entry)| {
                    eligible(&checkout, &identity, &data_root, path)
                        .ok()
                        .and_then(|file| stamp(&file))
                        .as_ref()
                        == Some(&entry.stamp)
                });
        }
        next.skipped.sort_by(|a, b| a.path.cmp(&b.path));
        if next.complete && !cancelled {
            next.last_successful_sync = Some(time);
        }
        let serialized = serde_json::to_string(&next).map_err(|_| IndexError::Invalid)?;
        let preserve =
            cancelled || serialized.len() > MAX_RESULT_BYTES || (!next.complete && prior.complete);
        let snapshot = if preserve { &prior } else { &next };
        let data = if preserve {
            serde_json::to_string(&prior).map_err(|_| IndexError::Invalid)?
        } else {
            serialized
        };
        let published = store.write(|tx| {
            let generation = tx.query_row("SELECT generation FROM checkout_indexes WHERE checkout_id=?1", [&checkout.checkout_id], |row| row.get::<_, u64>(0)).optional()?.unwrap_or(0);
            if generation != prior.generation { return Ok(false); }
            tx.execute(
                "INSERT INTO checkout_indexes(checkout_id,generation,snapshot,incomplete) VALUES(?1,?2,?3,?4)
                 ON CONFLICT(checkout_id) DO UPDATE SET generation=excluded.generation,snapshot=excluded.snapshot,incomplete=excluded.incomplete",
                params![checkout.checkout_id, snapshot.generation, data, preserve],
            )?;
            if !preserve && next.complete {
                crate::memory::revalidate_index_evidence(tx, &actor, time, checkout.branch.as_deref(), next.revision.as_deref(),
                    &prior.entries.iter().map(|(path, entry)| (path.clone(), entry.file.fingerprint.clone())).collect(),
                    &next.entries.iter().map(|(path, entry)| (path.clone(), entry.file.fingerprint.clone())).collect(),
                    prior.revision != next.revision)?;
            }
            Ok(true)
        })?;
        if !published {
            return Err(IndexError::Concurrent);
        }
        Ok(ScanReport {
            cancelled,
            reindexed: state.reindexed,
            complete: !preserve && next.complete,
            generation: snapshot.generation,
            visited: state.visited,
            skipped: next.skipped.clone(),
        })
    }

    fn index_snapshot(
        &self,
        project: &str,
        root: &Path,
    ) -> Result<(Checkout, Snapshot, bool), IndexError> {
        let checkout = self.index_checkout(project, root)?;
        let (identity, data_root) = self.index_location(&checkout)?;
        let (store, _, _) = self.memory_project(project, false)?;
        let (snapshot, incomplete) = load(&store, &checkout)?;
        let mut fresh = !incomplete
            && snapshot.branch == checkout.branch
            && snapshot.revision == git::head(&checkout);
        if fresh && snapshot.complete {
            let inventory = inventory(&checkout, &identity, &data_root, MAX_FILES)?;
            fresh = inventory.complete;
            let known: BTreeSet<_> = snapshot
                .entries
                .keys()
                .chain(snapshot.skipped.iter().map(|skip| &skip.path))
                .collect();
            if inventory.paths.iter().any(|path| !known.contains(path)) {
                fresh = false;
            }
            // Previously skipped files may become eligible through edits or policy changes.
            for path in inventory
                .paths
                .iter()
                .filter(|path| !snapshot.entries.contains_key(*path))
            {
                if let Ok(file) = eligible(&checkout, &identity, &data_root, path) {
                    if privacy::read_safe_file(path.clone(), file, false).is_ok() {
                        fresh = false;
                        break;
                    }
                }
            }
        }
        if fresh {
            for (path, entry) in &snapshot.entries {
                if eligible(&checkout, &identity, &data_root, path)
                    .ok()
                    .and_then(|file| stamp(&file))
                    .as_ref()
                    != Some(&entry.stamp)
                {
                    fresh = false;
                    break;
                }
            }
        }
        Ok((checkout, snapshot, fresh))
    }

    pub fn index_manifest(&self, project: &str, root: &Path) -> Result<IndexManifest, IndexError> {
        let (_, snapshot, fresh) = self.index_snapshot(project, root)?;
        Ok(snapshot.manifest(fresh && snapshot.complete))
    }

    pub fn search_index(
        &self,
        project: &str,
        root: &Path,
        query: &str,
        limit: usize,
    ) -> Result<SearchReport, IndexError> {
        if query.trim().is_empty() || query.len() > 1024 {
            return Err(IndexError::Invalid);
        }
        let (_, snapshot, fresh) = self.index_snapshot(project, root)?;
        if !fresh {
            return Err(IndexError::Stale);
        }
        let keys: Vec<_> = words(query).map(hash).collect();
        let mut matches = Vec::new();
        for (path, entry) in snapshot.entries {
            if keys.iter().any(|key| !entry.terms.contains_key(key)) {
                continue;
            }
            let safe = self.prepare_file(project, &root.join(&path), false)?;
            if hash(&safe.text) != entry.file.fingerprint {
                return Err(IndexError::Stale);
            }
            for (line, content) in safe.text.lines().enumerate() {
                if content.contains(query) {
                    if matches.len() >= limit.min(1000) {
                        return Ok(SearchReport {
                            matches,
                            complete: snapshot.complete,
                            truncated: true,
                        });
                    }
                    matches.push(TextMatch {
                        path: path.clone(),
                        line: line + 1,
                    });
                }
            }
        }
        Ok(SearchReport {
            matches,
            complete: snapshot.complete,
            truncated: false,
        })
    }

    pub fn index_excerpt(
        &self,
        project: &str,
        root: &Path,
        path: &Path,
        line: usize,
    ) -> Result<Excerpt, IndexError> {
        let checkout = self.index_checkout(project, root)?;
        if !relative(path) || line == 0 {
            return Err(IndexError::Invalid);
        }
        let file = self.prepare_file(project, &checkout.root.join(path), false)?;
        if file.relative_path != path {
            return Err(IndexError::Invalid);
        }
        let text = file
            .text
            .lines()
            .nth(line - 1)
            .ok_or(IndexError::Invalid)?
            .chars()
            .take(4096)
            .collect();
        let status = git::status(&checkout);
        let uncommitted =
            status.available && status.changes.iter().any(|change| change.path == path);
        Ok(Excerpt {
            text,
            uncommitted,
            git_available: status.available,
        })
    }

    pub fn index_symbols(&self, project: &str, root: &Path) -> Result<SymbolReport, IndexError> {
        let (_, snapshot, fresh) = self.index_snapshot(project, root)?;
        if !fresh {
            return Err(IndexError::Stale);
        }
        let mut report = SymbolReport {
            complete: snapshot.complete,
            ..Default::default()
        };
        for (path, entry) in snapshot.entries {
            if entry.symbols.files.is_empty() {
                continue;
            }
            let safe = self.prepare_file(project, &root.join(path), false)?;
            if hash(&safe.text) != entry.file.fingerprint {
                return Err(IndexError::Stale);
            }
            report.symbols.extend(entry.symbols.symbols);
            report.relationships.extend(entry.symbols.relationships);
            report.files.extend(entry.symbols.files);
            report.complete &= entry.symbols.complete;
        }
        Ok(report)
    }
}
