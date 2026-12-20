use super::*;

const PORTABLE_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub project_id: String,
    pub memory_id: String,
    pub version: i64,
    pub branch: Option<String>,
    pub actor: String,
    pub author: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub lifecycle: Lifecycle,
    pub validation: Validation,
    pub imported_from: Option<Box<Origin>>,
}

impl Origin {
    fn from_memory(record: &Memory) -> Self {
        Self {
            project_id: record.project_id.clone(),
            memory_id: record.id.clone(),
            version: record.version,
            branch: record.branch.clone(),
            actor: record.actor.clone(),
            author: record.draft.author.clone(),
            created_at: record.created_at,
            updated_at: record.updated_at,
            lifecycle: record.lifecycle,
            validation: record.validation,
            imported_from: record.origin.clone().map(Box::new),
        }
    }

    fn validate(&self) -> Result<(), MemoryError> {
        let mut origin = Some(self);
        let mut depth = 0;
        while let Some(item) = origin {
            depth += 1;
            if depth > 16
                || item.version < 1
                || item.author.trim().is_empty()
                || safe_text(&item.author).is_err()
                || [&item.project_id, &item.memory_id, &item.actor]
                    .iter()
                    .any(|id| {
                        !Uuid::parse_str(id).is_ok_and(|value| value.to_string() == id.as_str())
                    })
                || item
                    .branch
                    .as_ref()
                    .is_some_and(|branch| branch.trim().is_empty() || safe_text(branch).is_err())
            {
                return Err(MemoryError::Invalid);
            }
            origin = item.imported_from.as_deref();
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortableRecord {
    pub origin: Origin,
    pub draft: MemoryDraft,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortableBundle {
    pub version: u32,
    pub records: Vec<PortableRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportReport {
    pub imported: Vec<Memory>,
    pub duplicates: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromotionProposal {
    pub id: String,
    pub memory_id: String,
    pub version: i64,
    pub proposed_by: String,
    pub proposed_at: i64,
    pub rejection_reason: Option<String>,
    pub rejected_by: Option<String>,
    pub rejected_at: Option<i64>,
    pub approved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedMemory {
    pub proposal_id: String,
    pub origin: Origin,
    pub draft: MemoryDraft,
    pub approved_by: String,
    pub approved_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Guidance {
    DeveloperInstruction(String),
    Project(Vec<Memory>),
    Global(Vec<SharedMemory>),
    None,
}

fn proposal_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PromotionProposal> {
    Ok(PromotionProposal {
        id: row.get(0)?,
        memory_id: row.get(1)?,
        version: row.get(2)?,
        proposed_by: row.get(3)?,
        proposed_at: row.get(4)?,
        rejection_reason: row.get(5)?,
        rejected_by: row.get(6)?,
        rejected_at: row.get(7)?,
        approved: false,
    })
}

const PROPOSAL_COLUMNS: &str =
    "id,memory_id,version,proposed_by,proposed_at,rejection_reason,rejected_by,rejected_at";

fn proposal(db: &Connection, id: &str) -> rusqlite::Result<Option<PromotionProposal>> {
    db.query_row(
        &format!("SELECT {PROPOSAL_COLUMNS} FROM promotion_proposals WHERE id=?1"),
        [id],
        proposal_row,
    )
    .optional()
}

fn shared_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SharedMemory> {
    serde_json::from_str(&row.get::<_, String>(0)?).map_err(|_| rusqlite::Error::InvalidQuery)
}

fn approved(db: &Connection, id: &str) -> rusqlite::Result<Option<SharedMemory>> {
    db.query_row(
        "SELECT snapshot FROM shared_memories WHERE proposal_id=?1 AND revoked_at IS NULL",
        [id],
        shared_row,
    )
    .optional()
}

fn ever_approved(db: &Connection, id: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM shared_memories WHERE proposal_id=?1)",
        [id],
        |row| row.get(0),
    )
}

fn shareable(record: &Memory) -> Result<(), MemoryError> {
    if record.draft.personal
        || record.lifecycle != Lifecycle::Active
        || !record.conflicts.is_empty()
    {
        return Err(MemoryError::InvalidTransition);
    }
    validate_draft(&record.draft)?;
    Origin::from_memory(record).validate()
}

impl Access {
    pub fn propose_promotion(
        &self,
        project: &str,
        id: &str,
        version: i64,
    ) -> Result<PromotionProposal, MemoryError> {
        let (store, actor, time) = self.memory_project(project, false)?;
        store.write(|tx| {
            let Some(record) = current(tx, id)? else {
                return Ok(Err(MemoryError::NotFound));
            };
            if record.version != version {
                return Ok(Err(MemoryError::InvalidTransition));
            }
            if let Err(error) = shareable(&record) {
                return Ok(Err(error));
            }
            let proposal = PromotionProposal {
                id: Uuid::new_v4().to_string(),
                memory_id: id.into(),
                version,
                proposed_by: actor,
                proposed_at: time,
                rejection_reason: None,
                rejected_by: None,
                rejected_at: None,
                approved: false,
            };
            tx.execute(
                "INSERT INTO promotion_proposals(id,memory_id,version,proposed_by,proposed_at)
                 VALUES (?1,?2,?3,?4,?5)",
                params![
                    proposal.id,
                    proposal.memory_id,
                    proposal.version,
                    proposal.proposed_by,
                    proposal.proposed_at
                ],
            )?;
            Ok(Ok(proposal))
        })?
    }

    pub fn list_promotion_proposals(
        &self,
        project: &str,
    ) -> Result<Vec<PromotionProposal>, MemoryError> {
        let (store, _, _) = self.memory_project(project, true)?;
        let (global, _, _) = self.memory_global(true)?;
        let mut proposals = store.read(|db| {
            let mut query = db.prepare(&format!(
                "SELECT {PROPOSAL_COLUMNS} FROM promotion_proposals ORDER BY proposed_at,id"
            ))?;
            let rows = query.query_map([], proposal_row)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        })?;
        for proposal in &mut proposals {
            proposal.approved = global.read(|db| ever_approved(db, &proposal.id))?;
        }
        Ok(proposals)
    }

    pub fn approve_promotion(
        &self,
        project: &str,
        id: &str,
        reviewed_version: i64,
    ) -> Result<SharedMemory, MemoryError> {
        let (store, _, _) = self.memory_project(project, true)?;
        let (global, actor, time) = self.memory_global(true)?;
        // The project transaction excludes edits and rejection while the global
        // store records the sole durable approval. Retrying is idempotent.
        store.write(|tx| {
            let Some(proposal) = proposal(tx, id)? else {
                return Ok(Err(MemoryError::NotFound));
            };
            if proposal.version != reviewed_version || proposal.rejected_at.is_some() {
                return Ok(Err(MemoryError::InvalidTransition));
            }
            let result = global.write(|global_tx| {
                if let Some(existing) = approved(global_tx, id)? {
                    return Ok(Ok(existing));
                }
                if ever_approved(global_tx, id)? {
                    return Ok(Err(MemoryError::InvalidTransition));
                }
                let Some(record) = current(tx, &proposal.memory_id)? else {
                    return Ok(Err(MemoryError::NotFound));
                };
                if record.version != reviewed_version {
                    return Ok(Err(MemoryError::InvalidTransition));
                }
                if let Err(error) = shareable(&record) {
                    return Ok(Err(error));
                }
                let shared = SharedMemory {
                    proposal_id: id.into(),
                    origin: Origin::from_memory(&record),
                    draft: record.draft,
                    approved_by: actor,
                    approved_at: time,
                };
                let snapshot = serde_json::to_string(&shared).map_err(|_| rusqlite::Error::InvalidQuery)?;
                if global_tx.execute(
                    "INSERT INTO shared_memories(proposal_id,source_project,source_memory,source_version,snapshot)
                     VALUES (?1,?2,?3,?4,?5)
                     ON CONFLICT(source_project,source_memory,source_version) DO NOTHING",
                    params![id, project, shared.origin.memory_id, reviewed_version, snapshot],
                )? != 1 {
                    return Ok(Err(MemoryError::InvalidTransition));
                }
                Ok(Ok(shared))
            });
            Ok(result.map_err(MemoryError::from).and_then(|value| value))
        })?
    }

    pub fn reject_promotion(
        &self,
        project: &str,
        id: &str,
        reason: &str,
    ) -> Result<(), MemoryError> {
        let (store, actor, time) = self.memory_project(project, true)?;
        let (global, _, _) = self.memory_global(true)?;
        if reason.trim().is_empty() || safe_text(reason).is_err() {
            return Err(MemoryError::Invalid);
        }
        store.write(|tx| {
            match global.read(|db| ever_approved(db, id)) {
                Ok(false) => {}
                Ok(true) => return Ok(Err(MemoryError::InvalidTransition)),
                Err(error) => return Ok(Err(error.into())),
            }
            if tx.execute(
                "UPDATE promotion_proposals SET rejection_reason=?1,rejected_by=?2,rejected_at=?3
                 WHERE id=?4 AND rejected_at IS NULL",
                params![reason, actor, time, id],
            )? != 1
            {
                return Ok(Err(MemoryError::InvalidTransition));
            }
            Ok(Ok(()))
        })?
    }

    pub fn revoke_shared_memory(&self, id: &str, reason: &str) -> Result<(), MemoryError> {
        let (global, actor, time) = self.memory_global(true)?;
        if reason.trim().is_empty() || safe_text(reason).is_err() {
            return Err(MemoryError::Invalid);
        }
        let changed = global.write(|tx| tx.execute("UPDATE shared_memories SET revoked_by=?1,revoked_at=?2,revocation_reason=?3 WHERE proposal_id=?4 AND revoked_at IS NULL", params![actor, time, reason, id]))?;
        if changed != 1 {
            return Err(MemoryError::NotFound);
        }
        Ok(())
    }

    pub fn list_shared_memory(&self) -> Result<Vec<SharedMemory>, MemoryError> {
        let (global, _, _) = self.memory_global(false)?;
        Ok(global.read(|db| {
            let mut query = db.prepare("SELECT snapshot FROM shared_memories WHERE revoked_at IS NULL ORDER BY proposal_id")?;
            let rows = query.query_map([], shared_row)?;
            rows.collect()
        })?)
    }

    pub fn export_memory(
        &self,
        project: &str,
        ids: &[String],
        include_personal: bool,
    ) -> Result<PortableBundle, MemoryError> {
        let (store, _, _) = self.memory_project(project, include_personal)?;
        if ids.len() > 1000 {
            return Err(MemoryError::Invalid);
        }
        let records = store.read(|db| {
            let mut records = Vec::new();
            for id in ids {
                let Some(record) = current(db, id)? else {
                    return Ok(Err(MemoryError::NotFound));
                };
                if record.draft.personal && !include_personal {
                    continue;
                }
                let origin = Origin::from_memory(&record);
                if let Err(error) = validate_draft(&record.draft).and_then(|_| origin.validate()) {
                    return Ok(Err(error));
                }
                records.push(PortableRecord {
                    origin,
                    draft: record.draft,
                });
            }
            Ok(Ok(records))
        })??;
        Ok(PortableBundle {
            version: PORTABLE_VERSION,
            records,
        })
    }

    pub fn import_memory(
        &self,
        project: &str,
        checkout: Option<&Path>,
        bundle: PortableBundle,
    ) -> Result<ImportReport, MemoryError> {
        let (store, actor, time) = self.memory_project(
            project,
            bundle.records.iter().any(|record| record.draft.personal),
        )?;
        if bundle.version != PORTABLE_VERSION || bundle.records.len() > 1000 {
            return Err(MemoryError::Invalid);
        }
        let branch = self.memory_branch(project, checkout)?;
        for record in &bundle.records {
            validate_draft(&record.draft)?;
            record.origin.validate()?;
        }
        Ok(store.write(|tx| {
            let mut report = ImportReport { imported: Vec::new(), duplicates: Vec::new() };
            for portable in bundle.records {
                let origin = portable.origin;
                let duplicate: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM memory_imports WHERE source_project=?1 AND source_memory=?2)
                     OR (?1=?3 AND EXISTS(SELECT 1 FROM memories WHERE id=?2))",
                    params![origin.project_id, origin.memory_id, project],
                    |row| row.get(0),
                )?;
                if duplicate {
                    report.duplicates.push(origin.memory_id);
                    continue;
                }
                let memory = Memory {
                    id: Uuid::new_v4().to_string(),
                    project_id: project.into(),
                    branch: branch.clone(),
                    version: 1,
                    created_at: time,
                    updated_at: time,
                    actor: actor.clone(),
                    draft: portable.draft,
                    lifecycle: origin.lifecycle,
                    validation: Validation::Unverified,
                    restored_from: None,
                    assessment: None,
                    developer_confirmation: None,
                    conflicts: Vec::new(),
                    lifecycle_reason: None,
                    origin: Some(origin.clone()),
                };
                tx.execute("INSERT INTO memories(id,version) VALUES (?1,1)", [&memory.id])?;
                insert_revision(tx, &memory)?;
                tx.execute("INSERT INTO memory_imports(source_project,source_memory,local_memory) VALUES (?1,?2,?3)", params![origin.project_id, origin.memory_id, memory.id])?;
                report.imported.push(memory);
            }
            Ok(report)
        })?)
    }

    pub fn resolve_guidance(
        &self,
        project: &str,
        checkout: Option<&Path>,
        topic: &str,
        developer_instruction: Option<&str>,
    ) -> Result<Guidance, MemoryError> {
        if let Some(instruction) = developer_instruction {
            self.memory_project(project, true)?;
            if instruction.trim().is_empty() || safe_text(instruction).is_err() {
                return Err(MemoryError::Invalid);
            }
            return Ok(Guidance::DeveloperInstruction(instruction.into()));
        }
        let conventions = self.list_memory(
            project,
            checkout,
            MemoryFilter {
                category: Some(Category::Convention),
                tag: Some(topic.into()),
                ..Default::default()
            },
        )?;
        if !conventions.is_empty() {
            return Ok(Guidance::Project(conventions));
        }
        let global: Vec<_> = self
            .list_shared_memory()?
            .into_iter()
            .filter(|record| record.draft.tags.iter().any(|tag| tag == topic))
            .collect();
        if global.is_empty() {
            Ok(Guidance::None)
        } else {
            Ok(Guidance::Global(global))
        }
    }
}
