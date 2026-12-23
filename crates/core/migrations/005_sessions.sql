CREATE TABLE agents (
    id TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
ALTER TABLE credentials ADD COLUMN agent_id TEXT REFERENCES agents(id);
ALTER TABLE credentials ADD COLUMN expires_at INTEGER;
INSERT INTO agents(id, display_name, created_at)
    SELECT id, 'Legacy agent', 0 FROM credentials WHERE role='agent';
UPDATE credentials SET agent_id=id WHERE role='agent';
CREATE TABLE session_presence (
    session_id TEXT PRIMARY KEY REFERENCES credentials(id),
    checkout_id TEXT NOT NULL REFERENCES roots(checkout_id),
    observed_at INTEGER NOT NULL
);
CREATE INDEX session_presence_checkout ON session_presence(checkout_id);
PRAGMA user_version = 5;
