//! Shared boundaries for project content, retained text and diagnostics.
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, OpenOptions};
use ignore::gitignore::GitignoreBuilder;
use regex::Regex;
use serde::Serialize;
use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::OnceLock,
};
use thiserror::Error;

const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Error)]
pub enum PrivacyError {
    #[error("Path is excluded from project content")]
    Excluded,
    #[error("Content contains a likely secret")]
    Sensitive,
    #[error("Content is binary, too large or not valid UTF-8")]
    UnsupportedContent,
    #[error("Project content could not be safely opened")]
    Unavailable,
}

#[derive(Serialize)]
pub struct SafeFile {
    pub relative_path: PathBuf,
    pub text: String,
    pub override_applied: bool,
}

/// Use this operation before storing or delivering free-form text, regardless of its source.
pub fn safe_text(text: &str) -> Result<String, PrivacyError> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| Regex::new(concat!(
        r"(?im)-----BEGIN [A-Z ]*PRIVATE KEY-----",
        r"|\b(?:gh[pousr]_|github_pat_|sk-|xox[baprs]-)[A-Za-z0-9_-]{12,}",
        r"|\blattice_[0-9a-f]{64}",
        r"|\b(?:AKIA|ASIA)[A-Z0-9]{16}\b",
        r#"|\b(?:password|passwd|api[_-]?key|secret|access[_-]?token|auth[_-]?token|token)["']?\s*[:=]\s*(?:"[^"\r\n]{4,}"|'[^'\r\n]{4,}'|[A-Za-z0-9_./+=-]{12,})"#,
    )).expect("static sensitive-content pattern"));
    if pattern.is_match(text) {
        return Err(PrivacyError::Sensitive);
    }
    Ok(text.to_owned())
}

pub fn safe_diagnostic(text: &str) -> String {
    match safe_text(text) {
        Ok(safe) => safe
            .chars()
            .map(|character| {
                if character.is_control() {
                    ' '
                } else {
                    character
                }
            })
            .collect(),
        Err(_) => "Diagnostic redacted because it contains sensitive content".into(),
    }
}

/// A capability directory tied to the registered filesystem identity prevents a
/// path alias or a concurrent symlink replacement from extending project scope.
pub(crate) fn prepare_file(
    root: &Path,
    expected_identity: &str,
    path: &Path,
    data_root: &Path,
    allow_override: bool,
) -> Result<SafeFile, PrivacyError> {
    let (relative, file, soft) =
        eligible_file(root, expected_identity, path, data_root, allow_override)?;
    read_safe_file(relative, file, soft)
}

pub(crate) fn eligible_file(
    root: &Path,
    expected_identity: &str,
    path: &Path,
    data_root: &Path,
    allow_override: bool,
) -> Result<(PathBuf, fs::File, bool), PrivacyError> {
    let canonical = fs::canonicalize(path).map_err(|_| PrivacyError::Unavailable)?;
    let relative = canonical
        .strip_prefix(root)
        .map_err(|_| PrivacyError::Unavailable)?;
    let profile = fs::canonicalize(data_root).map_err(|_| PrivacyError::Unavailable)?;
    let lexical = path
        .ancestors()
        .find(|ancestor| fs::canonicalize(ancestor).is_ok_and(|candidate| candidate == root))
        .and_then(|ancestor| path.strip_prefix(ancestor).ok())
        .unwrap_or(relative);
    if canonical.starts_with(profile) || hard_excluded(relative) || hard_excluded(lexical) {
        return Err(PrivacyError::Excluded);
    }
    safe_text(relative.to_str().ok_or(PrivacyError::UnsupportedContent)?)?;
    let directory = Dir::open_ambient_dir(root, cap_std::ambient_authority())
        .map_err(|_| PrivacyError::Unavailable)?;
    let root_handle = directory
        .try_clone()
        .map_err(|_| PrivacyError::Unavailable)?
        .into_std_file();
    if crate::project::file_identity(&root_handle)
        .map_err(|_| PrivacyError::Unavailable)?
        .0
        != expected_identity
    {
        return Err(PrivacyError::Unavailable);
    }
    let soft = soft_excluded(relative)
        || soft_excluded(lexical)
        || ignored(root, relative, &directory, false)?
        || (lexical != relative && ignored(root, lexical, &directory, false)?);
    if soft && !allow_override {
        return Err(PrivacyError::Excluded);
    }
    let file = scoped_file(&directory, relative)?;
    Ok((relative.into(), file, soft))
}

pub(crate) fn read_safe_file(
    relative: PathBuf,
    file: fs::File,
    soft: bool,
) -> Result<SafeFile, PrivacyError> {
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| PrivacyError::Unavailable)?;
    if bytes.len() as u64 > MAX_BYTES
        || bytes
            .iter()
            .any(|byte| byte.is_ascii_control() && !matches!(byte, b'\t' | b'\r' | b'\n'))
    {
        return Err(PrivacyError::UnsupportedContent);
    }
    let text = String::from_utf8(bytes).map_err(|_| PrivacyError::UnsupportedContent)?;
    Ok(SafeFile {
        relative_path: relative,
        text: safe_text(&text)?,
        override_applied: soft,
    })
}

