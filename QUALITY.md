# Quality and release evidence

Lattice prioritizes correct project knowledge, then relevance, then token efficiency. The checks below define the evidence needed for release. The foundation has local contract and runtime evidence; the complete release scenarios and benchmarks remain untested.

## Foundation verification

The phase 1 contract tests were authored before each implementation. A separate verifier ran the tests first against the runnable missing-behavior scaffold, then against the implemented behavior. Rust 1.85.1 and the Windows MSVC toolchain were used locally. The foundation CI workflow runs formatting, Clippy, workspace tests and the release build on Windows Server 2022, Ubuntu 24.04 and macOS 15. See [workflow runs](https://github.com/hamzavaid/Lattice/actions) for the published matrix evidence.

| Ticket | Focused command | Initial failure | Local Windows evidence |
| --- | --- | --- | --- |
| [#11](https://github.com/hamzavaid/Lattice/issues/11) | `cargo test --workspace --test phase_1_1` | 2 tests failed at the missing status behavior and invalid-option diagnostic | Clean status, JSON, useful errors, checkout unchanged and no observed listening endpoint |
| [#12](https://github.com/hamzavaid/Lattice/issues/12) | `cargo test --workspace --test phase_1_2` | 3 tests failed at unimplemented store opening | Real SQLite restart, rollback, busy timeout, unreadable and unsupported-schema preservation, read-only connection and ACL checks |
| [#13](https://github.com/hamzavaid/Lattice/issues/13) | `cargo test --workspace --test phase_1_3` | 2 tests failed at unimplemented registry opening | Ordinary and multi-root projects, independent clones, linked worktrees, path resolution and confirmed relink across processes |
| [#14](https://github.com/hamzavaid/Lattice/issues/14) | `cargo test --workspace --test phase_1_4` | 1 test failed at unimplemented authorization initialization | Scoped credentials, denied cross-project and administrative calls, live revocation and secret-free audit |
| [#15](https://github.com/hamzavaid/Lattice/issues/15) | `cargo test --workspace --test phase_1_5` | 2 tests failed at unimplemented content preparation and sensitive-text checks | Default exclusions, sensitive text, harmless documents, scoped overrides and diagnostics |

Initial formatting/lint and runtime verification found a Windows-only unused binding, a read-operation mutation boundary, Windows ACL reopening behavior and an ignored lexical path alias. These were corrected. A dependency resolution failure for `globset` was a toolchain compatibility gap, resolved by locking a Rust 1.85-compatible dependency before the #15 behavioral test run. No behavioral RED result was inferred from that setup failure.

Final local results on Windows were 10 passing contract tests, no failures, and exits of zero for `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` and `cargo build --workspace --release --locked`. Independent CLI smoke checks also passed after the alias correction. The Unix-only test was not run locally.

The local socket observation sampled short-lived Windows processes and found no listeners. The `status` request path has no network calls. Actual disk-full behavior and installer, upgrade and full offline isolation are not locally verified. The Unix-only symlink fixture is exercised by Linux/macOS CI.

## Phase 2 local verification

The Phase 2 working tree was verified on Windows with the pinned toolchain. Tests use disposable SQLite profiles, local Git fixtures and synthetic credentials. The Phase 1 regression gate was established against the unchanged foundation before memory implementation.

| Slice | Focused command | Baseline result | Final local result |
| --- | --- | --- | --- |
| Prerequisites [#13](https://github.com/hamzavaid/Lattice/issues/13), [#14](https://github.com/hamzavaid/Lattice/issues/14), [#15](https://github.com/hamzavaid/Lattice/issues/15) | `cargo test --workspace --locked --test phase_2_1` | Exit 1. Sibling registration expanded the existing session grant, quoted JSON credentials passed screening, and a harmless Rust identifier was rejected. Genuine linked worktrees passed. | Exit 0. All four prerequisite tests passed. |
| [#16](https://github.com/hamzavaid/Lattice/issues/16) | `cargo test --workspace --locked --test phase_2_1` | Exit 1 for the new focused memory test due to missing API symbols. No behavioral RED was established for the new feature. | 8 passed, including the prerequisite regressions, all categories, Unicode tags, evidence, branch filtering after restart, v1 store migration, unknown version-zero preservation, concurrent initialization and legacy nested-root metadata. |
| [#17](https://github.com/hamzavaid/Lattice/issues/17) | `cargo test --workspace --locked --test phase_2_2` | Exit 1 due to missing revision API symbols. | 1 passed. Two concurrent editors produce one successful write and one recoverable conflict. Reconciliation and restoration preserve all revisions and authors. |
| [#18](https://github.com/hamzavaid/Lattice/issues/18) | `cargo test --workspace --locked --test phase_2_3` | Exit 1 due to missing validation API symbols. | 1 passed. Source availability does not verify a behavioral claim. Developer confirmation, staleness, linked conflicts, independent lifecycle and historical restoration are covered. |
| [#19](https://github.com/hamzavaid/Lattice/issues/19) | `cargo test --workspace --locked --test phase_2_4` | Exit 1 due to missing sharing API symbols. | 2 passed. Review is revision-specific, pending and rejected proposals remain private, project conventions take precedence, and portable transfer rejects unsafe or malformed input and reports duplicate imports. |
| Public CLI | `cargo test --locked -p lattice --test phase_2_memory` | Exit 1 at the unsupported memory command. | 1 passed using independent CLI invocations, including the structured conflict response, developer approval, denied import and replay. |

The final workspace gates completed with exit 0 for `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` (23 tests passed), `cargo build --workspace --release --locked` and `cargo test --release --locked -p lattice --test phase_2_memory` (1 passed). The Git whitespace and ignore checks passed.

Interface verification covers project and global store migration and scope, JSON requests and replies, expected revisions, distinct validation and lifecycle fields, reviewed promotion snapshots, and versioned portable transfer. The additional migration fixture preserves existing store metadata and verifies that project and global databases receive their own schemas. A separate release CLI exercise passed with project isolation, credential screening, evidence and stale checks, conflict, archive, restore, developer review, denied promotion and import, duplicate import, shared-copy revocation and history across processes.

Linux and macOS Phase 2 verification, actual process-kill and disk-full recovery, alternate profile filesystems and the full release acceptance matrix have not been run. Previously grouped Phase 1 registrations require developer review because the old registry cannot identify intentional multi-root groupings. The CLI uses explicit checks, while automatic background revalidation remains planned.

## Phase 3 local verification

The Phase 3 contracts were independently authored before production changes. The unchanged baseline passed the five focused worktree, privacy and memory-evidence regressions. The new index API had no runnable equivalent on that baseline, so behavioral RED was unavailable. A Windows Git fixture was corrected to keep line endings consistent across checkouts. Migration tests now assert project schema v4 while preserving previous data and separation from registry and global stores.

| Ticket | Focused command | Local Windows result |
| --- | --- | --- |
| [#20](https://github.com/hamzavaid/Lattice/issues/20) | `cargo test --workspace --locked --test phase_3_1` | 3 passed. Unicode and hidden text, excluded and unavailable content, scope, live excerpts, bounded scans and cancelled generation preservation. |
| [#21](https://github.com/hamzavaid/Lattice/issues/21) | `cargo test --workspace --locked --test phase_3_2` | 2 passed. Staged rename, unstaged deletion and edits, linked worktrees, detached revisions, bounded history, shallow and non-Git repositories. |
| [#22](https://github.com/hamzavaid/Lattice/issues/22) | `cargo test --workspace --locked --test phase_3_3` | 1 passed. Rust definitions, scopes, UTF-8 byte spans, direct calls, ambiguous references and malformed-file fallback. |
| [#23](https://github.com/hamzavaid/Lattice/issues/23) | `cargo test --workspace --locked --test phase_3_4` | 1 passed. TypeScript, JavaScript and Python definitions, imports, scopes, uncertain calls and analyzer failure isolation. |
| [#24](https://github.com/hamzavaid/Lattice/issues/24) | `cargo test --workspace --locked --test phase_3_5` | 2 passed. Incremental and fresh fingerprints agree across edits, renames, deletions and branch switches. Interrupted work preserves the prior generation, independent worktrees remain isolated, and affected memory becomes stale while conflicts and lifecycle survive. |

Final local gates exited zero for `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` (32 tests), and `cargo build --workspace --release --locked`. The integration tests exercise the actual public Rust core, temporary SQLite stores, Git and filesystem fixtures. The index is available through the core API; full CLI and MCP adaptation, automatic watching, measured performance and process-kill recovery remain release work. See the [Phase 3 issue](https://github.com/hamzavaid/Lattice/issues/4) for hosted matrix evidence.

## Phase 4 local verification

Independent contract tests were authored before the retrieval implementation. The unchanged baseline passed five focused authorization, sharing and synchronization regressions. The new retrieval API had no runnable equivalent, so the new contracts could not establish behavioral RED on the baseline.

| Ticket | Focused test target | Local Windows result |
| --- | --- | --- |
| [#25](https://github.com/hamzavaid/Lattice/issues/25) | `phase_4_1` | 1 passed. Stable order, project and branch eligibility, guidance precedence, history, uncertainty warnings and stale coverage. |
| [#26](https://github.com/hamzavaid/Lattice/issues/26) | `phase_4_2` | 1 passed. Default and overridden JSON byte estimates, Unicode, compact reference expansion, tiny budgets, changed revisions and scope denial. |
| [#27](https://github.com/hamzavaid/Lattice/issues/27) | `phase_4_3` | 2 passed. Five repeated requests, independent credentials, reopen, revision/archive and branch invalidations, full refresh, revocation and delivery of previously omitted items. |
| [#28](https://github.com/hamzavaid/Lattice/issues/28) | `phase_4_4` | 1 passed. Deduplicated eligible full file baseline, negative savings, repeat accounting, unavailable baseline and per-credential aggregates. |

The final local gates exited zero for `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` (37 tests), and `cargo build --workspace --release --locked`. A release CLI smoke test upgraded a disposable registry from schema 3 to 4, preserved its existing project, credential and metadata, and checked anonymous and authenticated status. A synthetic aggregate exercised the negative savings display. The first smoke fixture lacked a registered root and failed the project count assertion; the corrected complete fixture passed.

The estimates use compact JSON UTF-8 bytes and local matching-file baselines. Actual model token counts, controlled benchmark savings, desktop rendering and transport-level acknowledgement are pending. See [Phase 4](https://github.com/hamzavaid/Lattice/issues/5) for hosted matrix evidence.

## Phase 5.1 local verification

The independent [#29](https://github.com/hamzavaid/Lattice/issues/29) contract `cargo test --workspace --locked --test phase_5_1` passed both tests. Against the unchanged baseline it failed compilation because the named-session and briefing interfaces did not exist. This was an API-availability failure. The existing `phase_1_4` authorization baseline passed.

Formatting, Clippy, the locked workspace test suite (39 tests) and the locked release build passed on Windows. The release CLI verified distinct grants, scoped peer visibility, denial of past expiry and revoked credentials, and unchanged checkout contents. An older release binary created a schema 4 fixture that the new release upgraded to schema 5 while retaining its existing credential and project. All migration and lifecycle assertions passed; the first harness exited with a Windows file-in-use error during temporary-directory cleanup. The fixture was cleaned after the process exited, and a fresh lifecycle smoke test completed with exit zero. Peer presence records last observations and expiry; expiry or revocation prevents further requests. Phase 5 task ownership and recovery checks remain outstanding.

## Acceptance scenarios

The [release checklist](https://github.com/hamzavaid/Lattice/issues/10) requires all ten scenarios. Use Lattice's own repository and independent fixtures with known answers. Keep real client evidence separate from simulated protocol checks.

| Scenario | Required observation | Evidence owner |
| --- | --- | --- |
| 1. Discovery | An agent identifies project structure and conventions with supporting evidence. | [#50](https://github.com/hamzavaid/Lattice/issues/50) |
| 2. Reuse | A second session continues from saved findings without repeating the investigation. | [#50](https://github.com/hamzavaid/Lattice/issues/50) |
| 3. Freshness | Changing relevant source triggers review of affected claims. | [#50](https://github.com/hamzavaid/Lattice/issues/50) |
| 4. Ownership | Two processes race for one claim and exactly one succeeds. | [#51](https://github.com/hamzavaid/Lattice/issues/51) |
| 5. Recovery | A new owner resumes from a checkpoint and rejects late writes from the previous owner. | [#51](https://github.com/hamzavaid/Lattice/issues/51) |
| 6. Budget | Returned context accounts for provenance, metadata, and warnings within the requested limit. | [#52](https://github.com/hamzavaid/Lattice/issues/52) |
| 7. Correction | A developer can inspect, correct, and trace an agent's claim. | [#50](https://github.com/hamzavaid/Lattice/issues/50) |
| 8. Offline use | Core workflows succeed with networking disabled and no account, paid key, or model. | [#50](https://github.com/hamzavaid/Lattice/issues/50) |
| 9. Durability | Knowledge, permissions, revisions, and handoffs survive restarts and supported upgrades. | [#51](https://github.com/hamzavaid/Lattice/issues/51) |
| 10. Efficiency | Paired tasks demonstrate useful context reduction while preserving correctness. | [#52](https://github.com/hamzavaid/Lattice/issues/52) |

## Measuring context reduction

An estimate compares the returned context with the full contents of relevant files, counting each file once. Label the counting method and report an unavailable baseline as unavailable. Preserve negative results when the context costs more than the baseline.

A controlled comparison measures complete equivalent workflows with and without Lattice. Freeze the tasks, corpus revision, correctness rubric, tokenizer, and useful reduction threshold before collecting results. Include follow-up retrievals, provenance, and failed attempts. Report variation across repeated runs and examine wrong or incomplete answers before interpreting token savings.

## Provisional performance targets

| Measurement | Target |
| --- | ---: |
| Idle background CPU | < 1% |
| Idle core memory | < 50 MB |
| Desktop memory | < 150 MB |
| CLI startup | < 100 ms |
| Typical indexed memory search | < 50 ms |
| Typical context retrieval | < 200 ms |
| Initial index of 10,000 source files | < 60 s |
| Incremental update of one ordinary source file | < 500 ms |

Record hardware, OS, build revision, corpus size, cold and warm conditions, repetition count, and timing method. Keep target misses visible. Publish sanitized summaries and distinguish measured values from estimates. Record platform and client versions actually exercised. A passing build alone establishes neither installer behavior nor upgrade safety.
