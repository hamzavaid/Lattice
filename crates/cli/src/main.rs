use lattice_core::{access::Access, status, Config};
use std::{env, path::PathBuf, process::ExitCode};

mod memory;

fn config() -> Result<Config, String> {
    let data_root = env::var_os("LATTICE_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            if cfg!(windows) {
                env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Lattice"))
            } else if cfg!(target_os = "macos") {
                env::var_os("HOME")
                    .map(|p| PathBuf::from(p).join("Library/Application Support/Lattice"))
            } else {
                env::var_os("XDG_DATA_HOME")
                    .map(|p| PathBuf::from(p).join("lattice"))
                    .or_else(|| {
                        env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share/lattice"))
                    })
            }
        })
        .ok_or("No local data root available; set LATTICE_HOME")?;
    if !data_root.is_absolute() {
        return Err("LATTICE_HOME must be an absolute path".into());
    }
    Ok(Config { data_root })
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string()
                .map_err(|_| "Arguments must be valid Unicode".to_string())
        })
        .collect::<Result<_, _>>()?;
    let config = config()?;
    match args.as_slice() {
        [command, rest @ ..] if command == "status" => run_status(&config, rest),
        [command, rest @ ..] if command == "project" => run_project(&config, rest),
        [command, rest @ ..] if command == "auth" => run_auth(&config, rest),
        [command, rest @ ..] if command == "privacy" => run_privacy(&config, rest),
        [command, rest @ ..] if command == "memory" => memory::run(&config, rest),
        _ => Err(
            "Usage: lattice status [--json] | lattice project <register|list|resolve|relink> | lattice auth <init|grant|revoke|audit> | lattice privacy check | lattice memory <command>"
                .into(),
        ),
    }
}

fn run_status(config: &Config, arguments: &[String]) -> Result<(), String> {
    let mut json = false;
    for argument in arguments {
        if argument == "--json" && !json {
            json = true;
        } else {
            let option = if argument.starts_with("--")
                && argument.len() <= 40
                && argument
                    .bytes()
                    .all(|byte| byte.is_ascii_alphabetic() || byte == b'-')
            {
                argument.as_str()
            } else {
                "[redacted]"
            };
            return Err(format!(
                "Invalid option: {option}. Usage: lattice status [--json]"
            ));
        }
    }
    let result = match env::var("LATTICE_TOKEN") {
        Ok(token) => Access::open(&config.data_root, &token)
            .and_then(|access| access.status())
            .map_err(|e| e.to_string())?,
        Err(env::VarError::NotPresent) => status(config),
        Err(_) => return Err("Access denied".into()),
    };
    if json {
        println!(
            "{}",
            serde_json::to_string(&result).map_err(|e| e.to_string())?
        );
    } else {
        println!("Projects: {}\nListening: no", result.project_count);
        if let Some(metrics) = result.retrieval {
            println!(
                "Retrieval responses: {}\nRetrieval bytes: {}\nSkipped repeats: {}",
                metrics.responses, metrics.response_bytes, metrics.skipped_repeats
            );
            match metrics.estimated_tokens_avoided {
                Some(value) => println!("Estimated tokens avoided (UTF-8 bytes): {value}"),
                None => println!("Estimated tokens avoided: unavailable"),
            }
        }
    }
    Ok(())
}

