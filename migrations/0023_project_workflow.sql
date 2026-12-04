CREATE TABLE workspace_inbox(
  id TEXT PRIMARY KEY,
  scope_id TEXT NOT NULL REFERENCES scopes(id),
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  source_ref TEXT NOT NULL,
  state TEXT NOT NULL CHECK(state IN ('inbox','processed')),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  UNIQUE(scope_id,id)
);
CREATE INDEX workspace_inbox_recent ON workspace_inbox(scope_id,state,created_at DESC);
CREATE TABLE workspace_work_items(
  id TEXT PRIMARY KEY,
  scope_id TEXT NOT NULL REFERENCES scopes(id),
  kind TEXT NOT NULL CHECK(kind IN ('decision','task')),
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  source_ref TEXT NOT NULL,
  source_inbox_id TEXT,
  linked_decision_id TEXT,
  status TEXT NOT NULL CHECK(status IN ('active','todo','doing','done')),
  revision INTEGER NOT NULL CHECK(revision > 0),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  UNIQUE(scope_id,id),
  FOREIGN KEY(scope_id,source_inbox_id) REFERENCES workspace_inbox(scope_id,id),
  FOREIGN KEY(scope_id,linked_decision_id) REFERENCES workspace_work_items(scope_id,id)
);
CREATE INDEX workspace_work_items_recent ON workspace_work_items(scope_id,kind,status,updated_at DESC);
CREATE TABLE workspace_context_packs(
  scope_id TEXT PRIMARY KEY REFERENCES scopes(id),
  id TEXT NOT NULL UNIQUE,
  title TEXT NOT NULL,
  snapshot_json TEXT NOT NULL CHECK(json_valid(snapshot_json)),
  snapshot_hash TEXT NOT NULL,
  state TEXT NOT NULL CHECK(state IN ('published','revoked')),
  revision INTEGER NOT NULL CHECK(revision > 0),
  published_at INTEGER NOT NULL
);
