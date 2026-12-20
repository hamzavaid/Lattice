# Contributing to Lattice

The headless workspace uses Rust 1.85 (pinned to 1.85.1 in `rust-toolchain.toml`), Cargo and Git. On Windows use the MSVC toolchain and Visual Studio C++ build tools; on Linux and macOS install a C compiler for bundled SQLite. CI exercises Windows Server 2022, Ubuntu 24.04 and macOS 15. The desktop is optional and outside the foundation build.

## Get oriented

From a fresh directory, clone the public repository and inspect the worktree.

```sh
git clone https://github.com/hamzavaid/Lattice.git
cd Lattice
git status --short --branch
```

For an existing checkout, start with the status command. Read the [glossary](GLOSSARY.md), [security boundaries](SECURITY.md), and the relevant [implementation ticket](https://github.com/hamzavaid/Lattice/issues/1). Agents should also read [AGENTS.md](AGENTS.md).

## Work on one ticket

1. Check the issue's blockers and assigned scope. Confirm the public input, expected output, failure behavior, and safe rollback. Proposed paths may change as the code evolves.
2. Check for overlapping contributions. Keep unrelated edits and generated files out of the change.
3. For a functional change, establish an observable failing case when practical. Use temporary project roots and databases, synthetic data, controlled clocks, and local Git fixtures.
4. Implement the smallest complete behavior. Keep authorization in the core so CLI, MCP, and desktop callers get consistent results. Preserve user data across errors and upgrades.
5. Update the relevant guide and link the issue in the pull request. Explain any public contract, migration, dependency, or recovery change.

## Verification

### Repository checks

Review new files as well as tracked diffs. Run these checks from the repository root.

```sh
git status --short --branch
git diff --check
git diff --cached --check
git check-ignore -v .planning/example.md .agent-cache/example.json .lattice/example.db
```

The last command should identify an ignore rule for each local path. Check relative links, section anchors, and issue references in edited guides. Review new Markdown directly because unstaged, untracked files do not appear in a regular diff. Inspect the staged file list before committing. Public guides in `docs/` belong in version control.

### Cargo workspace checks

Use the assigned ticket's focused verification command first. From the repository root, run the same checks as the [foundation workflow](.github/workflows/ci.yml).

| Command | Evidence |
| --- | --- |
| `cargo fmt --all -- --check` | Rust formatting |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Lint findings across workspace targets |
| `cargo test --workspace --locked` | Unit and integration behavior |
| `cargo build --workspace --release --locked` | Release compilation with the committed lockfile |

Keep unit tests near the domain rule and integration tests in the owning package's `tests/` directory. Use process-level tests for CLI output, stdio protocol behavior, competing claims, and crash recovery. Run platform, desktop, packaging, and client checks where the change affects them. See [QUALITY.md](QUALITY.md) for release evidence.

## Pull request checklist

- [ ] Link the issue and identify the acceptance criteria covered.
- [ ] Include the relevant commands, exit results, platforms, failures, and checks still outstanding.
- [ ] Document any migration, rollback, compatibility, or privacy implications.
- [ ] Review staged content for private data and accidental scope changes.

For a suspected vulnerability, follow [SECURITY.md](SECURITY.md) before sharing details.
