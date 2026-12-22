use super::{relative, IndexError};
use crate::{access::Access, privacy, project::Checkout};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatus {
    pub available: bool,
    pub branch: Option<String>,
    pub revision: Option<String>,
    pub shallow: bool,
    pub changes: Vec<GitChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitChange {
    pub path: PathBuf,
    pub previous_path: Option<PathBuf>,
    pub staged: bool,
    pub unstaged: bool,
    pub deleted: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct History {
    pub available: bool,
    pub complete: bool,
    pub commits: Vec<Commit>,
}

#[derive(Debug, Serialize)]
pub struct Commit {
    pub revision: String,
}

fn command(root: &Path, args: &[&str]) -> Option<String> {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let mut child = command
        .arg("-C")
        .arg(root)
        .args(["--no-optional-locks", "--no-pager", "--literal-pathspecs"])
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env_remove("LATTICE_TOKEN")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut bytes = Vec::new();
    let read = child.stdout.take()?.take(1_048_577).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > 1_048_576 {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    if !child.wait().ok()?.success() {
        return None;
    }
    String::from_utf8(bytes).ok()
}

pub(super) fn head(checkout: &Checkout) -> Option<String> {
    command(&checkout.root, &["rev-parse", "--verify", "HEAD"]).map(|value| value.trim().to_owned())
}

fn scope_path(prefix: &str, path: &str) -> Option<PathBuf> {
    let path = Path::new(path.strip_prefix(prefix)?);
    if !relative(path) || privacy::hard_excluded(path) || privacy::soft_excluded(path) {
        return None;
    }
    privacy::safe_text(path.to_str()?).ok()?;
    Some(path.to_owned())
}

pub(super) fn status(checkout: &Checkout) -> GitStatus {
    let root = &checkout.root;
    let Some(prefix) = command(root, &["rev-parse", "--show-prefix"]) else {
        return GitStatus::default();
    };
    let Some(raw) = command(
        root,
        &[
            "-c",
            "status.renames=true",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--",
            ".",
        ],
    ) else {
        return GitStatus::default();
    };
    let mut changes = Vec::new();
    let mut entries = raw.split_terminator('\0');
    while let Some(entry) = entries.next() {
        let Some(code) = entry.as_bytes().get(..2) else {
            return GitStatus::default();
        };
        let Some(path) = entry.get(3..) else {
            return GitStatus::default();
        };
        let previous_path = if code.iter().any(|byte| matches!(byte, b'R' | b'C')) {
            entries
                .next()
                .and_then(|previous| scope_path(prefix.trim_end_matches(['\r', '\n']), previous))
        } else {
            None
        };
        if let Some(path) = scope_path(prefix.trim_end_matches(['\r', '\n']), path) {
            changes.push(GitChange {
                path,
                previous_path,
                staged: !matches!(code[0], b' ' | b'?'),
                unstaged: code[1] != b' ',
                deleted: code.contains(&b'D'),
            });
        }
    }
    GitStatus {
        available: true,
        branch: checkout.branch.clone(),
        revision: head(checkout),
        shallow: command(root, &["rev-parse", "--is-shallow-repository"])
            .is_some_and(|value| value.trim() == "true"),
        changes,
    }
}

impl Access {
    pub fn git_status(&self, project: &str, root: &Path) -> Result<GitStatus, IndexError> {
        Ok(status(&self.index_checkout(project, root)?))
    }

    pub fn git_history(
        &self,
        project: &str,
        root: &Path,
        path: Option<&Path>,
        revision: Option<&str>,
        limit: usize,
    ) -> Result<History, IndexError> {
        let checkout = self.index_checkout(project, root)?;
        // History availability is independent of the size or health of the working-tree status.
        let Some(shallow) = command(&checkout.root, &["rev-parse", "--is-shallow-repository"])
        else {
            return Ok(History::default());
        };
        let path = match path {
            Some(path)
                if relative(path)
                    && !privacy::hard_excluded(path)
                    && !privacy::soft_excluded(path) =>
            {
                let path = path.to_str().ok_or(IndexError::Invalid)?;
                privacy::safe_text(path).map_err(|_| IndexError::Invalid)?;
                path
            }
            Some(_) => return Err(IndexError::Invalid),
            None => ".",
        };
        let revision = revision.unwrap_or("HEAD");
        // Resolve only a literal commit hash or HEAD; revision expressions can select unrelated objects.
        if revision != "HEAD"
            && !(revision.len() >= 7
                && revision.len() <= 64
                && revision.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(IndexError::Invalid);
        }
        let limit = limit.min(1000);
        let count = format!("--max-count={}", limit + 1);
        let Some(raw) = command(
            &checkout.root,
            &[
                "log",
                "--no-show-signature",
                "--no-notes",
                "--format=%H",
                &count,
                revision,
                "--",
                path,
            ],
        ) else {
            return Ok(History::default());
        };
        let mut commits: Vec<_> = raw
            .lines()
            .filter(|line| line.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(|line| Commit {
                revision: line.into(),
            })
            .collect();
        let complete = shallow.trim() == "false" && commits.len() <= limit;
        commits.truncate(limit);
        Ok(History {
            available: true,
            complete,
            commits,
        })
    }
}
