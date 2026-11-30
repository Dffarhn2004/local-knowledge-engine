CREATE TABLE agents(
    agent_id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 100),
    token_sha256 TEXT NOT NULL UNIQUE CHECK(length(token_sha256)=64),
    created_at INTEGER NOT NULL,
    revoked_at INTEGER
);
CREATE TABLE agent_grants(
    agent_id TEXT NOT NULL REFERENCES agents(agent_id),
    scope_id TEXT NOT NULL REFERENCES scopes(id),
    can_read INTEGER NOT NULL CHECK(can_read IN(0,1)),
    can_write INTEGER NOT NULL CHECK(can_write IN(0,1)),
    created_at INTEGER NOT NULL,
    PRIMARY KEY(agent_id,scope_id)
) WITHOUT ROWID;
CREATE TABLE sessions(
    id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    goal TEXT NOT NULL CHECK(length(goal) BETWEEN 1 AND 2000),
    branch TEXT,
    commit_sha TEXT,
    status TEXT NOT NULL CHECK(status IN('active','closed','crashed')),
    latest_sequence INTEGER NOT NULL DEFAULT 0 CHECK(latest_sequence>=0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(scope_id,id),
    FOREIGN KEY(agent_id,scope_id) REFERENCES agent_grants(agent_id,scope_id)
);
CREATE TABLE checkpoints(
    id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    sequence INTEGER NOT NULL CHECK(sequence>0),
    summary_json TEXT NOT NULL CHECK(json_valid(summary_json) AND length(summary_json)<=4096),
    created_at INTEGER NOT NULL,
    UNIQUE(scope_id,session_id,sequence),
    FOREIGN KEY(scope_id,session_id) REFERENCES sessions(scope_id,id)
);
CREATE TABLE handovers(
    id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    summary_json TEXT NOT NULL CHECK(json_valid(summary_json) AND length(summary_json)<=4096),
    branch TEXT,
    commit_sha TEXT,
    state TEXT NOT NULL CHECK(state IN('complete','partial')),
    created_at INTEGER NOT NULL,
    FOREIGN KEY(scope_id,session_id) REFERENCES sessions(scope_id,id)
);
