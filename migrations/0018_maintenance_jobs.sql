CREATE TABLE maintenance_jobs(
    job_id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN(
        'retention_apply','inventory','noop_probe'
    )),
    state TEXT NOT NULL CHECK(state IN(
        'queued','running','paused','cancelled','completed','deferred','failed'
    )),
    batch_size INTEGER NOT NULL CHECK(batch_size BETWEEN 1 AND 200),
    progress_done INTEGER NOT NULL DEFAULT 0 CHECK(progress_done>=0),
    progress_total INTEGER NOT NULL DEFAULT 0 CHECK(progress_total>=0),
    cancel_requested INTEGER NOT NULL DEFAULT 0 CHECK(cancel_requested IN(0,1)),
    resource_override INTEGER NOT NULL DEFAULT 0 CHECK(resource_override IN(0,1)),
    defer_reason TEXT,
    params_json TEXT NOT NULL,
    result_json TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    completed_at INTEGER,
    FOREIGN KEY(scope_id) REFERENCES scopes(id)
);
CREATE INDEX maintenance_jobs_by_scope_updated
    ON maintenance_jobs(scope_id,updated_at DESC);
CREATE INDEX maintenance_jobs_by_state_updated
    ON maintenance_jobs(state,updated_at DESC);
