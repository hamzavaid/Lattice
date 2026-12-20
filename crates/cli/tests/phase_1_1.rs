//! CLI contract for issue #11. See QUALITY.md for verification evidence.

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use tempfile::TempDir;

struct Profile {
    _temporary: TempDir,
    home: PathBuf,
    checkout: PathBuf,
}

impl Profile {
    fn new() -> Self {
        let temporary = tempfile::tempdir().expect("create isolated profile");
        let home = temporary.path().join("home");
        let checkout = temporary.path().join("checkout");
        fs::create_dir(&home).unwrap();
        fs::create_dir(&checkout).unwrap();
        fs::write(checkout.join("README.md"), b"synthetic checkout\n").unwrap();
        Self {
            _temporary: temporary,
            home,
            checkout,
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_lattice"))
            .args(args)
            .current_dir(&self.checkout)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("APPDATA", self.home.join("AppData/Roaming"))
            .env("LOCALAPPDATA", self.home.join("AppData/Local"))
            .env("XDG_CONFIG_HOME", self.home.join("config"))
            .env("XDG_DATA_HOME", self.home.join("data"))
            .env("XDG_STATE_HOME", self.home.join("state"))
            .env("LATTICE_HOME", self.home.join("lattice"))
            .env_remove("LATTICE_TOKEN")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("launch lattice CLI");

        // A status command must terminate even without an interactive client.
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if child.try_wait().expect("inspect CLI exit").is_some() {
                return child.wait_with_output().expect("collect CLI output");
            }
            if Instant::now() >= deadline {
                child.kill().expect("terminate stalled CLI");
                child.wait().expect("reap stalled CLI");
                panic!("status command did not terminate within ten seconds");
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn assert_checkout_unchanged(&self) {
        let entries: Vec<_> = fs::read_dir(&self.checkout)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries, [OsString::from("README.md")]);
        assert_eq!(
            fs::read(self.checkout.join("README.md")).unwrap(),
            b"synthetic checkout\n"
        );
    }
}

#[test]
fn clean_profile_reports_zero_projects_and_exits_offline() {
    let profile = Profile::new();
    let output = profile.run(&["status", "--json"]);
    assert!(output.status.success(), "{:?}", output);
    assert!(output.stderr.is_empty(), "{:?}", output);

    let status: Value = serde_json::from_slice(&output.stdout)
        .expect("stdout must contain exactly one valid JSON document");
    assert_eq!(status["project_count"].as_u64(), Some(0));
    // This checks the CLI's advertised state. Runtime verification must
    // independently check for socket creation on each supported platform.
    assert_eq!(status["listening"].as_bool(), Some(false));
    profile.assert_checkout_unchanged();
}

#[test]
fn invalid_option_returns_actionable_error_and_preserves_machine_output() {
    let profile = Profile::new();
    let output = profile.run(&["status", "--json", "--invalid-option"]);
    assert!(!output.status.success());

    let stderr = String::from_utf8(output.stderr).expect("UTF-8 diagnostic");
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 machine output");
    if !stdout.trim().is_empty() {
        serde_json::from_str::<Value>(&stdout).expect("machine output must remain valid JSON");
    }
    assert!(
        stderr.contains("--invalid-option") || stdout.contains("--invalid-option"),
        "diagnostic must identify the rejected option"
    );
    profile.assert_checkout_unchanged();
}
