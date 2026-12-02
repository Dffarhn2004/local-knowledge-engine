CREATE TABLE chat_threads(
    thread_id TEXT PRIMARY KEY NOT NULL,
    scope_id TEXT NOT NULL REFERENCES scopes(id),
    title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 80),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(scope_id,thread_id)
);
CREATE INDEX chat_threads_by_scope_updated ON chat_threads(scope_id,updated_at DESC);
CREATE TABLE chat_messages(
    scope_id TEXT NOT NULL,
    thread_id TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK(seq>0),
    role TEXT NOT NULL CHECK(role IN('owner','agent')),
    body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 8000),
    provider TEXT CHECK(provider IN('claude','codex')),
    proposals INTEGER NOT NULL DEFAULT 0 CHECK(proposals BETWEEN 0 AND 5),
    created_at INTEGER NOT NULL,
    PRIMARY KEY(scope_id,thread_id,seq),
    FOREIGN KEY(scope_id,thread_id) REFERENCES chat_threads(scope_id,thread_id) ON DELETE CASCADE
) WITHOUT ROWID;
