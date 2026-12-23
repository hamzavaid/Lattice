use super::{search::Selection, *};
use crate::access::Access;
use rusqlite::{params, OptionalExtension};
use std::{collections::BTreeSet, time::Instant};

fn account(response: &mut ContextResponse) -> bool {
    // A UTF-8 byte estimate is conservative for ordinary byte-based tokenizers.
    // Count the entire compact JSON representation, including the count itself.
    loop {
        let length = serde_json::to_vec(response)
            .expect("serializable response")
            .len();
        if length == response.tokens.estimated {
            return length <= response.tokens.budget;
        }
        response.tokens.estimated = length;
    }
}

fn assemble(
    search: SearchResponse,
    invalidated: Vec<String>,
    budget: usize,
) -> Result<ContextResponse, RetrievalError> {
    let mut response = ContextResponse {
        items: Vec::new(),
        warnings: Vec::new(),
        invalidated,
        coverage_complete: search.coverage_complete,
        notice: search.notice,
        omitted: search.items.len() + search.warnings.len(),
        warnings_omitted: search.warnings.len(),
        tokens: TokenEstimate {
            budget,
            estimated: 0,
            method: "Conservative UTF-8 JSON byte estimate; tokenizer unknown",
        },
    };
    if !account(&mut response) {
        return Err(RetrievalError::Budget);
    }
    for (warning, candidates) in [(true, search.warnings), (false, search.items)] {
        for mut item in candidates {
            let group = if warning {
                &mut response.warnings
            } else {
                &mut response.items
            };
            group.push(item.clone());
            response.omitted -= 1;
            if warning {
                response.warnings_omitted -= 1;
            }
            if account(&mut response) {
                continue;
            }
            let group = if warning {
                &mut response.warnings
            } else {
                &mut response.items
            };
            group.pop();
            item.summary = item.summary.chars().take(120).collect::<String>();
            item.compact = true;
            group.push(item);
            if !account(&mut response) {
                let group = if warning {
                    &mut response.warnings
                } else {
                    &mut response.items
                };
                group.pop();
                response.omitted += 1;
                if warning {
                    response.warnings_omitted += 1;
                }
                account(&mut response);
            }
        }
    }
    Ok(response)
}

fn references(response: &ContextResponse) -> BTreeSet<String> {
    response
        .items
        .iter()
        .chain(&response.warnings)
        .map(|item| item.reference.clone())
        .collect()
}

fn record_metrics(
    store: &crate::store::Store,
    principal: &str,
    response: &ContextResponse,
    skipped: u64,
    baseline: Option<u64>,
    start: Instant,
) {
    // Reporting failure must not prevent returning the assembled response.
    let elapsed = start.elapsed().as_micros().min(i64::MAX as u128) as u64;
    let _ = store.write(|tx| {
        let bytes = response.tokens.estimated as u64;
        let delta = baseline.map(|base| base as i64 - bytes as i64);
        tx.execute(
            "INSERT INTO retrieval_metrics VALUES(?1,1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(principal) DO UPDATE SET
             responses=responses+1,response_bytes=response_bytes+excluded.response_bytes,
             skipped_repeats=skipped_repeats+excluded.skipped_repeats,
             baseline_tokens=CASE WHEN excluded.baseline_tokens IS NULL THEN baseline_tokens ELSE coalesce(baseline_tokens,0)+excluded.baseline_tokens END,
             baseline_responses=baseline_responses+excluded.baseline_responses,
             estimated_tokens_avoided=CASE WHEN excluded.estimated_tokens_avoided IS NULL THEN estimated_tokens_avoided ELSE coalesce(estimated_tokens_avoided,0)+excluded.estimated_tokens_avoided END,
             elapsed_micros=elapsed_micros+excluded.elapsed_micros",
            params![principal, bytes, skipped, baseline, u64::from(baseline.is_some()), delta, elapsed],
        )?;
        Ok(())
    });
}

impl Access {
    pub fn with_retrieval_budget(mut self, budget: usize) -> Self {
        self.retrieval_budget = budget;
        self
    }

