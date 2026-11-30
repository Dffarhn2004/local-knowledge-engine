CREATE TABLE node_redirects(
    scope_id TEXT NOT NULL,
    source_id TEXT NOT NULL,
    target_id TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(scope_id,source_id),
    CHECK(source_id<>target_id),
    FOREIGN KEY(scope_id,source_id) REFERENCES nodes(scope_id,id),
    FOREIGN KEY(scope_id,target_id) REFERENCES nodes(scope_id,id)
) WITHOUT ROWID;
CREATE INDEX node_redirects_by_target ON node_redirects(scope_id,target_id);
