//! Stable registry and checkout identity, independent of Git remotes.
use crate::store::{Store, StoreError, StoreKind};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("Explicit confirmation is required to relink a project")]
    ConfirmationRequired,
    #[error("Project selection is ambiguous; select an explicit registered project")]
    Ambiguous,
    #[error("Project or checkout is unavailable")]
    NotFound,
    #[error("Invalid or inaccessible project directory")]
    InvalidPath,
    #[error("Git checkout metadata could not be resolved")]
    Git,
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Debug, Clone, Serialize)]
pub struct Project {
    pub id: String,
    pub roots: Vec<Checkout>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Checkout {
    pub project_id: String,
    pub checkout_id: String,
    pub root: PathBuf,
    pub branch: Option<String>,
}
#[derive(Debug, Serialize)]
pub enum Resolution {
    Found(Checkout),
    Moved(Checkout),
}

struct RootRecord {
    checkout: Checkout,
    identity: String,
    git_common: Option<String>,
}
struct RootInput {
    path: PathBuf,
    identity: String,
    git_common: Option<String>,
    branch: Option<String>,
}

pub(crate) struct Registry {
    pub(crate) store: Store,
    pub(crate) data_root: PathBuf,
}

impl Registry {
    pub(crate) fn content_location(
        &self,
        checkout: &Checkout,
    ) -> Result<(String, &Path), ProjectError> {
        let identity = self.store.read(|db| {
            db.query_row(
                "SELECT identity FROM roots WHERE checkout_id=?1 AND project_id=?2 AND path=?3",
                params![
                    checkout.checkout_id,
                    checkout.project_id,
                    checkout.root.to_str()
                ],
                |row| row.get(0),
            )
        })?;
        Ok((identity, &self.data_root))
    }
    pub fn open(root: &Path) -> Result<Self, ProjectError> {
        let store = Store::open(root, StoreKind::Registry)?;
        Store::open(root, StoreKind::Global)?;
        Ok(Self {
            store,
            data_root: root.into(),
        })
    }

    pub fn register(&self, roots: &[PathBuf]) -> Result<Project, ProjectError> {
        if roots.is_empty() {
            return Err(ProjectError::InvalidPath);
        }
        let inputs: Vec<_> = roots
            .iter()
            .map(|root| root_input(root))
            .collect::<Result<_, _>>()?;
        for (index, input) in inputs.iter().enumerate() {
            if inputs[..index]
                .iter()
                .any(|other| overlaps(&input.path, &other.path))
            {
                return Err(ProjectError::Ambiguous);
            }
        }
        let mut domain_error = None;
        let result = self.store.write(|tx| {
            let records = read_roots(tx)?;
            let mut projects = BTreeSet::new();
            for input in &inputs {
                for record in &records {
                    if input.path == record.checkout.root && input.identity == record.identity {
                        projects.insert(record.checkout.project_id.clone());
                    } else if overlaps(&input.path, &record.checkout.root) || input.identity == record.identity {
                        domain_error = Some(ProjectError::Ambiguous);
                        return Err(rusqlite::Error::InvalidQuery);
                    } else if same_checkout_group(input, record) {
                        projects.insert(record.checkout.project_id.clone());
                    }
                }
            }
            if projects.len() > 1 {
                domain_error = Some(ProjectError::Ambiguous);
                return Err(rusqlite::Error::InvalidQuery);
            }
            let id = projects.into_iter().next().unwrap_or_else(|| Uuid::new_v4().to_string());
            if let Err(error) = Store::open(&self.data_root, StoreKind::Project(id.clone())) {
                domain_error = Some(error.into());
                return Err(rusqlite::Error::InvalidQuery);
            }
            tx.execute("INSERT OR IGNORE INTO projects(id) VALUES (?1)", [&id])?;
            for input in &inputs {
                if records.iter().any(|record| record.checkout.root == input.path) { continue; }
                tx.execute("INSERT INTO roots(checkout_id, project_id, path, identity, git_common, branch) VALUES (?1,?2,?3,?4,?5,?6)", params![Uuid::new_v4().to_string(), id, input.path.to_str(), input.identity, input.git_common, input.branch])?;
            }
            Ok(id)
        });
        if let Some(error) = domain_error {
            return Err(error);
        }
        let id = result?;
        self.list()?
            .into_iter()
            .find(|project| project.id == id)
            .ok_or(ProjectError::NotFound)
    }

