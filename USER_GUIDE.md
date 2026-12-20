# Lattice user guide

## Current availability

The foundation CLI runs from source on Windows, Linux and macOS. Memory search, indexing, sessions with MCP clients, installers and the desktop remain under development.

## Build and check status

Install the pinned toolchain and build prerequisites described in [CONTRIBUTING.md](CONTRIBUTING.md). Run the following from the repository root.

```sh
cargo build --workspace --release --locked
cargo run -p lattice -- status --json
```

A clean profile reports `{"project_count":0,"listening":false}`. The examples below use `lattice` for the built CLI (`target/release/lattice` or `target/release/lattice.exe`). All project, authorization and privacy commands return JSON on success. Invalid arguments and errors exit nonzero with diagnostics on standard error.

Choose a dedicated absolute profile directory with `LATTICE_HOME` to isolate or relocate the data. Otherwise, the CLI uses the platform user data directory. Registry and global databases and each project database live in its `stores` directory. Keep a portable profile's entire directory with its databases. Close writers before making or restoring a verified snapshot. Preserve unreadable or unsupported databases for recovery.

## Register projects and authorize sessions

In a trusted developer shell, initialize the profile once, before providing agents access.

```sh
lattice auth init
```

Save the returned developer token securely. Supply it through the `LATTICE_TOKEN` environment variable of a trusted developer process. Avoid recording it in command arguments, shell history, transcripts or repository files. Project IDs and checkout IDs are returned by registration.

```sh
lattice project register /path/to/project
lattice project register /path/to/first-root /path/to/second-root
lattice project list
lattice project resolve /path/to/project/subdirectory
lattice auth grant PROJECT_ID
lattice auth grant PROJECT_ID OTHER_PROJECT_ID --global
```

Use the granted session token as `LATTICE_TOKEN` in the agent process. The agent can list and resolve its granted projects. A supplied path does not grant access. The developer can revoke the session using its returned session ID and inspect the audit history.

```sh
lattice auth revoke SESSION_ID
lattice auth audit
```

Anonymous status reports zero visible projects. With a valid credential it counts visible projects. A Git linked worktree registered separately shares the project ID and receives a distinct checkout ID. Independent clones remain distinct. Project lists include the branch at registration, and resolve reports the live branch. If a registered directory moves, resolve can suggest a match. Confirm the new root explicitly to persist the existing checkout identity.

```sh
lattice project relink PROJECT_ID CHECKOUT_ID /path/to/moved-root --confirm
```

## Check project content eligibility

```sh
lattice privacy check PROJECT_ID /path/to/project/README.md
```

The result contains the authorized relative path, screened UTF-8 text and an `override_applied` flag. The file must fit within 1 MiB, remain within the registered root and pass default path and content checks. A developer can use `--override` for one otherwise excluded ignored or dependency/build file. The response and audit record identify use of the override. See the [security limits](SECURITY.md) before sending returned content to another service.

The [onboarding ticket](https://github.com/hamzavaid/Lattice/issues/54) covers installation, first project, agent connection, handoff and recovery for the release candidate.
