use crate::{access, print_json};
use lattice_core::{
    memory::{Lifecycle, MemoryError, MemoryFilter},
    Config,
};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    io::{self, Read},
    path::Path,
};

const USAGE: &str = "Usage: lattice memory <create|list|query|get|history|update|restore|check|confirm|lifecycle|conflict|resolve-conflict|propose|proposals|approve|reject|shared|revoke-shared|export|import|guidance|developer-guidance>";
const MAX_INPUT: u64 = 4 * 1024 * 1024;

fn input<T: DeserializeOwned>() -> Result<T, String> {
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Unable to read JSON input")?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err("JSON input exceeds 4 MiB".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "Invalid JSON input".into())
}

fn version(value: &str) -> Result<i64, String> {
    value
        .parse()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| "Expected a positive revision number".into())
}

fn checkout(args: &[String]) -> Result<Option<&Path>, String> {
    match args {
        [] => Ok(None),
        [path] => Ok(Some(Path::new(path))),
        _ => Err(USAGE.into()),
    }
}

fn result<T: Serialize>(value: Result<T, MemoryError>) -> Result<(), String> {
    match value {
        Ok(value) => print_json(&value),
        Err(MemoryError::RevisionConflict(conflict)) => {
            print_json(&serde_json::json!({"revision_conflict": conflict}))?;
            Err("Memory revision changed; reconcile against the current version".into())
        }
        Err(error) => Err(error.to_string()),
    }
}

pub(super) fn run(config: &Config, args: &[String]) -> Result<(), String> {
    let access = access(config)?;
    match args {
        [command, project, rest @ ..] if command == "create" => {
            result(access.create_memory(project, checkout(rest)?, input()?))
        }
        [command, project, rest @ ..] if command == "list" => {
            result(access.list_memory(project, checkout(rest)?, MemoryFilter::default()))
        }
        [command, project, rest @ ..] if command == "query" => {
            result(access.list_memory(project, checkout(rest)?, input()?))
        }
        [command, project, id] if command == "get" => result(access.get_memory(project, id)),
        [command, project, id] if command == "history" => {
            result(access.memory_history(project, id))
        }
        [command, project, id, expected] if command == "update" => {
            result(access.update_memory(project, id, version(expected)?, input()?))
        }
        [command, project, id, expected, previous] if command == "restore" => {
            result(access.restore_memory(
                project,
                id,
                version(expected)?,
                version(previous)?,
                &input::<String>()?,
            ))
        }
        [command, project, id, expected, path] if command == "check" => {
            result(access.check_memory_evidence(project, id, version(expected)?, Path::new(path)))
        }
        [command, project, id, expected] if command == "confirm" => result(access.confirm_memory(
            project,
            id,
            version(expected)?,
            input::<Option<String>>()?.as_deref(),
        )),
        [command, project, id, expected, lifecycle] if command == "lifecycle" => {
            let lifecycle = match lifecycle.as_str() {
                "Active" => Lifecycle::Active,
                "Archived" => Lifecycle::Archived,
                "Superseded" => Lifecycle::Superseded,
                _ => return Err("Expected Active, Archived, or Superseded".into()),
            };
            result(access.set_memory_lifecycle(
                project,
                id,
                version(expected)?,
                lifecycle,
                &input::<String>()?,
            ))
        }
        [command, project, left, left_version, right, right_version]
            if command == "conflict" || command == "resolve-conflict" =>
        {
            let left = (left.as_str(), version(left_version)?);
            let right = (right.as_str(), version(right_version)?);
            let reason = input::<String>()?;
            if command == "conflict" {
                result(access.link_memory_conflict(project, left, right, &reason))
            } else {
                result(access.resolve_memory_conflict(project, left, right, &reason))
            }
        }
        [command, project, id, expected] if command == "propose" => {
            result(access.propose_promotion(project, id, version(expected)?))
        }
        [command, project] if command == "proposals" => {
            result(access.list_promotion_proposals(project))
        }
        [command, project, proposal, expected] if command == "approve" => {
            result(access.approve_promotion(project, proposal, version(expected)?))
        }
        [command, project, proposal] if command == "reject" => {
            result(access.reject_promotion(project, proposal, &input::<String>()?))
        }
        [command] if command == "shared" => result(access.list_shared_memory()),
        [command, proposal] if command == "revoke-shared" => {
            result(access.revoke_shared_memory(proposal, &input::<String>()?))
        }
        [command, project, rest @ ..] if command == "export" => {
            let include_personal = rest.iter().any(|arg| arg == "--include-personal");
            let ids: Vec<_> = rest
                .iter()
                .filter(|arg| *arg != "--include-personal")
                .cloned()
                .collect();
            if ids.is_empty() {
                return Err("Select at least one memory ID".into());
            }
            let bundle = access
                .export_memory(project, &ids, include_personal)
                .map_err(|error| error.to_string())?;
            let text = serde_json::to_string_pretty(&bundle)
                .map_err(|_| "Unable to serialize response")?;
            if text.len() as u64 + 1 > MAX_INPUT {
                return Err("Export exceeds 4 MiB; select fewer records".into());
            }
            println!("{text}");
            Ok(())
        }
        [command, project, rest @ ..] if command == "import" => {
            result(access.import_memory(project, checkout(rest)?, input()?))
        }
        [command, project, topic, rest @ ..] if command == "guidance" => {
            result(access.resolve_guidance(project, checkout(rest)?, topic, None))
        }
        [command, project, topic, rest @ ..] if command == "developer-guidance" => result(
            access.resolve_guidance(project, checkout(rest)?, topic, Some(&input::<String>()?)),
        ),
        _ => Err(USAGE.into()),
    }
}