    pub fn list(&self) -> Result<Vec<Project>, ProjectError> {
        let records = self.store.read(read_roots)?;
        let mut projects: std::collections::BTreeMap<String, Vec<Checkout>> = Default::default();
        for record in records {
            projects
                .entry(record.checkout.project_id.clone())
                .or_default()
                .push(record.checkout);
        }
        Ok(projects
            .into_iter()
            .map(|(id, roots)| Project { id, roots })
            .collect())
    }

    pub fn resolve_scoped(
        &self,
        path: &Path,
        scope: Option<&BTreeSet<String>>,
    ) -> Result<Resolution, ProjectError> {
        let canonical = fs::canonicalize(path).map_err(|_| ProjectError::NotFound)?;
        let mut records = self.store.read(read_roots)?;
        if let Some(scope) = scope {
            records.retain(|record| scope.contains(&record.checkout.project_id));
        }
        let mut candidates: Vec<_> = records
            .iter()
            .filter(|record| canonical.starts_with(&record.checkout.root))
            .collect();
        candidates
            .sort_by_key(|record| std::cmp::Reverse(record.checkout.root.components().count()));
        if let Some(record) = candidates.first() {
            if identity(&record.checkout.root).ok().as_ref() != Some(&record.identity) {
                return Err(ProjectError::NotFound);
            }
            let mut checkout = record.checkout.clone();
            checkout.branch = git_metadata(&checkout.root)?.1;
            return Ok(Resolution::Found(checkout));
        }
        if scope.is_some() {
            return Err(ProjectError::NotFound);
        }
        for ancestor in canonical.ancestors().filter(|path| path.is_dir()) {
            let Ok(found) = identity(ancestor) else {
                continue;
            };
            if let Some(record) = records
                .iter()
                .find(|record| record.identity == found && !record.checkout.root.exists())
            {
                let mut checkout = record.checkout.clone();
                crate::privacy::safe_text(ancestor.to_str().ok_or(ProjectError::InvalidPath)?)
                    .map_err(|_| ProjectError::InvalidPath)?;
                checkout.root = ancestor.into();
                return Ok(Resolution::Moved(checkout));
            }
        }
        Err(ProjectError::NotFound)
    }

