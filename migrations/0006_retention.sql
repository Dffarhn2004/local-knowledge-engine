CREATE TABLE retention_plans(
    plan_id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL REFERENCES scopes(id),
    older_than_days INTEGER NOT NULL CHECK(older_than_days BETWEEN 30 AND 3650),
    keep_revisions INTEGER NOT NULL CHECK(keep_revisions BETWEEN 1 AND 50),
    cutoff_at INTEGER NOT NULL,
    candidates_json TEXT NOT NULL CHECK(json_valid(candidates_json) AND length(candidates_json)<=128000),
    candidate_count INTEGER NOT NULL CHECK(candidate_count BETWEEN 0 AND 200),
    estimated_bytes INTEGER NOT NULL CHECK(estimated_bytes>=0),
    truncated INTEGER NOT NULL CHECK(truncated IN(0,1)),
    expected_hash TEXT NOT NULL CHECK(length(expected_hash)=64),
    state TEXT NOT NULL CHECK(state IN('proposed','applied','expired')),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
);
CREATE INDEX retention_plans_by_scope
    ON retention_plans(scope_id,state,expires_at,created_at DESC);
