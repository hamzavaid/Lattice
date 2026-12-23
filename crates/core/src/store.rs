//! Versioned SQLite stores. All application writes use an immediate transaction.
use rusqlite::{Connection, ErrorCode, OpenFlags, Transaction, TransactionBehavior};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};
use thiserror::Error;

const GLOBAL_VERSION: i64 = 2;
const REGISTRY_VERSION: i64 = 5;
const PROJECT_VERSION: i64 = 4;

#[derive(Debug, Clone)]
pub enum StoreKind {
    Registry,
    Global,
    Project(String),
}

impl StoreKind {
    fn filename(&self) -> Result<String, StoreError> {
        match self {
            Self::Registry => Ok("registry.db".into()),
            Self::Global => Ok("global.db".into()),
            Self::Project(id)
                if !id.is_empty()
                    && id.len() <= 128
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') =>
            {
                Ok(format!("project-{id}.db"))
            }
            Self::Project(_) => Err(StoreError::InvalidIdentifier),
        }
    }
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("Local store is busy; retry shortly")]
    Busy,
    #[error("Unsupported local store schema version {0}")]
    UnsupportedSchema(i64),
    #[error("Local store is read-only")]
    ReadOnly,
    #[error("Local disk or filesystem operation failed")]
    Disk,
    #[error("Local store is damaged or uninitialized; preserve it for recovery")]
    Corrupt,
    #[error("Local store permissions are unsafe or inaccessible")]
    Permissions,
    #[error("Invalid store identifier")]
    InvalidIdentifier,
    #[error("Local database operation failed")]
    Database,
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::Busy,
            Some(ErrorCode::ReadOnly) => Self::ReadOnly,
            Some(ErrorCode::SystemIoFailure | ErrorCode::DiskFull | ErrorCode::CannotOpen) => {
                Self::Disk
            }
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => Self::Corrupt,
            Some(ErrorCode::PermissionDenied | ErrorCode::AuthorizationForStatementDenied) => {
                Self::Permissions
            }
            _ => Self::Database,
        }
    }
}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::PermissionDenied => Self::Permissions,
            _ => Self::Disk,
        }
    }
}

pub struct Store {
    path: PathBuf,
    connection: Connection,
}

impl Store {
    pub fn database_path(root: &Path, kind: &StoreKind) -> Result<PathBuf, StoreError> {
        Ok(root.join("stores").join(kind.filename()?))
    }

    pub fn open(root: &Path, kind: StoreKind) -> Result<Self, StoreError> {
        if !root.is_absolute() {
            return Err(StoreError::Permissions);
        }
        let path = Self::database_path(root, &kind)?;
        let directory = path.parent().ok_or(StoreError::Disk)?;
        private_directory(directory)?;
        match fs::symlink_metadata(&path) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                initialize_new(&path, &kind)?;
            }
            Err(error) => return Err(error.into()),
        }
        let metadata = fs::symlink_metadata(&path)?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(StoreError::Permissions);
        }
        if metadata.permissions().readonly() {
            return Err(StoreError::ReadOnly);
        }
        check_private_file(&metadata)?;
        let connection = connect(&path)?;
        migrate(&connection, &kind, false)?;
        restrict_windows_path(&path, false)?;
        connection.pragma_update(None, "foreign_keys", true)?;
        Ok(Self { path, connection })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn read<T>(
        &self,
        operation: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Result<T, StoreError> {
        let reader = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        reader.busy_timeout(Duration::from_millis(250))?;
        Ok(operation(&reader)?)
    }

    pub fn write<T>(
        &self,
        operation: impl FnOnce(&Transaction<'_>) -> rusqlite::Result<T>,
    ) -> Result<T, StoreError> {
        let transaction =
            Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        let result = operation(&transaction)?;
        transaction.commit()?;
        Ok(result)
    }
}

fn connect(path: &Path) -> Result<Connection, StoreError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(Duration::from_millis(250))?;
    Ok(connection)
}

