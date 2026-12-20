CREATE TABLE promotion_proposals (
    id TEXT PRIMARY KEY,
    memory_id TEXT NOT NULL REFERENCES memories(id),
    version INTEGER NOT NULL,
    proposed_by TEXT NOT NULL,
    proposed_at INTEGER NOT NULL,
    rejection_reason TEXT,
    rejected_by TEXT,
    rejected_at INTEGER,
    FOREIGN KEY(memory_id, version) REFERENCES memory_revisions(memory_id, version)
);
CREATE TABLE memory_imports (
    source_project TEXT NOT NULL,
    source_memory TEXT NOT NULL,
    local_memory TEXT NOT NULL REFERENCES memories(id),
    PRIMARY KEY(source_project, source_memory)
);
PRAGMA user_version = 3;
