CREATE TABLE workspace_note_publications(
  scope_id TEXT NOT NULL,
  note_id TEXT NOT NULL,
  revision INTEGER NOT NULL CHECK(revision > 0),
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  tags_json TEXT NOT NULL CHECK(json_valid(tags_json)),
  published_at INTEGER NOT NULL,
  PRIMARY KEY(scope_id,note_id),
  FOREIGN KEY(scope_id,note_id) REFERENCES workspace_notes(scope_id,id) ON DELETE CASCADE
);
CREATE INDEX workspace_note_publications_recent ON workspace_note_publications(scope_id,published_at DESC);
CREATE TABLE workspace_note_properties(
  scope_id TEXT NOT NULL,
  note_id TEXT NOT NULL,
  key TEXT NOT NULL,
  value TEXT NOT NULL,
  PRIMARY KEY(scope_id,note_id,key),
  FOREIGN KEY(scope_id,note_id) REFERENCES workspace_notes(scope_id,id) ON DELETE CASCADE
);
CREATE INDEX workspace_note_properties_filter ON workspace_note_properties(scope_id,key,value,note_id);
CREATE TABLE workspace_note_recoveries(
  scope_id TEXT NOT NULL REFERENCES scopes(id),
  note_id TEXT NOT NULL,
  base_revision INTEGER,
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  tags_json TEXT NOT NULL CHECK(json_valid(tags_json)),
  saved_at INTEGER NOT NULL,
  PRIMARY KEY(scope_id,note_id)
);
