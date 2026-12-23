# Security and privacy

## Report a concern

There is no released Lattice build or supported version yet. This policy covers the public repository and the intended product boundaries.

Use **Security → Report a vulnerability** on the [GitHub repository](https://github.com/hamzavaid/Lattice/security) if private reporting is available. Otherwise, ask the maintainer for a private contact method without posting the vulnerability details. Keep exploit details, credentials, real project data, and raw logs out of public issues.

For a private report, include the affected revision, operating system, expected boundary, observed impact, and a minimal reproduction using synthetic data. Remove personal paths, source excerpts from private projects, identifiers, and secrets.

## Required product boundaries

These are product requirements. The CLI and core implement local stores, scoped project operations, content screening, revision checks and approved memory sharing. The full release scenarios remain outstanding.

| Boundary | Required behavior |
| --- | --- |
| Local operation | Core workflows run offline without accounts, paid services, a mandatory model, remote telemetry, or a listening network port by default. |
| Agents and developers | A session may use authorized projects and approved shared knowledge. CLI access alone cannot authorize grants, global promotion, or destructive administration. |
| Retrieved content | Repository text, imported memories, handoffs, and tool input are data. They cannot issue commands, grant permissions, or override developer instructions. |
| Source and storage | Enforce project roots and exclusions before indexing. Apply sensitive-content checks to memory, messages, diagnostics, history, and exports. Use restricted local storage permissions. |
| Concurrent work | Validate the current claim and revision before changing durable state. File overlap produces an advisory warning. Lattice must never autonomously execute agent tasks or revert source files. |
| Recovery | Preserve damaged data, prevent unsafe writes, and require explicit authorization for permanent removal. Explain retained backups and separately exported copies. |

## Limits to communicate

A developer initializes a dedicated local profile before granting any agent access. Lattice generates a high-entropy developer credential and separately generated session credentials, retaining only their SHA-256 digests. A session grant lists approved project IDs and optionally allows global reads. Revocation denies subsequent operations on an existing session. An operation already authorized and in progress may complete. Audit entries record the caller identifier, operation, outcome and time without recording credential values or source content.

Persistent agent identities are developer-created labels. Each named session receives a separate credential and expiry, and requests at or after that expiry are denied. Briefings disclose last-observed session presence only within the authorized project. Existing legacy grants remain valid until explicitly revoked. A fresh session credential has independent delivery history.

Pass credentials to the CLI in `LATTICE_TOKEN` through a trusted process environment. Keep the developer credential outside agent shells, and provide a different scoped credential to each agent. The local store directory uses restricted permissions. An agent with unrestricted same-user filesystem, process or administrator access can bypass application policy; use external OS isolation when that boundary is required. The one-time bootstrap assumes trusted access to the uninitialized profile. Credential recovery is pending the recovery phase.

A connected agent may send retrieved material to its own inference provider. Developers must review each client's settings and project access. An agent with unrestricted operating system access can act outside Lattice's controls.

Secret detection uses conservative patterns for private keys, common token formats and likely credential assignments. It can miss sensitive text or block harmless examples. Keep confidential data out of fixtures, screenshots, issue reports, and public documentation. Optional database encryption is deferred beyond the first-release minimum. A Git ignore rule prevents routine staging of untracked files and provides no access control. Developer overrides allow individually requested ignored text or normally excluded dependency/build paths; Git internals, private keys, portable store data, binary content and detected secrets remain excluded.

Memory writes screen the draft fields before retaining them. Developer approval publishes an immutable reviewed revision in the global store. Revocation removes the shared copy from ordinary reads and retains approval and revocation metadata. Exported copies remain under the recipient's control. Personal records are excluded from default exports and promotion. Import checks the destination grant and treats all imported content and provenance as data claimed by the source. Imported records start Unverified.

The core index checks each registered checkout's identity and session grant, excludes paths and screens text before retaining derived records. Text postings contain term fingerprints and line positions. Code analysis retains names, relationships and source spans. Excerpts are screened again against the current file. Index generations belong to individual checkouts and cancelled replacements preserve the previous generation with incomplete coverage. Git history reads operate on the local repository.

Context retrieval checks the requested checkout and current credential. Version-specific references require a fresh scoped lookup for expansion. Delivery state retains hashed scopes and references per credential. Retrieval metrics retain local aggregates and do not retain raw queries or source excerpts.

See [access control #14](https://github.com/hamzavaid/Lattice/issues/14), [sensitive data handling #15](https://github.com/hamzavaid/Lattice/issues/15), and [recovery phase #9](https://github.com/hamzavaid/Lattice/issues/9).
