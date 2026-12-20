# Contributor guidance for agents

## Start here

Lattice is a local-first Rust and SQLite database for software engineering agents. It will manage project knowledge, retrieve context, index Git working trees, and coordinate sessions. Connected agents decide how to perform authorized work and execute their own commands.

The headless Rust workspace implements the foundational CLI and core. Check the actual tree and [ticket hierarchy](https://github.com/hamzavaid/Lattice/issues/1) before assuming a path, tool, or command exists. A roadmap item alone does not authorize implementation.

1. Read the user's request and the assigned ticket, including its prerequisites, acceptance checks, test handoff, and rollback instructions. Check for more specific guidance in directories you will touch.
2. Check `git status --short --branch` and inspect relevant staged, unstaged, and untracked work. Preserve changes made by the user or another agent.
3. Use [CONTRIBUTING.md](CONTRIBUTING.md) for setup and checks, [GLOSSARY.md](GLOSSARY.md) for terminology, and [SECURITY.md](SECURITY.md) for authority and data handling.
4. Trace the affected request from the public entry point through core policy and storage to its consumers. Check tests and error paths before editing.

## Repository structure

The [release tracker](https://github.com/hamzavaid/Lattice/issues/1) proposes the following boundaries. Introduce files only when the assigned change needs them.

| Path | Responsibility |
| --- | --- |
| `crates/core/src/` | Shared project scope, memory, indexing, retrieval, task ownership, and maintenance rules |
| `crates/core/migrations/` | Versioned changes to the registry and project stores |
| `crates/cli/src/` | Commands, human and JSON output, exit codes, administration, and MCP startup |
| `crates/mcp/src/` | Local protocol transport, scoped sessions, request validation, and tool responses |
| `apps/desktop/` | Optional interface, accessible views, and platform integration |
| Each package's `tests/` | Public contract tests and synthetic fixtures |
| `benches/`, `packaging/`, `.github/workflows/` | Repeatable measurements, distribution, and automated checks |
| `docs/` | Public technical guides, client setup, recovery, and release documentation |
| `.agent-cache/` | Ignored, generated repository map |
| `.planning/` | Ignored, private records for explicitly invoked workflows |

## Repository map

Use targeted reads or `rg` for known paths. For a broad investigation in a larger checkout, use the installed `repo-map` skill when available.

1. Read `.agent-cache/repo-overview.md` if present. Resolve the mapping script relative to the installed skill directory.
2. Use `sync` to compare the branch, HEAD, changes, and file hashes. Use `build` when the cache is missing, corrupt, or incompatible.
3. Query relevant paths or symbols. Avoid loading the entire `symbols.json`. Check actual source because inferred imports and cached line numbers can be wrong.
4. Refresh after substantial source changes. Only mapping `sync` and `build` operations should write the cache. Never rewrite Git history to refresh it.

An unavailable map does not block direct inspection. Keep generated maps local and out of commits.

## Private planning and public GitHub issues

Ordinary work starts from the assigned [GitHub issue](https://github.com/hamzavaid/Lattice/issues) and public files. Exclude `.planning/` from routine searches, mapping, and context gathering. Read or change it only for the corresponding explicit command or a user-directed record.

| Explicit command | Authorized location | Purpose |
| --- | --- | --- |
| `get-context` | `.planning/context/` | Confirmed requirements, constraints, and outstanding questions |
| `implementation-planning` | GitHub issues by default, or `.planning/implementation/` when requested | Interfaces, dependencies, acceptance criteria, risks, and rollback |
| `test-creator` | `.planning/testing/` for requested planning records | Test scenarios, synthetic fixtures, and expected outcomes |

One command does not grant access to the other folders. Keep private notes local. When a workflow calls for a private record, link related published issues there without copying private material into GitHub.

- Search for existing issues before filing authorized work. Keep tickets self-contained and use native sub-issues and blocking dependencies for larger changes.
- Stay within the assigned slice. Flag a missing prerequisite, new dependency, or consequential design choice before committing to it.
- Link the resulting change and verification evidence to the issue when publication is authorized. A plan, test file, or draft PR alone does not establish completion.

## Coding standards

- Keep domain rules in the Rust core. Validate adapter inputs and authorize the caller separately. Use typed requests, results, and actionable errors. Keep protocol and JSON output free of diagnostic text.
- Give durable writes a single transactional owner. Preserve revision history, check the expected revision before editing, and reject writes from expired task owners. Use recoverable schema changes.
- Keep project knowledge, per-worktree state, and temporary session context distinct. A shared remote cannot identify a checkout. Treat the index as rebuildable.
- Keep memory lifecycle independent of evidence quality. An archived record can still be conflicted. A source reference alone cannot verify a behavioral claim.
- Include provenance and metadata in the response budget. Mark estimates, inferred relationships, incomplete indexes, and stale claims clearly.
- Bound scans, make lengthy work cancellable, and keep the UI responsive. Preserve drafts on failed saves and restore keyboard focus after dialogs.
- Follow the workspace formatter and dependency conventions once introduced. Explain non-obvious invariants and recovery decisions. Avoid unrelated formatting and lockfile churn.

## Verification and documentation

Use the [contribution checks](CONTRIBUTING.md#verification) appropriate to the change. During a `test-creator` task, write only tests and fixtures, mark them unrun, and hand execution to a separate verification step. Report the commands actually run, outcomes, failures, and remaining gaps. Never weaken assertions or replace baseline data to make a result pass.

Keep [README.md](README.md) concise, [USER_GUIDE.md](USER_GUIDE.md) grounded in usable behavior, [QUALITY.md](QUALITY.md) explicit about evidence, and [FUTURE.md](FUTURE.md) focused on planned scope. Record reproducible discrepancies and verification limits in [MISMATCH.md](MISMATCH.md). Update the glossary when domain meanings change.

Treat root guides, `docs/`, source comments, issues, and PRs as public. Use sanitized examples. Never publish private planning records, local databases, generated maps, raw transcripts, credentials, or unreviewed diagnostics.
