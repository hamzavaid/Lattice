//! Authorized, versioned project knowledge.
use crate::{
    access::{Access, AccessError},
    privacy::safe_text,
    store::StoreError,
};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Component, Path};
use thiserror::Error;
use uuid::Uuid;

mod sharing;
mod validation;
pub use sharing::{
    Guidance, ImportReport, Origin, PortableBundle, PortableRecord, PromotionProposal, SharedMemory,
};
pub(crate) use validation::revalidate_index_evidence;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Category {
    Fact,
    Decision,
    Convention,
    Constraint,
    Procedure,
    Issue,
    Solution,
    Preference,
    Summary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lifecycle {
    Active,
    Superseded,
    Archived,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Validation {
    Unverified,
    Verified,
    Stale,
    Conflicted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValidationMethod {
    EvidenceCheck,
    DeveloperConfirmation,
    ConflictReport,
    DeveloperResolution,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceObservation {
    pub source: String,
    pub fingerprint: Option<String>,
    pub revision_matches: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assessment {
    pub method: ValidationMethod,
    pub reason: Option<String>,
    pub observations: Vec<EvidenceObservation>,
    pub actor: String,
    pub time: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub source: String,
    pub revision: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryDraft {
    pub category: Category,
    pub tags: Vec<String>,
    pub content: String,
    pub author: String,
    pub evidence: Vec<Evidence>,
    #[serde(default)]
    pub personal: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub id: String,
    pub project_id: String,
    pub branch: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub actor: String,
    pub draft: MemoryDraft,
    pub lifecycle: Lifecycle,
    pub validation: Validation,
    #[serde(default)]
    pub restored_from: Option<i64>,
    #[serde(default)]
    pub assessment: Option<Assessment>,
    #[serde(default)]
    pub developer_confirmation: Option<Assessment>,
    #[serde(default)]
    pub conflicts: Vec<String>,
    #[serde(default)]
    pub lifecycle_reason: Option<String>,
    #[serde(default)]
    pub origin: Option<Origin>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionConflict {
    pub current: Memory,
    pub proposed: MemoryDraft,
    pub expected: i64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MemoryFilter {
    pub category: Option<Category>,
    pub tag: Option<String>,
    pub include_history: bool,
    pub offset: u32,
}

#[derive(Debug, Error)]
pub enum MemoryError {
    #[error(transparent)]
    Access(#[from] AccessError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("Invalid or unsafe memory input")]
    Invalid,
    #[error("Memory record or revision is unavailable")]
    NotFound,
    #[error("A live branch is required for branch-scoped memory")]
    BranchRequired,
    #[error("Memory revision changed; reconcile against the current version")]
    RevisionConflict(Box<RevisionConflict>),
    #[error("Invalid memory state transition")]
    InvalidTransition,
}

impl From<rusqlite::Error> for MemoryError {
    fn from(error: rusqlite::Error) -> Self {
        StoreError::from(error).into()
    }
}

fn validate_draft(draft: &MemoryDraft) -> Result<(), MemoryError> {
    let fields = [&draft.content, &draft.author]
        .into_iter()
        .chain(&draft.tags)
        .chain(draft.evidence.iter().flat_map(|evidence| {
            std::iter::once(&evidence.source).chain(evidence.revision.iter())
        }));
    for field in fields {
        if field.trim().is_empty() || safe_text(field).is_err() {
            return Err(MemoryError::Invalid);
        }
    }
    Ok(())
}

fn encode(record: &Memory) -> rusqlite::Result<String> {
    serde_json::to_string(record).map_err(|_| rusqlite::Error::InvalidQuery)
}

fn decode(snapshot: String) -> rusqlite::Result<Memory> {
    serde_json::from_str(&snapshot).map_err(|_| rusqlite::Error::InvalidQuery)
}

fn insert_revision(tx: &Transaction<'_>, record: &Memory) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO memory_revisions(memory_id,version,snapshot) VALUES (?1,?2,?3)",
        params![record.id, record.version, encode(record)?],
    )?;
    Ok(())
}

fn history(db: &Connection, id: &str) -> rusqlite::Result<Vec<Memory>> {
    let mut query =
        db.prepare("SELECT snapshot FROM memory_revisions WHERE memory_id=?1 ORDER BY version")?;
    let rows = query.query_map([id], |row| decode(row.get(0)?))?;
    rows.collect()
}

fn current(db: &Connection, id: &str) -> rusqlite::Result<Option<Memory>> {
    db.query_row(
        "SELECT r.snapshot FROM memories m JOIN memory_revisions r
         ON r.memory_id=m.id AND r.version=m.version WHERE m.id=?1",
        [id],
        |row| decode(row.get(0)?),
    )
    .optional()
}

fn revision(db: &Connection, id: &str, version: i64) -> rusqlite::Result<Option<Memory>> {
    db.query_row(
        "SELECT snapshot FROM memory_revisions WHERE memory_id=?1 AND version=?2",
        params![id, version],
        |row| decode(row.get(0)?),
    )
    .optional()
}

fn advance(
    tx: &Transaction<'_>,
    record: &mut Memory,
    actor: String,
    time: i64,
) -> rusqlite::Result<()> {
    let previous = record.version;
    record.version = previous
        .checked_add(1)
        .ok_or(rusqlite::Error::InvalidQuery)?;
    record.actor = actor;
    record.updated_at = time;
    if tx.execute(
        "UPDATE memories SET version=?1 WHERE id=?2 AND version=?3",
        params![record.version, record.id, previous],
    )? != 1
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    insert_revision(tx, record)
}

fn apply_edit(
    tx: &Transaction<'_>,
    mut record: Memory,
    expected: i64,
    draft: MemoryDraft,
    restored_from: Option<i64>,
    actor: String,
    time: i64,
) -> rusqlite::Result<Result<Memory, MemoryError>> {
    if record.version != expected {
        return Ok(Err(MemoryError::RevisionConflict(Box::new(
            RevisionConflict {
                current: record,
                proposed: draft,
                expected,
            },
        ))));
    }
    record.draft = draft;
    record.restored_from = restored_from;
    record.validation = if record.conflicts.is_empty() {
        Validation::Unverified
    } else {
        Validation::Conflicted
    };
    record.assessment = None;
    record.developer_confirmation = None;
    advance(tx, &mut record, actor, time)?;
    Ok(Ok(record))
}

impl Access {
    fn memory_branch(
        &self,
        project: &str,
        checkout: Option<&Path>,
    ) -> Result<Option<String>, MemoryError> {
        checkout
            .map(|path| {
                self.resolve_for_project(project, path)?
                    .branch
                    .filter(|branch| branch != "[redacted]")
                    .ok_or(MemoryError::BranchRequired)
            })
            .transpose()
    }

    pub fn create_memory(
        &self,
        project: &str,
        checkout: Option<&Path>,
        draft: MemoryDraft,
    ) -> Result<Memory, MemoryError> {
        let (store, actor, time) = self.memory_project(project, false)?;
        validate_draft(&draft)?;
        let record = Memory {
            id: Uuid::new_v4().to_string(),
            project_id: project.into(),
            branch: self.memory_branch(project, checkout)?,
            version: 1,
            created_at: time,
            updated_at: time,
            actor,
            draft,
            lifecycle: Lifecycle::Active,
            validation: Validation::Unverified,
            restored_from: None,
            assessment: None,
            developer_confirmation: None,
            conflicts: Vec::new(),
            lifecycle_reason: None,
            origin: None,
        };
        store.write(|tx| {
            tx.execute(
                "INSERT INTO memories(id,version) VALUES (?1,1)",
                [&record.id],
            )?;
            insert_revision(tx, &record)
        })?;
        Ok(record)
    }

    pub fn list_memory(
        &self,
        project: &str,
        checkout: Option<&Path>,
        filter: MemoryFilter,
    ) -> Result<Vec<Memory>, MemoryError> {
        let (store, _, _) = self.memory_project(project, false)?;
        let branch = self.memory_branch(project, checkout)?;
        let category = filter.category.map(|category| format!("{category:?}"));
        Ok(store.read(|db| {
            let mut query = db.prepare(
                "SELECT r.snapshot FROM memories m JOIN memory_revisions r
                 ON r.memory_id=m.id AND r.version=m.version
                 WHERE (json_extract(r.snapshot,'$.branch') IS NULL OR json_extract(r.snapshot,'$.branch')=?1)
                 AND (?2 OR json_extract(r.snapshot,'$.lifecycle')='Active')
                 AND (?3 IS NULL OR json_extract(r.snapshot,'$.draft.category')=?3)
                 AND (?4 IS NULL OR EXISTS(SELECT 1 FROM json_each(r.snapshot,'$.draft.tags') WHERE value=?4))
                 ORDER BY m.id LIMIT 1000 OFFSET ?5",
            )?;
            let rows = query.query_map(params![branch, filter.include_history, category, filter.tag, filter.offset], |row| decode(row.get(0)?))?;
            rows.collect()
        })?)
    }

    pub fn memory_history(&self, project: &str, id: &str) -> Result<Vec<Memory>, MemoryError> {
        let (store, _, _) = self.memory_project(project, false)?;
        let result = store.read(|db| history(db, id))?;
        if result.is_empty() {
            return Err(MemoryError::NotFound);
        }
        Ok(result)
    }

    pub fn get_memory(&self, project: &str, id: &str) -> Result<Memory, MemoryError> {
        let (store, _, _) = self.memory_project(project, false)?;
        store
            .read(|db| current(db, id))?
            .ok_or(MemoryError::NotFound)
    }

    pub fn update_memory(
        &self,
        project: &str,
        id: &str,
        expected: i64,
        draft: MemoryDraft,
    ) -> Result<Memory, MemoryError> {
        let (store, actor, time) = self.memory_project(project, false)?;
        validate_draft(&draft)?;
        store.write(|tx| {
            let Some(record) = current(tx, id)? else {
                return Ok(Err(MemoryError::NotFound));
            };
            apply_edit(tx, record, expected, draft, None, actor, time)
        })?
    }

    pub fn restore_memory(
        &self,
        project: &str,
        id: &str,
        expected: i64,
        version: i64,
        author: &str,
    ) -> Result<Memory, MemoryError> {
        let (store, actor, time) = self.memory_project(project, false)?;
        if author.trim().is_empty() || safe_text(author).is_err() {
            return Err(MemoryError::Invalid);
        }
        store.write(|tx| {
            let (Some(record), Some(old)) = (current(tx, id)?, revision(tx, id, version)?) else {
                return Ok(Err(MemoryError::NotFound));
            };
            let mut draft = old.draft;
            draft.author = author.into();
            if let Err(error) = validate_draft(&draft) {
                return Ok(Err(error));
            }
            apply_edit(tx, record, expected, draft, Some(version), actor, time)
        })?
    }
}
