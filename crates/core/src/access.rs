//! Developer-held generated credentials and individually revocable session grants.
use crate::{
    project::{Checkout, Project, ProjectError, Registry, Resolution},
    store::{Store, StoreError, StoreKind},
    Status,
};
use rusqlite::{params, OptionalExtension, Transaction};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use thiserror::Error;
use uuid::Uuid;

mod session;
pub use session::{AgentIdentity, IndexHealth, SessionBriefing, SessionError, SessionPeer};

#[derive(Debug, Error)]
pub enum AccessError {
    #[error("Access denied")]
    Denied,
    #[error("Developer authorization is already initialized")]
    AlreadyInitialized,
    #[error("Invalid agent identity or session expiry")]
    InvalidSession,
    #[error(transparent)]
    Project(#[from] ProjectError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Privacy(#[from] crate::privacy::PrivacyError),
}

pub struct Access {
    registry: Registry,
    digest: String,
    clock: fn() -> i64,
    pub(crate) retrieval_budget: usize,
}
#[derive(Serialize)]
pub struct Grant {
    pub session_id: String,
    pub token: String,
}
#[derive(Serialize)]
pub struct Audit {
    pub sequence: i64,
    pub actor: Option<String>,
    pub operation: String,
    pub outcome: String,
    pub unix_seconds: i64,
}

struct Principal {
    id: String,
    developer: bool,
    projects: BTreeSet<String>,
}

fn token() -> String {
    format!(
        "lattice_{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    )
}
fn digest(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64)
}

fn record(
    tx: &Transaction<'_>,
    actor: Option<&str>,
    operation: &str,
    approved: bool,
    time: i64,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO audit(actor,operation,outcome,unix_seconds) VALUES (?1,?2,?3,?4)",
        params![
            actor,
            operation,
            if approved { "approved" } else { "denied" },
            time
        ],
    )?;
    Ok(())
}

impl Access {
    pub(crate) fn current_time(&self) -> i64 {
        (self.clock)()
    }
    pub(crate) fn retrieval_store(&self) -> Result<(&Store, String), AccessError> {
        let principal = self.authorize("retrieval", false, false)?;
        Ok((&self.registry.store, principal.id))
    }
    pub(crate) fn index_location(
        &self,
        checkout: &Checkout,
    ) -> Result<(String, PathBuf), AccessError> {
        let (identity, root) = self.registry.content_location(checkout)?;
        Ok((identity, root.to_owned()))
    }
    pub(crate) fn memory_global(
        &self,
        developer: bool,
    ) -> Result<(Store, String, i64), AccessError> {
        let principal = self.authorize("memory_global", developer, true)?;
        Ok((
            Store::open(&self.registry.data_root, StoreKind::Global)?,
            principal.id,
            (self.clock)(),
        ))
    }

