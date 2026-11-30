CREATE TABLE semantic_reviews(
    review_id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL,
    left_node_id TEXT NOT NULL,
    right_node_id TEXT NOT NULL,
    left_revision INTEGER NOT NULL,
    right_revision INTEGER NOT NULL,
    left_content_sha256 TEXT NOT NULL CHECK(length(left_content_sha256)=64),
    right_content_sha256 TEXT NOT NULL CHECK(length(right_content_sha256)=64),
    candidate_basis TEXT NOT NULL,
    score_percent INTEGER NOT NULL CHECK(score_percent BETWEEN 0 AND 100),
    shared_tokens_json TEXT NOT NULL,
    stale_state_hash TEXT NOT NULL CHECK(length(stale_state_hash)=64),
    state TEXT NOT NULL CHECK(state IN(
        'open','keep_both','contradiction','merged','stale_rejected','cancelled'
    )),
    decision_note TEXT,
    evidence_ref TEXT,
    merged_node_id TEXT,
    created_at INTEGER NOT NULL,
    resolved_at INTEGER,
    CHECK(
        (state='open' AND resolved_at IS NULL)
        OR (state<>'open' AND resolved_at IS NOT NULL)
    ),
    FOREIGN KEY(scope_id) REFERENCES scopes(id),
    FOREIGN KEY(scope_id,left_node_id,left_revision)
        REFERENCES node_revisions(scope_id,node_id,revision),
    FOREIGN KEY(scope_id,right_node_id,right_revision)
        REFERENCES node_revisions(scope_id,node_id,revision)
);
CREATE UNIQUE INDEX semantic_reviews_open_pair
    ON semantic_reviews(scope_id,left_node_id,right_node_id)
    WHERE state='open';
CREATE INDEX semantic_reviews_by_scope_state_created
    ON semantic_reviews(scope_id,state,created_at DESC);