fn components(path: &Path) -> impl Iterator<Item = String> + '_ {
    path.components().filter_map(|component| match component {
        Component::Normal(name) => Some(name.to_string_lossy().to_ascii_lowercase()),
        _ => None,
    })
}

pub(crate) fn hard_excluded(path: &Path) -> bool {
    components(path).any(|name| {
        matches!(
            name.as_str(),
            ".git"
                | ".lattice"
                | ".planning"
                | ".agent-cache"
                | ".env"
                | "id_rsa"
                | "id_ed25519"
                | "id_ecdsa"
        ) || name.starts_with(".env.")
            || [
                ".pem", ".key", ".p12", ".pfx", ".kdbx", ".exe", ".dll", ".so", ".dylib", ".o",
                ".obj", ".png", ".jpg", ".jpeg", ".gif", ".zip", ".gz", ".pdf", ".db", ".sqlite",
                ".sqlite3", ".class", ".jar", ".wasm", ".mp4", ".mp3",
            ]
            .iter()
            .any(|extension| name.ends_with(extension))
    })
}

pub(crate) fn soft_excluded(path: &Path) -> bool {
    components(path).any(|name| {
        matches!(
            name.as_str(),
            "node_modules"
                | "target"
                | "build"
                | "dist"
                | "vendor"
                | "__pycache__"
                | ".venv"
                | "venv"
                | ".cache"
        )
    })
}

fn scoped_file(root: &Dir, relative: &Path) -> Result<fs::File, PrivacyError> {
    let mut directory = root.try_clone().map_err(|_| PrivacyError::Unavailable)?;
    let mut parts = relative.components().peekable();
    while let Some(component) = parts.next() {
        let Component::Normal(name) = component else {
            return Err(PrivacyError::Unavailable);
        };
        if parts.peek().is_some() {
            directory = directory
                .open_dir_nofollow(name)
                .map_err(|_| PrivacyError::Unavailable)?;
        } else {
            let mut options = OpenOptions::new();
            options.read(true).follow(FollowSymlinks::No);
            #[cfg(unix)]
            {
                use cap_fs_ext::OpenOptionsSyncExt;
                options.nonblock(true);
            }
            let file = directory
                .open_with(name, &options)
                .map_err(|_| PrivacyError::Unavailable)?
                .into_std();
            if !file
                .metadata()
                .map_err(|_| PrivacyError::Unavailable)?
                .is_file()
                || crate::project::file_identity(&file)
                    .map_err(|_| PrivacyError::Unavailable)?
                    .1
                    != 1
            {
                return Err(PrivacyError::Unavailable);
            }
            return Ok(file);
        }
    }
    Err(PrivacyError::Unavailable)
}

pub(crate) fn ignored(
    root: &Path,
    relative: &Path,
    directory: &Dir,
    is_dir: bool,
) -> Result<bool, PrivacyError> {
    if root
        .ancestors()
        .any(|ancestor| ancestor.join(".git").exists())
    {
        let mut command = Command::new("git");
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(key);
            }
        }
        let result = command
            .arg("-C")
            .arg(root)
            .args(["check-ignore", "--quiet", "--no-index", "--"])
            .arg(relative)
            .env_remove("LATTICE_TOKEN")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .output()
            .map_err(|_| PrivacyError::Unavailable)?;
        return match result.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(PrivacyError::Unavailable),
        };
    }
    // Non-Git directories also respect local ignore files. Conservative parent
    // exclusion avoids reopening a tree that was excluded at a higher level.
    for ancestor in relative.ancestors().skip(1) {
        let ignore_path = ancestor.join(".gitignore");
        match directory.symlink_metadata(&ignore_path) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(PrivacyError::Unavailable),
        }
        let mut text = String::new();
        scoped_file(directory, &ignore_path)?
            .take(MAX_BYTES + 1)
            .read_to_string(&mut text)
            .map_err(|_| PrivacyError::Unavailable)?;
        if text.len() as u64 > MAX_BYTES {
            return Err(PrivacyError::Unavailable);
        }
        let mut builder = GitignoreBuilder::new(root.join(ancestor));
        for line in text.lines() {
            builder
                .add_line(None, line)
                .map_err(|_| PrivacyError::Unavailable)?;
        }
        let matcher = builder.build().map_err(|_| PrivacyError::Unavailable)?;
        if matcher
            .matched_path_or_any_parents(root.join(relative), is_dir)
            .is_ignore()
        {
            return Ok(true);
        }
    }
    Ok(false)
}
