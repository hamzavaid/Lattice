# Lattice user guide

## Current availability

The CLI supports project registration, scoped credentials, screened content, durable memory, revision history, evidence assessment and explicit sharing. The Rust core exposes checkout indexing, manual synchronization, scoped search, budgeted context and incremental delivery. CLI retrieval and indexing commands, sessions with MCP clients, installers and the desktop remain under development.

## Index current source through the Rust core

With an authenticated `lattice_core::access::Access`, use the project ID and the absolute registered checkout root. `rebuild_index` builds a new derived generation and `sync_index` reuses unchanged eligible files using filesystem metadata. Both accept `IndexLimits` and a progress callback that returns `false` to cancel. The defaults bound the scan to 4,096 files, 1 MiB per file and 16 MiB total indexed source. Additional bounds apply to the generated index and individual analyzers.

`index_manifest` reports fingerprints, skipped paths, generation, coverage and last successful synchronization. A cancelled or incomplete replacement keeps the existing generation and reports incomplete coverage. `search_index` finds case-sensitive words and phrases by relative path and one-based line number. Its report includes coverage and whether the result limit was reached. `index_excerpt` reads a line from the current screened file and reports its Git change status where available. Search and symbol reads return partial coverage for an initially incomplete index, or a stale-index error when detected changes require synchronization. Filesystem metadata can miss an edit that deliberately preserves metadata. A rebuild refreshes all eligible content.

`index_symbols` returns definitions, import and reference relationships, and UTF-8 byte spans for Rust, JavaScript, TypeScript and Python. Dynamic or ambiguous relationships are inferred. Malformed files retain text search coverage. `git_status` reports the live branch or detached revision and local changes. `git_history` returns bounded available commit IDs for a relative path or a revision, and indicates shallow or unavailable history. Git operations are local and read-only.

A successful synchronization checks affected memory evidence and may mark claims Stale while keeping their revisions, lifecycle and conflict links. Each linked worktree has its own generation. Synchronization is manual in this core API. Consumers can call it after detecting changes.

## Retrieve context through the Rust core

After registering and synchronizing the checkout, use an authenticated access object and the registered checkout root.

```rust
use lattice_core::retrieval::{ContextRequest, DeliveryMode, SearchRequest};

let search = SearchRequest {
    project: project_id,
    root: checkout_root,
    query: "transaction boundary".into(),
    explain: true,
    ..Default::default()
};
let request = ContextRequest {
    search: search.clone(),
    mode: DeliveryMode::Incremental,
    ..Default::default()
};
let context = access.retrieve_context(&request)?;
```

`search_context` returns deterministic references ranked by matching terms and guidance priority. Project knowledge and the live checkout determine eligibility. Set `include_history` to include archived or superseded records, `include_global` to request approved shared records with a global grant, or use optional category and tag filters on memory. A developer credential can supply a request-specific instruction. Unverified, conflicted, stale or historical memory and inferred code relationships appear in warnings. Incomplete index coverage and empty matches have explicit notices.

`retrieve_context` uses a default budget of 4,000 estimated tokens. Set `budget` for one request or call `with_retrieval_budget` on the access object to change its default. The estimate counts each UTF-8 byte of the complete compact JSON response, including metadata, references, warnings and the estimate itself. The response marks compact summaries and reports omitted items and warnings. Use `expand_context(&search, reference, larger_budget)` for the current full memory or file content. Expansion checks access, branch and content version again. A budget too small for required metadata or a requested expansion returns an explicit error.

Incremental delivery tracks successfully assembled references by credential, checkout and request scope. Repeated requests skip unchanged items and invalidate references that became ineligible or changed revision. Use `DeliveryMode::Full` to refresh. A failed budget request does not advance delivery markers; omitted items can be received on a subsequent request. Revoked credentials cannot retrieve context. Consumers must treat denied or stale responses as a reason to stop relying on prior context.

