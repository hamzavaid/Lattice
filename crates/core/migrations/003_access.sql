CREATE TABLE credentials (
    id TEXT PRIMARY KEY,
    digest TEXT NOT NULL UNIQUE,
    role TEXT NOT NULL CHECK(role IN ('developer', 'agent')),
    global_read INTEGER NOT NULL CHECK(global_read IN (0, 1)),
    revoked INTEGER NOT NULL DEFAULT 0 CHECK(revoked IN (0, 1))
);
CREATE UNIQUE INDEX one_developer ON credentials(role) WHERE role = 'developer';
CREATE TABLE grants (
    credential_id TEXT NOT NULL REFERENCES credentials(id),
    project_id TEXT NOT NULL REFERENCES projects(id),
    PRIMARY KEY(credential_id, project_id)
);
CREATE TABLE audit (
    sequence INTEGER PRIMARY KEY,
    actor TEXT,
    operation TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK(outcome IN ('approved', 'denied')),
    unix_seconds INTEGER NOT NULL
);
PRAGMA user_version = 3;
