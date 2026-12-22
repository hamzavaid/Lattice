# Lattice

Lattice is a local-first database for software engineering agents. Its goal is to let an agent pick up an investigation where another session left off, check the evidence against the current checkout, and avoid spending tokens rediscovering the same facts.

**Status: local context retrieval development.** The headless Rust workspace provides offline project registration, scoped credentials, versioned memory, evidence assessment, approved sharing, checkout indexing and budgeted context retrieval through the core API. MCP and desktop workflows remain planned. [Follow the release roadmap](https://github.com/hamzavaid/Lattice/issues/1) or [build and try the CLI](USER_GUIDE.md).

## How a handoff should work

Imagine one agent traces a failing test to a transaction boundary. It records the finding, the relevant code revision, and the remaining work. A second agent opens the project in a different session.

1. **Recover the investigation.** The new session receives the handoff, relevant decisions, and code references within a token budget.
2. **Check what changed.** If the source has changed, Lattice flags the finding for review. The agent can inspect current code before relying on it.
3. **Coordinate the fix.** The session claims the task and sees warnings if another agent plans to edit the same files.

## Planned interfaces

| Interface | Intended use |
| --- | --- |
| [Model Context Protocol (MCP)](https://github.com/hamzavaid/Lattice/issues/37) | Agents retrieve context, record evidence, coordinate tasks, and leave handoffs. |
| [Command line](https://github.com/hamzavaid/Lattice/issues/35) | Developers and scripts manage projects, inspect memory, and administer Lattice headlessly. |
| [Optional desktop app](https://github.com/hamzavaid/Lattice/issues/8) | Developers review evidence, correct records, and monitor active sessions. |

The design uses Rust and SQLite. Core operations must work offline without a paid API key, a model, or an account. Connected agents may have their own network and inference settings. See [security and privacy](SECURITY.md) for the boundary.

## Explore the project

| For | Read |
| --- | --- |
| Users | [Current availability](USER_GUIDE.md) · [Release scope](FUTURE.md) |
| Contributors | [Contributing](CONTRIBUTING.md) · [Agent guidance](AGENTS.md) · [Glossary](GLOSSARY.md) |
| Reviewers | [Quality and benchmarks](QUALITY.md) · [Known limitations](MISMATCH.md) |

Licensed under the [Apache License 2.0](LICENSE).
