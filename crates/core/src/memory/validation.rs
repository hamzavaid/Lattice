use super::*;

fn reason_text(reason: &str) -> Result<(), MemoryError> {
    if reason.trim().is_empty() || safe_text(reason).is_err() {
        return Err(MemoryError::Invalid);
    }
    Ok(())
}

fn stale_revision(record: Memory, expected: i64) -> MemoryError {
    MemoryError::RevisionConflict(Box::new(RevisionConflict {
        proposed: record.draft.clone(),
        current: record,
        expected,
    }))
}

fn assessment(
    method: ValidationMethod,
    reason: Option<String>,
    observations: Vec<EvidenceObservation>,
    actor: &str,
    time: i64,
) -> Assessment {
    Assessment {
        method,
        reason,
        observations,
        actor: actor.into(),
        time,
    }
}

impl Access {
    pub fn check_memory_evidence(
        &self,
        project: &str,
        id: &str,
        expected: i64,
        checkout: &Path,
    ) -> Result<Memory, MemoryError> {
        let (store, actor, time) = self.memory_project(project, false)?;
        let selected = self.resolve_for_project(project, checkout)?;
        let record = store
            .read(|db| current(db, id))?
            .ok_or(MemoryError::NotFound)?;
        if record.version != expected {
            return Err(stale_revision(record, expected));
        }
        if record.branch.is_some() && record.branch != selected.branch {
            return Err(MemoryError::InvalidTransition);
        }
        let head = crate::project::git(&selected.root, &["rev-parse", "--verify", "HEAD"])
            .ok()
            .flatten();
        let mut observations = Vec::new();
        for evidence in &record.draft.evidence {
            let relative = Path::new(&evidence.source);
            let fingerprint = if relative
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
            {
                self.prepare_file(project, &selected.root.join(relative), false)
                    .ok()
                    .map(|file| format!("{:x}", Sha256::digest(file.text.as_bytes())))
            } else {
                None
            };
            let revision_matches = evidence
                .revision
                .as_ref()
                .map(|revision| head.as_ref() == Some(revision));
            observations.push(EvidenceObservation {
                source: evidence.source.clone(),
                fingerprint,
                revision_matches,
            });
        }
        let prior = record
            .assessment
            .as_ref()
            .map(|value| value.observations.as_slice())
            .unwrap_or_default();
        let changed = observations.iter().any(|observation| {
            observation.fingerprint.is_none() || observation.revision_matches == Some(false)
        }) || (!prior.is_empty() && prior != observations)
            || (record.validation == Validation::Verified
                && prior.is_empty()
                && !observations.is_empty()
                && observations
                    .iter()
                    .any(|observation| observation.revision_matches != Some(true)));
        store.write(|tx| {
            let Some(mut current) = current(tx, id)? else {
                return Ok(Err(MemoryError::NotFound));
            };
            if current.version != expected {
                return Ok(Err(stale_revision(current, expected)));
            }
            if changed && current.validation != Validation::Conflicted {
                current.validation = Validation::Stale;
                current.developer_confirmation = None;
            }
            current.assessment = Some(assessment(
                ValidationMethod::EvidenceCheck,
                None,
                observations,
                &actor,
                time,
            ));
            current.restored_from = None;
            advance(tx, &mut current, actor, time)?;
            Ok(Ok(current))
        })?
    }

    pub fn confirm_memory(
        &self,
        project: &str,
        id: &str,
        expected: i64,
        reason: Option<&str>,
    ) -> Result<Memory, MemoryError> {
        let (store, actor, time) = self.memory_project(project, true)?;
        if let Some(reason) = reason {
            reason_text(reason)?;
        }
        store.write(|tx| {
            let Some(mut record) = current(tx, id)? else {
                return Ok(Err(MemoryError::NotFound));
            };
            if record.version != expected {
                return Ok(Err(stale_revision(record, expected)));
            }
            if !record.conflicts.is_empty() {
                return Ok(Err(MemoryError::InvalidTransition));
            }
            let observations = record
                .assessment
                .take()
                .map(|value| value.observations)
                .unwrap_or_default();
            record.validation = Validation::Verified;
            record.assessment = Some(assessment(
                ValidationMethod::DeveloperConfirmation,
                reason.map(str::to_owned),
                observations,
                &actor,
                time,
            ));
            record.developer_confirmation = record.assessment.clone();
            record.restored_from = None;
            advance(tx, &mut record, actor, time)?;
            Ok(Ok(record))
        })?
    }