    pub(crate) fn memory_project(
        &self,
        project: &str,
        developer: bool,
    ) -> Result<(Store, String, i64), AccessError> {
        let principal = self.authorize("memory_project", developer, false)?;
        let permitted = self.registry.store.write(|tx| {
            let permitted = (principal.developer || principal.projects.contains(project))
                && tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
                    [project],
                    |row| row.get::<_, bool>(0),
                )?;
            record(
                tx,
                Some(&principal.id),
                "memory_scope",
                permitted,
                (self.clock)(),
            )?;
            Ok(permitted)
        })?;
        if !permitted {
            return Err(AccessError::Denied);
        }
        Ok((
            Store::open(&self.registry.data_root, StoreKind::Project(project.into()))?,
            principal.id,
            (self.clock)(),
        ))
    }

    pub fn prepare_file(
        &self,
        project: &str,
        path: &Path,
        allow_override: bool,
    ) -> Result<crate::privacy::SafeFile, AccessError> {
        let principal = self.authorize("prepare_file", allow_override, false)?;
        let scope = (!principal.developer).then_some(&principal.projects);
        let checkout = match self.registry.resolve_scoped(path, scope) {
            Ok(Resolution::Found(checkout)) if checkout.project_id == project => checkout,
            _ => {
                self.registry.store.write(|tx| {
                    record(tx, Some(&principal.id), "file_scope", false, (self.clock)())
                })?;
                return Err(AccessError::Denied);
            }
        };
        let (identity, data_root) = self.registry.content_location(&checkout)?;
        let result = crate::privacy::prepare_file(
            &checkout.root,
            &identity,
            path,
            data_root,
            allow_override,
        );
        self.registry.store.write(|tx| {
            record(
                tx,
                Some(&principal.id),
                if allow_override {
                    "file_override"
                } else {
                    "file_content"
                },
                result.is_ok(),
                (self.clock)(),
            )
        })?;
        Ok(result?)
    }
    /// Initialize once in a trusted developer session before providing agents access to the profile.
    pub fn initialize(root: &Path) -> Result<String, AccessError> {
        let registry = Registry::open(root)?;
        let secret = token();
        let id = Uuid::new_v4().to_string();
        let created = registry.store.write(|tx| {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM credentials WHERE role='developer')",
                [],
                |row| row.get(0),
            )?;
            if exists {
                record(tx, None, "initialize", false, now())?;
                return Ok(false);
            }
            tx.execute(
                "INSERT INTO credentials(id,digest,role,global_read) VALUES(?1,?2,'developer',1)",
                params![id, digest(&secret)],
            )?;
            record(tx, Some(&id), "initialize", true, now())?;
            Ok(true)
        })?;
        if !created {
            return Err(AccessError::AlreadyInitialized);
        }
        Ok(secret)
    }

    pub fn open(root: &Path, token: &str) -> Result<Self, AccessError> {
        Self::open_with_clock(root, token, now)
    }

    pub fn open_with_clock(
        root: &Path,
        token: &str,
        clock: fn() -> i64,
    ) -> Result<Self, AccessError> {
        let registry_path = Store::database_path(root, &StoreKind::Registry)?;
        if !registry_path.try_exists().map_err(StoreError::from)? {
            return Err(AccessError::Denied);
        }
        let access = Self {
            registry: Registry::open(root)?,
            digest: digest(token),
            clock,
            retrieval_budget: 4000,
        };
        access.authorize("authenticate", false, false)?;
        Ok(access)
    }

    fn authorize(
        &self,
        operation: &str,
        developer: bool,
        global: bool,
    ) -> Result<Principal, AccessError> {
        let principal = self.registry.store.write(|tx| {
            let row = tx
                .query_row(
                    "SELECT id,role,global_read FROM credentials WHERE digest=?1 AND revoked=0
                     AND (expires_at IS NULL OR expires_at>?2)",
                    params![self.digest, self.current_time()],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, bool>(2)?,
                        ))
                    },
                )
                .optional()?;
            let Some((id, role, global_read)) = row else {
                record(tx, None, operation, false, (self.clock)())?;
                return Ok(None);
            };
            let is_developer = role == "developer";
            let approved = (!developer || is_developer) && (!global || global_read);
            record(tx, Some(&id), operation, approved, (self.clock)())?;
            if !approved {
                return Ok(None);
            }
            let mut statement =
                tx.prepare("SELECT project_id FROM grants WHERE credential_id=?1")?;
            let projects = statement
                .query_map([&id], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<BTreeSet<_>>>()?;
            Ok(Some(Principal {
                id,
                developer: is_developer,
                projects,
            }))
        })?;
        principal.ok_or(AccessError::Denied)
    }

    pub fn register(&self, roots: &[PathBuf]) -> Result<Project, AccessError> {
        self.authorize("register", true, false)?;
        Ok(self.registry.register(roots)?)
    }

    pub fn grant(&self, projects: &[String], global: bool) -> Result<Grant, AccessError> {
        self.issue_grant(projects, global, None, None)
    }

    fn issue_grant(
        &self,
        projects: &[String],
        global: bool,
        agent_id: Option<&str>,
        expires_at: Option<i64>,
    ) -> Result<Grant, AccessError> {
        let principal = self.authorize("grant", true, false)?;
        let grant = Grant {
            session_id: Uuid::new_v4().to_string(),
            token: token(),
        };
        let valid = self.registry.store.write(|tx| {
            let time = self.current_time();
            if expires_at.is_some_and(|expiry| expiry <= time) {
                return Ok(false);
            }
            if let Some(agent_id) = agent_id {
                let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1)", [agent_id], |row| row.get(0))?;
                if !exists {
                    return Ok(false);
                }
            }
            for project in projects {
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
                    [project],
                    |row| row.get(0),
                )?;
                if !exists {
                    record(
                        tx,
                        Some(&principal.id),
                        "grant_scope",
                        false,
                        (self.clock)(),
                    )?;
                    return Ok(false);
                }
            }
            if projects.is_empty() && !global {
                record(
                    tx,
                    Some(&principal.id),
                    "grant_scope",
                    false,
                    (self.clock)(),
                )?;
                return Ok(false);
            }
            let identity = agent_id.unwrap_or(&grant.session_id);
            if agent_id.is_none() {
                tx.execute("INSERT INTO agents(id,display_name,created_at) VALUES(?1,'Legacy agent',?2)", params![identity, time])?;
            }
            tx.execute(
                "INSERT INTO credentials(id,digest,role,global_read,agent_id,expires_at) VALUES(?1,?2,'agent',?3,?4,?5)",
                params![grant.session_id, digest(&grant.token), global, identity, expires_at],
            )?;
            for project in projects {
                tx.execute(
                    "INSERT OR IGNORE INTO grants(credential_id,project_id) VALUES(?1,?2)",
                    params![grant.session_id, project],
                )?;
            }
            record(tx, Some(&principal.id), "grant_scope", true, (self.clock)())?;
            Ok(true)
        })?;
        if !valid {
            return Err(AccessError::Denied);
        }
        Ok(grant)
    }

    pub fn list(&self) -> Result<Vec<Project>, AccessError> {
        let principal = self.authorize("list", false, false)?;
        let mut projects = self.registry.list()?;
        if !principal.developer {
            projects.retain(|project| principal.projects.contains(&project.id));
        }
        Ok(projects)
    }

    pub fn status(&self) -> Result<Status, AccessError> {
        Ok(Status {
            project_count: self.list()?.len() as u64,
            listening: false,
            retrieval: self.retrieval_metrics().ok(),
        })
    }

    pub fn resolve(&self, path: &Path) -> Result<Resolution, AccessError> {
        let principal = self.authorize("resolve", false, false)?;
        let scope = (!principal.developer).then_some(&principal.projects);
        match self.registry.resolve_scoped(path, scope) {
            Ok(result) => Ok(result),
            Err(error) if principal.developer => Err(error.into()),
            Err(_) => {
                self.registry.store.write(|tx| {
                    record(
                        tx,
                        Some(&principal.id),
                        "resolve_scope",
                        false,
                        (self.clock)(),
                    )
                })?;
                Err(AccessError::Denied)
            }
        }
    }

    pub fn resolve_for_project(&self, project: &str, path: &Path) -> Result<Checkout, AccessError> {
        match self.resolve(path)? {
            Resolution::Found(checkout) if checkout.project_id == project => Ok(checkout),
            _ => Err(AccessError::Denied),
        }
    }

    pub fn relink(
        &self,
        project: &str,
        checkout: &str,
        path: &Path,
        confirmed: bool,
    ) -> Result<Checkout, AccessError> {
        self.authorize("relink", true, false)?;
        Ok(self.registry.relink(project, checkout, path, confirmed)?)
    }

    pub fn require_global_read(&self) -> Result<(), AccessError> {
        self.authorize("global_read", false, true)?;
        Ok(())
    }

    pub fn revoke(&self, session_id: &str) -> Result<(), AccessError> {
        let principal = self.authorize("revoke", true, false)?;
        let revoked = self.registry.store.write(|tx| {
            let changed = tx.execute(
                "UPDATE credentials SET revoked=1 WHERE id=?1 AND role='agent' AND revoked=0",
                [session_id],
            )? != 0;
            record(
                tx,
                Some(&principal.id),
                "revoke_scope",
                changed,
                (self.clock)(),
            )?;
            Ok(changed)
        })?;
        if !revoked {
            return Err(AccessError::Denied);
        }
        Ok(())
    }

    pub fn audit(&self) -> Result<Vec<Audit>, AccessError> {
        self.authorize("audit", true, false)?;
        Ok(self.registry.store.read(|db| {
            let mut statement = db.prepare(
                "SELECT sequence,actor,operation,outcome,unix_seconds FROM audit ORDER BY sequence",
            )?;
            let rows = statement.query_map([], |row| {
                Ok(Audit {
                    sequence: row.get(0)?,
                    actor: row.get(1)?,
                    operation: row.get(2)?,
                    outcome: row.get(3)?,
                    unix_seconds: row.get(4)?,
                })
            })?;
            rows.collect()
        })?)
    }
}
