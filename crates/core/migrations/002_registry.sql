CREATE TABLE projects (
    id TEXT PRIMARY KEY
);
CREATE TABLE roots (
    checkout_id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id),
    path TEXT NOT NULL UNIQUE,
    identity TEXT NOT NULL UNIQUE,
    git_common TEXT,
    branch TEXT
);
CREATE INDEX roots_project ON roots(project_id);
CREATE INDEX roots_git_common ON roots(git_common);
PRAGMA user_version = 2;
