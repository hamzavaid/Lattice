CREATE TABLE retrieval_delivery (
    principal TEXT NOT NULL REFERENCES credentials(id),
    scope TEXT NOT NULL,
    references_json TEXT NOT NULL,
    PRIMARY KEY(principal, scope)
);
CREATE TABLE retrieval_metrics (
    principal TEXT PRIMARY KEY REFERENCES credentials(id),
    responses INTEGER NOT NULL,
    response_bytes INTEGER NOT NULL,
    skipped_repeats INTEGER NOT NULL,
    baseline_tokens INTEGER,
    baseline_responses INTEGER NOT NULL,
    estimated_tokens_avoided INTEGER,
    elapsed_micros INTEGER NOT NULL
);
PRAGMA user_version = 4;
