CREATE TABLE shared_memories (
    proposal_id TEXT PRIMARY KEY,
    source_project TEXT NOT NULL,
    source_memory TEXT NOT NULL,
    source_version INTEGER NOT NULL,
    snapshot TEXT NOT NULL CHECK(json_valid(snapshot)),
    revoked_by TEXT,
    revoked_at INTEGER,
    revocation_reason TEXT,
    UNIQUE(source_project, source_memory, source_version)
);
PRAGMA user_version = 2;