fn run_project(config: &Config, arguments: &[String]) -> Result<(), String> {
    let usage = "Usage: lattice project register <root>... | list | resolve <path> | relink <project-id> <checkout-id> <new-root> --confirm";
    match arguments {
        [command, roots @ ..] if command == "register" && !roots.is_empty() => {
            let roots: Vec<_> = roots.iter().map(PathBuf::from).collect();
            let registry = access(config)?;
            let result = registry.register(&roots).map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::to_string(&result).map_err(|e| e.to_string())?
            );
        }
        [command] if command == "list" => {
            let registry = access(config)?;
            println!(
                "{}",
                serde_json::to_string(&registry.list().map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?
            );
        }
        [command, path] if command == "resolve" => {
            let registry = access(config)?;
            println!(
                "{}",
                serde_json::to_string(
                    &registry
                        .resolve(&PathBuf::from(path))
                        .map_err(|e| e.to_string())?
                )
                .map_err(|e| e.to_string())?
            );
        }
        [command, project, checkout, path, confirm]
            if command == "relink" && confirm == "--confirm" =>
        {
            let registry = access(config)?;
            let result = registry
                .relink(project, checkout, &PathBuf::from(path), true)
                .map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::to_string(&result).map_err(|e| e.to_string())?
            );
        }
        _ => return Err(usage.into()),
    }
    Ok(())
}

fn access(config: &Config) -> Result<Access, String> {
    let token = env::var("LATTICE_TOKEN")
        .map_err(|_| "Access denied; supply an authorized LATTICE_TOKEN".to_string())?;
    Access::open(&config.data_root, &token).map_err(|e| e.to_string())
}

fn print_json(value: &impl serde::Serialize) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string(value).map_err(|_| "Unable to serialize response")?
    );
    Ok(())
}

fn run_auth(config: &Config, args: &[String]) -> Result<(), String> {
    match args {
        [command] if command == "init" => {
            if env::var_os("LATTICE_TOKEN").is_some() { return Err("Access denied".into()); }
            let token = Access::initialize(&config.data_root).map_err(|e| e.to_string())?;
            print_json(&serde_json::json!({"token": token}))
        }
        [command, rest @ ..] if command == "grant" => {
            let global = rest.iter().any(|arg| arg == "--global");
            let projects = rest.iter().filter(|arg| *arg != "--global").cloned().collect::<Vec<_>>();
            let grant = access(config)?.grant(&projects, global).map_err(|e| e.to_string())?;
            print_json(&grant)
        }
        [command, display_name] if command == "create-agent" => {
            print_json(&access(config)?.create_agent(display_name).map_err(|e| e.to_string())?)
        }
        [command, agent, expires_at, rest @ ..] if command == "grant-session" => {
            let expiry = expires_at.parse::<i64>().map_err(|_| "Expiry must be Unix seconds")?;
            let global = rest.iter().any(|arg| arg == "--global");
            let projects = rest.iter().filter(|arg| *arg != "--global").cloned().collect::<Vec<_>>();
            let grant = access(config)?.grant_session(agent, &projects, global, expiry).map_err(|e| e.to_string())?;
            print_json(&grant)
        }
        [command, project, checkout] if command == "briefing" => {
            print_json(&access(config)?.session_briefing(project, &PathBuf::from(checkout)).map_err(|e| e.to_string())?)
        }
        [command, session] if command == "revoke" => {
            access(config)?.revoke(session).map_err(|e| e.to_string())?;
            print_json(&serde_json::json!({"revoked": true}))
        }
        [command] if command == "audit" => print_json(&access(config)?.audit().map_err(|e| e.to_string())?),
        _ => Err("Usage: lattice auth init | grant <project-id>... [--global] | create-agent <name> | grant-session <agent-id> <expiry-unix-seconds> <project-id>... [--global] | briefing <project-id> <checkout> | revoke <session-id> | audit".into()),
    }
}

fn run_privacy(config: &Config, args: &[String]) -> Result<(), String> {
    let (project, path, allow_override) = match args {
        [command, project, path] if command == "check" => (project, path, false),
        [command, project, path, flag] if command == "check" && flag == "--override" => {
            (project, path, true)
        }
        _ => return Err("Usage: lattice privacy check <project-id> <path> [--override]".into()),
    };
    print_json(
        &access(config)?
            .prepare_file(project, &PathBuf::from(path), allow_override)
            .map_err(|e| e.to_string())?,
    )
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", lattice_core::privacy::safe_diagnostic(&error));
            ExitCode::from(2)
        }
    }
}