    pub fn retrieve_context(
        &self,
        request: &ContextRequest,
    ) -> Result<ContextResponse, RetrievalError> {
        let start = Instant::now();
        let Selection {
            mut response,
            scope,
            baseline,
            ..
        } = self.select_context(&request.search)?;
        let budget = request.budget.unwrap_or(self.retrieval_budget);
        let (store, principal) = self.retrieval_store()?;
        let (assembled, skipped) = store.write(|tx| {
            let active: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM credentials WHERE id=?1 AND revoked=0 AND (expires_at IS NULL OR expires_at>?2))",
                params![principal, self.current_time()], |row| row.get(0),
            )?;
            if !active {
                return Ok(Err(AccessError::Denied.into()));
            }
            let prior: Option<String> = tx.query_row(
                "SELECT references_json FROM retrieval_delivery WHERE principal=?1 AND scope=?2",
                params![principal, scope], |row| row.get(0),
            ).optional()?;
            let prior: BTreeSet<String> = match prior {
                Some(json) => serde_json::from_str(&json).map_err(|_| rusqlite::Error::InvalidQuery)?,
                None => BTreeSet::new(),
            };
            let current: BTreeSet<String> = response.items.iter().chain(&response.warnings)
                .map(|item| item.reference.clone()).collect();
            let invalidated = prior.difference(&current).cloned().collect();
            let mut retained: BTreeSet<String> = prior.intersection(&current).cloned().collect();
            let skipped = if request.mode == DeliveryMode::Incremental {
                response.items.retain(|item| !retained.contains(&item.reference));
                response.warnings.retain(|item| !retained.contains(&item.reference));
                retained.len() as u64
            } else { 0 };
            let assembled = match assemble(response, invalidated, budget) {
                Ok(result) => result,
                Err(error) => return Ok(Err(error)),
            };
            retained.extend(references(&assembled));
            let encoded = serde_json::to_string(&retained).map_err(|_| rusqlite::Error::InvalidQuery)?;
            tx.execute(
                "INSERT INTO retrieval_delivery(principal,scope,references_json) VALUES(?1,?2,?3)
                 ON CONFLICT(principal,scope) DO UPDATE SET references_json=excluded.references_json",
                params![principal, scope, encoded],
            )?;
            Ok(Ok((assembled, skipped)))
        })??;
        record_metrics(store, &principal, &assembled, skipped, baseline, start);
        Ok(assembled)
    }

    pub fn expand_context(
        &self,
        search: &SearchRequest,
        reference: &str,
        budget: usize,
    ) -> Result<ContextResponse, RetrievalError> {
        let start = Instant::now();
        let Selection {
            response: mut result,
            expanded_files,
            ..
        } = self.select_context(search)?;
        result.items.retain(|item| item.reference == reference);
        result.warnings.retain(|item| item.reference == reference);
        if result.items.is_empty() && result.warnings.is_empty() {
            return Err(RetrievalError::ReferenceUnavailable);
        }
        let baseline = result
            .items
            .iter()
            .chain(&result.warnings)
            .find_map(|item| item.source_path.as_ref())
            .and_then(|path| expanded_files.get(path.to_string_lossy().as_ref()))
            .map(|text| text.len() as u64);
        for item in &mut result.items {
            if item.kind == ItemKind::File {
                if let Some(text) = expanded_files.get(&item.id) {
                    item.summary = text.clone();
                }
            }
        }
        let response = assemble(result, Vec::new(), budget)?;
        if response.omitted > 0
            || response
                .items
                .iter()
                .chain(&response.warnings)
                .any(|item| item.compact)
        {
            return Err(RetrievalError::Budget);
        }
        if let Ok((store, principal)) = self.retrieval_store() {
            record_metrics(store, &principal, &response, 0, baseline, start);
        }
        Ok(response)
    }

    pub fn retrieval_metrics(&self) -> Result<RetrievalMetrics, RetrievalError> {
        let (store, principal) = self.retrieval_store()?;
        Ok(store.read(|db| {
            db.query_row(
                "SELECT responses,response_bytes,skipped_repeats,baseline_tokens,baseline_responses,estimated_tokens_avoided,elapsed_micros
                 FROM retrieval_metrics WHERE principal=?1", [&principal], |row| {
                    Ok(RetrievalMetrics {
                        responses: row.get(0)?,
                        response_bytes: row.get(1)?,
                        skipped_repeats: row.get(2)?,
                        baseline_tokens: row.get(3)?,
                        baseline_responses: row.get(4)?,
                        estimated_tokens_avoided: row.get(5)?,
                        elapsed_micros: row.get(6)?,
                        ..Default::default()
                    })
                },
            ).optional()
        })?.unwrap_or_default())
    }
}
