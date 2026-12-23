//! Persistent agent identities and checkout-scoped session briefings.
use super::*;
use crate::memory::{Category, Memory, MemoryError, MemoryFilter};

#[derive(Debug, Clone, Serialize)]
pub struct AgentIdentity {
    pub id: String,
    pub display_name: String,
}

#[derive(Debug, Serialize)]
pub struct SessionPeer {
    pub session_id: String,
    pub agent_id: String,
    pub display_name: String,
    pub checkout_id: String,
    pub observed_at: i64,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct IndexHealth {
    pub generation: u64,
    pub complete: bool,
    pub last_successful_sync: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct SessionBriefing {
    pub session_id: String,
    pub agent_id: String,
    pub checkout: Checkout,
    pub branch: Option<String>,
    pub peers: Vec<SessionPeer>,
    pub peers_truncated: bool,
    pub constraints: Vec<Memory>,
    pub constraints_truncated: bool,
    pub index_health: Option<IndexHealth>,
    pub coordination_available: bool,
}

#[derive(Debug, Error)]
pub enum SessionError {
    #[error(transparent)]
    Access(#[from] AccessError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Memory(#[from] MemoryError),
}

impl Access {
    pub fn create_agent(&self, display_name: &str) -> Result<AgentIdentity, AccessError> {
        let principal = self.authorize("create_agent", true, false)?;
        if display_name.trim().is_empty()
            || display_name.len() > 256
            || display_name.chars().any(char::is_control)
        {
            return Err(AccessError::InvalidSession);
        }
        crate::privacy::safe_text(display_name)?;
        let identity = AgentIdentity {
            id: Uuid::new_v4().to_string(),
            display_name: display_name.into(),
        };
        self.registry.store.write(|tx| {
            tx.execute(
                "INSERT INTO agents VALUES(?1,?2,?3)",
                params![identity.id, identity.display_name, self.current_time()],
            )?;
            record(
                tx,
                Some(&principal.id),
                "agent_created",
                true,
                self.current_time(),
            )
        })?;
        Ok(identity)
    }

    /// Each newly issued credential represents a separate connection. An agent ID
    /// is a durable label and cannot be used to authenticate or inherit grants.
    pub fn grant_session(
        &self,
        agent_id: &str,
        projects: &[String],
        global: bool,
        expires_at: i64,
    ) -> Result<Grant, AccessError> {
        self.issue_grant(projects, global, Some(agent_id), Some(expires_at))
    }

    pub fn session_briefing(
        &self,
        project: &str,
        path: &Path,
    ) -> Result<SessionBriefing, SessionError> {
        let checkout = self.resolve_for_project(project, path)?;
        let branch_path = checkout
            .branch
            .as_ref()
            .filter(|branch| branch.as_str() != "[redacted]")
            .map(|_| checkout.root.as_path());
        let mut constraints = self.list_memory(
            project,
            branch_path,
            MemoryFilter {
                category: Some(Category::Constraint),
                ..Default::default()
            },
        )?;
        // Bound the briefing even when an individual memory is very large.
        let mut bytes: usize = 0;
        let mut constraints_truncated = constraints.len() == 1000;
        constraints.retain(|memory| {
            let size = serde_json::to_vec(memory).map_or(usize::MAX, |value| value.len());
            if bytes.saturating_add(size) > 16_384 {
                constraints_truncated = true;
                return false;
            }
            bytes += size;
            true
        });
        let index_health = self
            .index_manifest(project, path)
            .ok()
            .map(|manifest| IndexHealth {
                generation: manifest.generation,
                complete: manifest.complete,
                last_successful_sync: manifest.last_successful_sync,
            });
        let principal = self.authorize("session_briefing", false, false)?;
        if principal.developer || !principal.projects.contains(project) {
            return Err(AccessError::Denied.into());
        }
        let result = self.registry.store.write(|tx| {
            let time = self.current_time();
            let agent_id: Option<String> = tx.query_row(
                "SELECT agent_id FROM credentials JOIN grants ON credential_id=credentials.id
                 WHERE credentials.id=?1 AND project_id=?2 AND revoked=0
                 AND (expires_at IS NULL OR expires_at>?3)",
                params![principal.id, project, time], |row| row.get(0),
            ).optional()?;
            let Some(agent_id) = agent_id else { return Ok(None); };
            tx.execute("INSERT INTO session_presence VALUES(?1,?2,?3)
                ON CONFLICT(session_id) DO UPDATE SET checkout_id=excluded.checkout_id, observed_at=excluded.observed_at",
                params![principal.id, checkout.checkout_id, time])?;
            let mut query = tx.prepare(
                "SELECT c.id,c.agent_id,a.display_name,p.checkout_id,p.observed_at,c.expires_at
                 FROM session_presence p JOIN credentials c ON c.id=p.session_id
                 JOIN agents a ON a.id=c.agent_id JOIN roots r ON r.checkout_id=p.checkout_id
                 JOIN grants g ON g.credential_id=c.id AND g.project_id=r.project_id
                 WHERE r.project_id=?1 AND c.id<>?2 AND c.revoked=0
                 AND (c.expires_at IS NULL OR c.expires_at>?3)
                 ORDER BY c.id LIMIT 101")?;
            let peers = query.query_map(params![project, principal.id, time], |row| Ok(SessionPeer {
                session_id: row.get(0)?, agent_id: row.get(1)?, display_name: row.get(2)?,
                checkout_id: row.get(3)?, observed_at: row.get(4)?, expires_at: row.get(5)?,
            }))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(Some((agent_id, peers)))
        })?;
        let (agent_id, mut peers) = result.ok_or(AccessError::Denied)?;
        let peers_truncated = peers.len() > 100;
        peers.truncate(100);
        Ok(SessionBriefing {
            session_id: principal.id,
            agent_id,
            branch: checkout.branch.clone(),
            checkout,
            peers,
            peers_truncated,
            constraints,
            constraints_truncated,
            index_health,
            coordination_available: true,
        })
    }
}
