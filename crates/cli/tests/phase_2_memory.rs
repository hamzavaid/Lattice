//! Exercise the Phase 2 public CLI across independent invocations.
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

fn run(profile: &Path, token: Option<&str>, args: &[&str], input: Option<&Value>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lattice"));
    command
        .env("LATTICE_HOME", profile)
        .env_remove("LATTICE_TOKEN")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(token) = token {
        command.env("LATTICE_TOKEN", token);
    }
    let mut child = command.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    if let Some(input) = input {
        stdin
            .write_all(&serde_json::to_vec(input).unwrap())
            .unwrap();
    }
    drop(stdin);
    child.wait_with_output().unwrap()
}

fn success(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn memory_cli_round_trip_revision_conflict_and_deliberate_sharing() {
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("profile");
    let root = temp.path().join("project");
    let second_root = temp.path().join("destination");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&second_root).unwrap();
    let init = success(run(&profile, None, &["auth", "init"], None));
    let token = init["token"].as_str().unwrap();
    let registered = success(run(
        &profile,
        Some(token),
        &["project", "register", root.to_str().unwrap()],
        None,
    ));
    let project = registered["id"].as_str().unwrap();
    let destination = success(run(
        &profile,
        Some(token),
        &["project", "register", second_root.to_str().unwrap()],
        None,
    ));
    let target = destination["id"].as_str().unwrap();
    let grant = success(run(
        &profile,
        Some(token),
        &["auth", "grant", project, "--global"],
        None,
    ));
    let agent = grant["token"].as_str().unwrap();
    let mut draft = json!({"category":"Convention","tags":["format"],"content":"Use tabs","author":"Fixture author","evidence":[]});
    let created = success(run(
        &profile,
        Some(agent),
        &["memory", "create", project],
        Some(&draft),
    ));
    let id = created["id"].as_str().unwrap();
    assert_eq!(created["validation"], "Unverified");
    assert_eq!(
        success(run(
            &profile,
            Some(agent),
            &["memory", "list", project],
            None
        )),
        json!([created])
    );
    draft["content"] = json!("Use two spaces");
    let updated = success(run(
        &profile,
        Some(agent),
        &["memory", "update", project, id, "1"],
        Some(&draft),
    ));
    assert_eq!(updated["version"], 2);
    draft["content"] = json!("Competing editor");
    let conflict = run(
        &profile,
        Some(agent),
        &["memory", "update", project, id, "1"],
        Some(&draft),
    );
    assert!(!conflict.status.success());
    let response: Value = serde_json::from_slice(&conflict.stdout).unwrap();
    assert_eq!(response["revision_conflict"]["current"]["version"], 2);
    assert_eq!(
        response["revision_conflict"]["proposed"]["content"],
        "Competing editor"
    );
    let confirmed = success(run(
        &profile,
        Some(token),
        &["memory", "confirm", project, id, "2"],
        Some(&json!("Developer reviewed fixture")),
    ));
    assert_eq!(confirmed["validation"], "Verified");
    let proposal = success(run(
        &profile,
        Some(agent),
        &["memory", "propose", project, id, "3"],
        None,
    ));
    let proposal_id = proposal["id"].as_str().unwrap();
    assert!(!run(
        &profile,
        Some(agent),
        &["memory", "approve", project, proposal_id, "3"],
        None
    )
    .status
    .success());
    assert_eq!(
        success(run(&profile, Some(agent), &["memory", "shared"], None)),
        json!([])
    );
    let shared = success(run(
        &profile,
        Some(token),
        &["memory", "approve", project, proposal_id, "3"],
        None,
    ));
    assert_eq!(
        success(run(&profile, Some(agent), &["memory", "shared"], None)),
        json!([shared])
    );
    let export = success(run(
        &profile,
        Some(agent),
        &["memory", "export", project, id],
        None,
    ));
    assert!(!run(
        &profile,
        Some(agent),
        &["memory", "import", target],
        Some(&export)
    )
    .status
    .success());
    let imported = success(run(
        &profile,
        Some(token),
        &["memory", "import", target],
        Some(&export),
    ));
    assert_eq!(imported["imported"][0]["origin"]["memory_id"], id);
    assert_eq!(imported["imported"][0]["validation"], "Unverified");
    let replay = success(run(
        &profile,
        Some(token),
        &["memory", "import", target],
        Some(&export),
    ));
    assert_eq!(replay["duplicates"], json!([id]));
    assert_eq!(
        success(run(
            &profile,
            Some(agent),
            &["memory", "history", project, id],
            None
        ))
        .as_array()
        .unwrap()
        .len(),
        3
    );
}