    pub fn relink(
        &self,
        project: &str,
        checkout: &str,
        new_root: &Path,
        confirmed: bool,
    ) -> Result<Checkout, ProjectError> {
        if !confirmed {
            return Err(ProjectError::ConfirmationRequired);
        }
        let input = root_input(new_root)?;
        let mut domain_error = None;
        let result = self.store.write(|tx| {
            let records = read_roots(tx)?;
            let Some(old) = records.iter().find(|record| record.checkout.project_id == project && record.checkout.checkout_id == checkout) else {
                domain_error = Some(ProjectError::NotFound);
                return Err(rusqlite::Error::InvalidQuery);
            };
            if old.checkout.root.exists() || records.iter().filter(|record| record.checkout.checkout_id != checkout).any(|record| overlaps(&input.path, &record.checkout.root) || input.identity == record.identity || (same_checkout_group(&input, record) && record.checkout.project_id != project)) {
                domain_error = Some(ProjectError::Ambiguous);
                return Err(rusqlite::Error::InvalidQuery);
            }
            tx.execute("UPDATE roots SET path=?1, identity=?2, git_common=?3, branch=?4 WHERE checkout_id=?5 AND project_id=?6", params![input.path.to_str(), input.identity, input.git_common, input.branch, checkout, project])?;
            Ok(())
        });
        if let Some(error) = domain_error {
            return Err(error);
        }
        result?;
        Ok(Checkout {
            project_id: project.into(),
            checkout_id: checkout.into(),
            root: input.path,
            branch: input.branch,
        })
    }
}

fn read_roots(db: &Connection) -> rusqlite::Result<Vec<RootRecord>> {
    let mut statement = db.prepare("SELECT project_id, checkout_id, path, branch, identity, git_common FROM roots ORDER BY path")?;
    let rows = statement.query_map([], |row| {
        Ok(RootRecord {
            checkout: Checkout {
                project_id: row.get(0)?,
                checkout_id: row.get(1)?,
                root: PathBuf::from(row.get::<_, String>(2)?),
                branch: row.get(3)?,
            },
            identity: row.get(4)?,
            git_common: row.get(5)?,
        })
    })?;
    rows.collect()
}

fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

fn same_checkout_group(input: &RootInput, record: &RootRecord) -> bool {
    // Older profiles recorded the common Git directory for nested roots too.
    // Require a live matching checkout root before extending any existing group.
    input.git_common.is_some()
        && input.git_common == record.git_common
        && identity(&record.checkout.root).ok().as_ref() == Some(&record.identity)
        && git_metadata(&record.checkout.root).is_ok_and(|(common, _)| common == input.git_common)
}

fn root_input(path: &Path) -> Result<RootInput, ProjectError> {
    let path = fs::canonicalize(path).map_err(|_| ProjectError::InvalidPath)?;
    if !path.is_dir() || path.to_str().is_none() {
        return Err(ProjectError::InvalidPath);
    }
    crate::privacy::safe_text(path.to_str().ok_or(ProjectError::InvalidPath)?)
        .map_err(|_| ProjectError::InvalidPath)?;
    let identity = identity(&path)?;
    let (git_common, branch) = git_metadata(&path)?;
    Ok(RootInput {
        path,
        identity,
        git_common,
        branch,
    })
}

fn git_metadata(path: &Path) -> Result<(Option<String>, Option<String>), ProjectError> {
    if !path
        .ancestors()
        .any(|ancestor| ancestor.join(".git").exists())
    {
        return Ok((None, None));
    }
    let common = git(
        path,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?
    .ok_or(ProjectError::Git)?;
    let common = fs::canonicalize(common).map_err(|_| ProjectError::Git)?;
    let branch = git(path, &["symbolic-ref", "--quiet", "--short", "HEAD"])?
        .map(|branch| crate::privacy::safe_text(&branch).unwrap_or_else(|_| "[redacted]".into()));
    // Nested project roots retain their live branch but don't inherit checkout identity.
    let top =
        git(path, &["rev-parse", "--show-toplevel"])?.and_then(|root| fs::canonicalize(root).ok());
    let git_common = if top.as_deref() == Some(path) {
        Some(identity(&common)?)
    } else {
        None
    };
    Ok((git_common, branch))
}

pub(crate) fn git(path: &Path, arguments: &[&str]) -> Result<Option<String>, ProjectError> {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let output = command
        .arg("-C")
        .arg(path)
        .args(arguments)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env_remove("LATTICE_TOKEN")
        .output()
        .map_err(|_| ProjectError::Git)?;
    if !output.status.success() {
        return Ok(None);
    }
    let value = String::from_utf8(output.stdout).map_err(|_| ProjectError::Git)?;
    Ok(Some(value.trim_end_matches(['\n', '\r']).into()))
}

#[cfg(unix)]
fn identity(path: &Path) -> Result<String, ProjectError> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::metadata(path).map_err(|_| ProjectError::InvalidPath)?;
    Ok(format!("{}:{}", metadata.dev(), metadata.ino()))
}

#[cfg(unix)]
pub(crate) fn file_identity(file: &fs::File) -> Result<(String, u64), ProjectError> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata().map_err(|_| ProjectError::InvalidPath)?;
    Ok((
        format!("{}:{}", metadata.dev(), metadata.ino()),
        metadata.nlink(),
    ))
}

#[cfg(windows)]
fn identity(path: &Path) -> Result<String, ProjectError> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .map_err(|_| ProjectError::InvalidPath)?;
    Ok(file_identity(&file)?.0)
}

#[cfg(windows)]
pub(crate) fn file_identity(file: &fs::File) -> Result<(String, u64), ProjectError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // The handle remains alive through the call; success initializes the structure.
    let info = unsafe {
        if GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) == 0 {
            return Err(ProjectError::InvalidPath);
        }
        info.assume_init()
    };
    Ok((
        format!(
            "{}:{}:{}",
            info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow
        ),
        u64::from(info.nNumberOfLinks),
    ))
}
