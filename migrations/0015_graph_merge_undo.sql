CREATE TABLE graph_merge_undo(
    merge_id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL,
    source_id TEXT NOT NULL,
    target_id TEXT NOT NULL,
    snapshot_json TEXT NOT NULL CHECK(json_valid(snapshot_json)),
    post_hash TEXT NOT NULL CHECK(length(post_hash)=64),
    state TEXT NOT NULL CHECK(state IN('available','undone')),
    created_at INTEGER NOT NULL,
    undone_at INTEGER,
    FOREIGN KEY(scope_id,source_id) REFERENCES nodes(scope_id,id),
    FOREIGN KEY(scope_id,target_id) REFERENCES nodes(scope_id,id),
    CHECK(source_id<>target_id),
    CHECK((state='available' AND undone_at IS NULL) OR
          (state='undone' AND undone_at IS NOT NULL))
);
CREATE INDEX graph_merge_undo_by_scope
    ON graph_merge_undo(scope_id,state,created_at DESC);
