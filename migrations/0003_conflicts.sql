CREATE TABLE conflicts(
    conflict_id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    base_revision INTEGER NOT NULL,
    candidate_title TEXT NOT NULL,
    candidate_content TEXT NOT NULL,
    candidate_sha256 TEXT NOT NULL CHECK(length(candidate_sha256)=64),
    evidence_id TEXT NOT NULL,
    reported_by TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN('open','accepted','kept_current','dismissed')),
    resolution_revision INTEGER,
    resolution_note TEXT,
    created_at INTEGER NOT NULL,
    resolved_at INTEGER,
    FOREIGN KEY(scope_id,node_id,base_revision)
        REFERENCES node_revisions(scope_id,node_id,revision),
    FOREIGN KEY(scope_id,evidence_id) REFERENCES evidence(scope_id,id),
    CHECK((state='open' AND resolved_at IS NULL) OR (state<>'open' AND resolved_at IS NOT NULL))
);
CREATE INDEX conflicts_by_scope_state_created
    ON conflicts(scope_id,state,created_at DESC);
