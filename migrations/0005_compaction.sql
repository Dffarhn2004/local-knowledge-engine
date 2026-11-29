CREATE TABLE compaction_plans(
    plan_id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    expected_revision INTEGER NOT NULL,
    input_revisions_json TEXT NOT NULL CHECK(json_valid(input_revisions_json) AND length(input_revisions_json)<=512),
    proposed_title TEXT NOT NULL CHECK(length(proposed_title) BETWEEN 1 AND 512),
    proposed_content TEXT NOT NULL CHECK(length(proposed_content) BETWEEN 1 AND 16384),
    expected_hash TEXT NOT NULL CHECK(length(expected_hash)=64),
    state TEXT NOT NULL CHECK(state IN('proposed','applied','rejected','expired','undone')),
    expires_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    created_by TEXT NOT NULL REFERENCES agents(agent_id),
    FOREIGN KEY(scope_id,node_id,expected_revision)
        REFERENCES node_revisions(scope_id,node_id,revision)
);
CREATE INDEX compaction_plans_pending
    ON compaction_plans(scope_id,state,expires_at,created_at);
CREATE TABLE compaction_operations(
    operation_id TEXT PRIMARY KEY,
    plan_id TEXT NOT NULL UNIQUE REFERENCES compaction_plans(plan_id),
    scope_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    previous_revision INTEGER NOT NULL,
    previous_state TEXT NOT NULL CHECK(previous_state IN('active','draft')),
    new_revision INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    undone_at INTEGER,
    FOREIGN KEY(scope_id,node_id,previous_revision)
        REFERENCES node_revisions(scope_id,node_id,revision),
    FOREIGN KEY(scope_id,node_id,new_revision)
        REFERENCES node_revisions(scope_id,node_id,revision),
    UNIQUE(scope_id,node_id,new_revision)
);
CREATE INDEX compaction_operations_by_scope
    ON compaction_operations(scope_id,created_at DESC);
