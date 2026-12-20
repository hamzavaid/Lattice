CREATE TABLE memories (
    id TEXT PRIMARY KEY,
    version INTEGER NOT NULL CHECK(version > 0)
);
CREATE TABLE memory_revisions (
    memory_id TEXT NOT NULL REFERENCES memories(id),
    version INTEGER NOT NULL CHECK(version > 0),
    snapshot TEXT NOT NULL CHECK(json_valid(snapshot)),
    PRIMARY KEY(memory_id, version)
);
PRAGMA user_version = 2;