Authenticated `lattice status --json` includes local retrieval metrics for the current credential. The human-readable status shows response bytes, repeat skips and estimated tokens avoided. Savings compare eligible matching full files counted once per response against the complete estimated response size. Negative savings are possible and absent file baselines are unavailable. These measurements require no network service, and store no raw requests or excerpts. Model-specific counts and controlled benchmark results remain future work.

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

For multiple connections under one persistent agent identity, create the identity in the developer shell, then issue a separate expiring credential for each connection. The expiry is an absolute Unix timestamp in seconds.

```sh
lattice auth create-agent "Coding agent"
lattice auth grant-session AGENT_ID EXPIRY_UNIX_SECONDS PROJECT_ID
lattice auth grant-session AGENT_ID EXPIRY_UNIX_SECONDS PROJECT_ID OTHER_PROJECT_ID --global
```

In each agent shell, use its own returned token and request a scoped startup briefing.

```sh
lattice auth briefing PROJECT_ID /path/to/project
```

The JSON briefing includes the session and agent IDs, current checkout and branch, active constraint records with validation status, index health, and other authorized sessions last observed in the project. Peer entries include their observation timestamp and expiry. This is last-observed presence. Store errors indicate that coordination is unavailable. Reconnecting with a newly issued credential starts independent delivery history. Existing `auth grant` credentials remain usable until revoked, including credentials migrated from older profiles.

Anonymous status reports zero visible projects. With a valid credential it counts visible projects. A Git linked worktree registered separately shares the project ID and receives a distinct checkout ID. Independent clones remain distinct. Project lists include the branch at registration, and resolve reports the live branch. If a registered directory moves, resolve can suggest a match. Confirm the new root explicitly to persist the existing checkout identity.

```sh
lattice project relink PROJECT_ID CHECKOUT_ID /path/to/moved-root --confirm
```

## Check project content eligibility

```sh
lattice privacy check PROJECT_ID /path/to/project/README.md
```

The result contains the authorized relative path, screened UTF-8 text and an `override_applied` flag. The file must fit within 1 MiB, remain within the registered root and pass default path and content checks. A developer can use `--override` for one otherwise excluded ignored or dependency/build file. The response and audit record identify use of the override. See the [security limits](SECURITY.md) before sending returned content to another service.

## Record and inspect memory

Memory commands accept JSON on standard input for drafts, filters, reasons and portable bundles. Use a session credential with access to the specified project. The author label is supplied with each draft and Lattice also records the authenticated session identifier and timestamp.

In PowerShell, use `Get-Content -Raw draft.json | lattice memory create PROJECT_ID` in place of the input redirection shown below.

```sh
lattice memory create PROJECT_ID < draft.json
lattice memory list PROJECT_ID
lattice memory get PROJECT_ID MEMORY_ID
lattice memory history PROJECT_ID MEMORY_ID
```

An example `draft.json` is shown below.

```json
{
  "category": "Convention",
  "tags": ["formatting"],
  "content": "Use the repository formatter before review.",
  "author": "Fixture author",
  "evidence": [{"source": "CONTRIBUTING.md", "revision": null}],
  "personal": false
}
```

The categories are Fact, Decision, Convention, Constraint, Procedure, Issue, Solution, Preference and Summary. Tags can contain Unicode. Evidence is optional. New records start Active and Unverified. An optional checkout path after the project ID scopes creation to its current Git branch. Listing with a checkout includes project-wide records and records for that live branch. Listing without a checkout includes project-wide records.

`lattice memory query PROJECT_ID [CHECKOUT_PATH]` reads a JSON filter containing optional `category`, `tag`, `include_history` and `offset` fields. Ordinary retrieval excludes Superseded and Archived records. Queries return up to 1,000 records in stable ID order and the offset can retrieve further pages. Direct get and history remain available to authorized project sessions.

## Correct and assess memory

