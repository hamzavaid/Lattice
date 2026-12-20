# Contributing to Lattice

Lattice is in pre-implementation. Documentation and issue review are possible with Git and a Markdown editor. The [workspace bootstrap](https://github.com/hamzavaid/Lattice/issues/11) will establish the Rust toolchain, Cargo workspace, and platform checks. No minimum Rust version has been selected.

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

### Available today

Review new files as well as tracked diffs. Run these checks from the repository root.

```sh
git status --short --branch
git diff --check
git diff --cached --check
git check-ignore -v .planning/example.md .agent-cache/example.json .lattice/example.db
```

The last command should identify an ignore rule for each local path. Check relative links, section anchors, and issue references in edited guides. Review new Markdown directly because unstaged, untracked files do not appear in a regular diff. Inspect the staged file list before committing. Public guides in `docs/` belong in version control.

### Once the Cargo workspace exists

Use the assigned ticket's focused verification command first. These are proposed workspace checks until the manifest and CI establish the exact commands.

| Command | Evidence |
| --- | --- |
| `cargo fmt --all -- --check` | Rust formatting |
| `cargo clippy --workspace --all-targets -- -D warnings` | Lint findings across workspace targets |
| `cargo test --workspace` | Unit and integration behavior |
| `cargo build --workspace --release --locked` | Release compilation with the committed lockfile |

Keep unit tests near the domain rule and integration tests in the owning package's `tests/` directory. Use process-level tests for CLI output, stdio protocol behavior, competing claims, and crash recovery. Run platform, desktop, packaging, and client checks where the change affects them. See [QUALITY.md](QUALITY.md) for release evidence.

## Pull request checklist

- [ ] Link the issue and identify the acceptance criteria covered.
- [ ] Include the relevant commands, exit results, platforms, failures, and checks still outstanding.
- [ ] Document any migration, rollback, compatibility, or privacy implications.
- [ ] Review staged content for private data and accidental scope changes.

For a suspected vulnerability, follow [SECURITY.md](SECURITY.md) before sharing details.
