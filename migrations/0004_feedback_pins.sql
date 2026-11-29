CREATE TABLE memory_pins(
    scope_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    pinned_at INTEGER NOT NULL,
    reason TEXT NOT NULL CHECK(length(reason)<=512),
    created_by TEXT NOT NULL,
    PRIMARY KEY(scope_id,node_id),
    FOREIGN KEY(scope_id,node_id) REFERENCES nodes(scope_id,id)
) WITHOUT ROWID;
CREATE INDEX memory_pins_by_scope ON memory_pins(scope_id);
CREATE TABLE memory_feedback(
    feedback_id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    agent_id TEXT NOT NULL REFERENCES agents(agent_id),
    useful INTEGER NOT NULL CHECK(useful IN(0,1)),
    reason TEXT CHECK(reason IS NULL OR length(reason)<=1000),
    created_at INTEGER NOT NULL,
    FOREIGN KEY(scope_id,node_id,revision) REFERENCES node_revisions(scope_id,node_id,revision)
);
CREATE INDEX memory_feedback_by_scope_created
    ON memory_feedback(scope_id,created_at DESC);