fn initialize_new(path: &Path, kind: &StoreKind) -> Result<(), StoreError> {
    // Publish a complete database without replacing any existing file. An
    // interrupted initializer can leave a private temporary file, but cannot
    // leave a version-zero database at the final store path.
    let temporary = path.with_file_name(format!(".initializing-{}.db", uuid::Uuid::new_v4()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    drop(options.open(&temporary)?);
    let result: Result<(), StoreError> = (|| {
        restrict_windows_path(&temporary, false)?;
        let connection = connect(&temporary)?;
        migrate(&connection, kind, true)?;
        drop(connection);
        match fs::hard_link(&temporary, path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            Err(error) => Err(error.into()),
        }
    })();
    let cleanup = fs::remove_file(&temporary);
    result?;
    cleanup?;
    Ok(())
}

fn migrate(connection: &Connection, kind: &StoreKind, new: bool) -> Result<(), StoreError> {
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let target = match kind {
        StoreKind::Registry => REGISTRY_VERSION,
        StoreKind::Project(_) => PROJECT_VERSION,
        StoreKind::Global => GLOBAL_VERSION,
    };
    if version == 0 && !new {
        return Err(StoreError::Corrupt);
    }
    if version < 0 || version > target {
        return Err(StoreError::UnsupportedSchema(version));
    }
    if version < target {
        let transaction = Transaction::new_unchecked(connection, TransactionBehavior::Immediate)?;
        let current: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if current > target || current < 0 {
            return Err(StoreError::UnsupportedSchema(current));
        }
        if current == 0 {
            if !new {
                return Err(StoreError::Corrupt);
            }
            transaction.execute_batch(include_str!("../migrations/001_store.sql"))?;
        }
        match kind {
            StoreKind::Registry => {
                if current < 2 {
                    transaction.execute_batch(include_str!("../migrations/002_registry.sql"))?;
                }
                if current < 3 {
                    transaction.execute_batch(include_str!("../migrations/003_access.sql"))?;
                }
                if current < 4 {
                    transaction.execute_batch(include_str!("../migrations/004_retrieval.sql"))?;
                }
                if current < 5 {
                    transaction.execute_batch(include_str!("../migrations/005_sessions.sql"))?;
                }
            }
            StoreKind::Project(_) => {
                if current < 2 {
                    transaction
                        .execute_batch(include_str!("../migrations/002_project_memory.sql"))?;
                }
                if current < 3 {
                    transaction
                        .execute_batch(include_str!("../migrations/003_project_sharing.sql"))?;
                }
                if current < 4 {
                    transaction
                        .execute_batch(include_str!("../migrations/004_project_index.sql"))?;
                }
            }
            StoreKind::Global if current < 2 => {
                transaction.execute_batch(include_str!("../migrations/002_global_sharing.sql"))?
            }
            _ => {}
        }
        transaction.commit()?;
    }
    Ok(())
}

fn private_directory(path: &Path) -> Result<(), StoreError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return Err(StoreError::Permissions);
            }
            check_private_file(&metadata)?;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let parent = path.parent().ok_or(StoreError::Disk)?;
            fs::create_dir_all(parent)?;
            #[cfg(unix)]
            let builder = {
                use std::os::unix::fs::DirBuilderExt;
                let mut builder = fs::DirBuilder::new();
                builder.mode(0o700);
                builder
            };
            #[cfg(not(unix))]
            let builder = fs::DirBuilder::new();
            match builder.create(path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return private_directory(path)
                }
                Err(error) => return Err(error.into()),
            }
        }
        Err(error) => return Err(error.into()),
    }
    restrict_windows_path(path, true)?;
    Ok(())
}

#[cfg(unix)]
fn check_private_file(metadata: &fs::Metadata) -> Result<(), StoreError> {
    use std::os::unix::fs::PermissionsExt;
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(StoreError::Permissions);
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_private_file(_: &fs::Metadata) -> Result<(), StoreError> {
    Ok(())
}

#[cfg(windows)]
fn restrict_windows_path(path: &Path, directory: bool) -> Result<(), StoreError> {
    use std::process::Command;
    use std::{os::windows::ffi::OsStrExt, ptr};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SetNamedSecurityInfoW,
                SDDL_REVISION_1, SE_FILE_OBJECT,
            },
            GetSecurityDescriptorDacl, DACL_SECURITY_INFORMATION,
            PROTECTED_DACL_SECURITY_INFORMATION,
        },
    };
    let system = std::env::var_os("SystemRoot").ok_or(StoreError::Permissions)?;
    let tools = PathBuf::from(system).join("System32");
    let identity = Command::new(tools.join("whoami.exe"))
        .args(["/user", "/fo", "csv", "/nh"])
        .env_remove("LATTICE_TOKEN")
        .output()?;
    let output = String::from_utf8_lossy(&identity.stdout);
    let sid = output
        .trim()
        .rsplit(',')
        .next()
        .unwrap_or_default()
        .trim_matches('"');
    if !identity.status.success()
        || !sid.starts_with("S-1-")
        || !sid
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'S' || b == b'-')
    {
        return Err(StoreError::Permissions);
    }
    let flags = if directory { "OICI" } else { "" };
    let descriptor: Vec<u16> = format!("D:P(A;{flags};FA;;;{sid})")
        .encode_utf16()
        .chain([0])
        .collect();
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut security = ptr::null_mut();
    // The Windows API allocates the descriptor; the ACL is valid until LocalFree.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            descriptor.as_ptr(),
            SDDL_REVISION_1,
            &mut security,
            ptr::null_mut(),
        ) == 0
        {
            return Err(StoreError::Permissions);
        }
        let mut acl = ptr::null_mut();
        let mut present = 0;
        let mut defaulted = 0;
        let valid = GetSecurityDescriptorDacl(security, &mut present, &mut acl, &mut defaulted)
            != 0
            && present != 0
            && !acl.is_null();
        let success = valid
            && SetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                acl,
                ptr::null_mut(),
            ) == 0;
        LocalFree(security);
        if success {
            return Ok(());
        }
    }
    Err(StoreError::Permissions)
}

#[cfg(not(windows))]
fn restrict_windows_path(_: &Path, _: bool) -> Result<(), StoreError> {
    Ok(())
}
