# Release roadmap

The first official release should support an individual developer using multiple agents on one machine. Its central test is whether a second session can continue an investigation accurately after the first stops.

**Current stage: planning.** The [GitHub release tracker](https://github.com/hamzavaid/Lattice/issues/1) owns the issue hierarchy, dependencies, and completion evidence. The phases below describe intended outcomes. Follow each ticket's blockers to see which work can proceed independently.

| Phase | Intended outcome |
| --- | --- |
| [1. Foundation](https://github.com/hamzavaid/Lattice/issues/2) | Open isolated SQLite stores, identify projects and worktrees, and enforce access boundaries. |
| [2. Memory](https://github.com/hamzavaid/Lattice/issues/3) | Keep evidence, reconcile competing revisions, validate claims, and share selected knowledge with approval. |
| [3. Indexing](https://github.com/hamzavaid/Lattice/issues/4) | Search current files, inspect Git history, and flag affected knowledge after source changes. |
| [4. Retrieval](https://github.com/hamzavaid/Lattice/issues/5) | Assemble relevant context within a configurable 4,000-token default budget and expand details on demand. |
| [5. Coordination](https://github.com/hamzavaid/Lattice/issues/6) | Distinguish concurrent sessions, claim tasks, warn about overlapping edits, and recover interrupted work. |
| [6. CLI and MCP](https://github.com/hamzavaid/Lattice/issues/7) | Administer projects headlessly and connect clients through a local MCP server. |
| [7. Desktop](https://github.com/hamzavaid/Lattice/issues/8) | Review Overview, Memory, Projects, Tasks, and Activity through an optional lightweight application. |
| [8. Data protection](https://github.com/hamzavaid/Lattice/issues/9) | Back up and restore individual projects, recover damaged stores, and control retention and deletion. |
| [9. Release](https://github.com/hamzavaid/Lattice/issues/10) | Verify real workflows, measure performance, test installers, and publish approved artifacts. |

## First-release scope

- **Platforms** — Windows, Linux, and macOS. The standalone CLI includes MCP. The desktop application is optional.
- **Languages** — Text indexing across languages, with structural indexing for Rust, TypeScript, JavaScript, and Python.
- **Clients** — Generic MCP support plus documented interoperability checks for Codex and Claude Code.
- **Distribution** — Prebuilt packages, desktop installers, and source builds under Apache 2.0. Package-manager channels depend on platform feasibility.

The [quality criteria](QUALITY.md) require evidence for ten workflows. [Publication](https://github.com/hamzavaid/Lattice/issues/55) requires maintainer approval for the tested candidate.

## Beyond the first release

Optional local semantic search, deeper Go and C/C++ analysis, comprehensive cross-language analysis, additional client integrations, advanced historical analytics, and optional database encryption are deferred. These items have no promised delivery date.

Lattice's responsibility ends at knowledge management and coordination. Connected agents remain responsible for deciding how to perform authorized work and executing it.
