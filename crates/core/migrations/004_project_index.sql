CREATE TABLE checkout_indexes (
    checkout_id TEXT PRIMARY KEY,
    generation INTEGER NOT NULL,
    snapshot TEXT NOT NULL,
    incomplete INTEGER NOT NULL DEFAULT 0
);
PRAGMA user_version = 4;