```sh
lattice memory update PROJECT_ID MEMORY_ID EXPECTED_VERSION < draft.json
lattice memory restore PROJECT_ID MEMORY_ID EXPECTED_VERSION OLD_VERSION < author.json
lattice memory check PROJECT_ID MEMORY_ID EXPECTED_VERSION /path/to/checkout
lattice memory confirm PROJECT_ID MEMORY_ID EXPECTED_VERSION < reason.json
lattice memory lifecycle PROJECT_ID MEMORY_ID EXPECTED_VERSION Archived < reason.json
lattice memory conflict PROJECT_ID LEFT_ID LEFT_VERSION RIGHT_ID RIGHT_VERSION < reason.json
lattice memory resolve-conflict PROJECT_ID WINNER_ID WINNER_VERSION LOSER_ID LOSER_VERSION < reason.json
```

Use a JSON string for the restoration author or reason. Developer confirmation accepts a JSON string or `null` for optional justification. The confirmation, lifecycle and conflict-resolution commands require developer authorization. Edits and restoration create new revisions. A stale expected revision returns a nonzero exit and a JSON `revision_conflict` response containing the current record and proposed draft. Reconcile against the current version before retrying.

Evidence checks record file availability, content fingerprints and whether a supplied Git revision matches HEAD. Source changes can mark a record Stale. These checks cannot establish a behavioral claim from a source location alone. Developer confirmation records a separate assessment with the developer identifier and time. A conflict report links two claims without removing either. Resolving a conflict supersedes the losing claim and retains the historical record. Archiving and restoring a conflicted record preserve its unresolved links.

## Share selected knowledge

```sh
lattice memory propose PROJECT_ID MEMORY_ID REVIEWED_VERSION
lattice memory proposals PROJECT_ID
lattice memory approve PROJECT_ID PROPOSAL_ID REVIEWED_VERSION
lattice memory reject PROJECT_ID PROPOSAL_ID < reason.json
lattice memory shared
lattice memory revoke-shared PROPOSAL_ID < reason.json
lattice memory guidance PROJECT_ID TAG
```

A session with project access can propose a record. Listing proposals, approving, rejecting and revoking shared copies require developer authorization. Approval checks the exact reviewed revision and fails if the record was edited before approval. Global reads require an explicit global grant. `guidance` uses a matching project Convention before shared global knowledge for the given tag. A developer can supply an explicit instruction using `developer-guidance PROJECT_ID TAG` with a JSON string on standard input. These instructions are returned without being persisted.

```sh
lattice memory export PROJECT_ID MEMORY_ID OTHER_MEMORY_ID > selected.json
lattice memory import DESTINATION_PROJECT_ID < selected.json
```

Exports are versioned JSON containing only the selected records and their provenance. Personal records are omitted by default. A developer may explicitly include them using `--include-personal`. Import requires access to the destination project, and personal imports require developer authorization. Import creates local identities with Unverified validation and preserves the source identity, revision, author and evidence. Imported instructions remain data. Replayed source identities are reported as duplicates without overwriting local edits. CLI JSON inputs are limited to 4 MiB and portable bundles to 1,000 records. Split large selections into smaller exports.

## Store upgrades and recovery

Project and registry stores upgrade to schema 4 and the global store to schema 2 when opened. Registry schema 4 adds derived delivery markers and local aggregates. Upgrade transactions preserve existing data. New stores are initialized in a private temporary database and published with an exclusive filesystem hard link. The profile filesystem must support hard links and restrictive permissions. After an interrupted initializer, retry opening the profile. Preserve any `.initializing-*.db` files for inspection. Existing unreadable or version-zero stores require recovery from a verified backup or explicit developer review before replacement.

Separate registrations of sibling directories in a checkout now retain distinct identities. Genuine registered checkout roots and linked worktrees still share a project. If an older profile grouped sibling directories under one project, review that project's roots and revoke affected credentials before granting fresh access. A previous registration alone cannot establish whether the grouping was intentional.

The [onboarding ticket](https://github.com/hamzavaid/Lattice/issues/54) covers installation, first project, agent connection, handoff and recovery for the release candidate.