    pub fn set_memory_lifecycle(
        &self,
        project: &str,
        id: &str,
        expected: i64,
        lifecycle: Lifecycle,
        reason: &str,
    ) -> Result<Memory, MemoryError> {
        let (store, actor, time) = self.memory_project(project, true)?;
        reason_text(reason)?;
        store.write(|tx| {
            let Some(mut record) = current(tx, id)? else {
                return Ok(Err(MemoryError::NotFound));
            };
            if record.version != expected {
                return Ok(Err(stale_revision(record, expected)));
            }
            record.lifecycle = lifecycle;
            record.lifecycle_reason = Some(reason.into());
            record.restored_from = None;
            advance(tx, &mut record, actor, time)?;
            Ok(Ok(record))
        })?
    }

    pub fn link_memory_conflict(
        &self,
        project: &str,
        left: (&str, i64),
        right: (&str, i64),
        reason: &str,
    ) -> Result<(Memory, Memory), MemoryError> {
        self.change_conflict(project, left, right, reason, false)
    }

    pub fn resolve_memory_conflict(
        &self,
        project: &str,
        winner: (&str, i64),
        loser: (&str, i64),
        reason: &str,
    ) -> Result<(Memory, Memory), MemoryError> {
        self.change_conflict(project, winner, loser, reason, true)
    }

    fn change_conflict(
        &self,
        project: &str,
        left: (&str, i64),
        right: (&str, i64),
        reason: &str,
        resolve: bool,
    ) -> Result<(Memory, Memory), MemoryError> {
        let (store, actor, time) = self.memory_project(project, resolve)?;
        reason_text(reason)?;
        if left.0 == right.0 {
            return Err(MemoryError::InvalidTransition);
        }
        store.write(|tx| {
            let (Some(mut a), Some(mut b)) = (current(tx, left.0)?, current(tx, right.0)?) else {
                return Ok(Err(MemoryError::NotFound));
            };
            if a.version != left.1 {
                return Ok(Err(stale_revision(a, left.1)));
            }
            if b.version != right.1 {
                return Ok(Err(stale_revision(b, right.1)));
            }
            if a.branch.is_some() && b.branch.is_some() && a.branch != b.branch {
                return Ok(Err(MemoryError::InvalidTransition));
            }
            let linked = a.conflicts.contains(&b.id) && b.conflicts.contains(&a.id);
            if resolve != linked {
                return Ok(Err(MemoryError::InvalidTransition));
            }
            let method = if resolve {
                a.conflicts.retain(|id| id != &b.id);
                b.conflicts.retain(|id| id != &a.id);
                b.lifecycle = Lifecycle::Superseded;
                b.lifecycle_reason = Some(reason.into());
                ValidationMethod::DeveloperResolution
            } else {
                a.conflicts.push(b.id.clone());
                b.conflicts.push(a.id.clone());
                ValidationMethod::ConflictReport
            };
            for record in [&mut a, &mut b] {
                record.validation = if record.conflicts.is_empty() {
                    Validation::Unverified
                } else {
                    Validation::Conflicted
                };
                let observations = record
                    .assessment
                    .take()
                    .map(|value| value.observations)
                    .unwrap_or_default();
                record.assessment = Some(assessment(
                    method,
                    Some(reason.into()),
                    observations,
                    &actor,
                    time,
                ));
                record.developer_confirmation = None;
                record.restored_from = None;
                advance(tx, record, actor.clone(), time)?;
            }
            Ok(Ok((a, b)))
        })?
    }
}
