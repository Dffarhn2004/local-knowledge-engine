CREATE TABLE workspace_notes(
  id TEXT PRIMARY KEY,
  scope_id TEXT NOT NULL REFERENCES scopes(id),
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  tags_json TEXT NOT NULL CHECK(json_valid(tags_json)),
  state TEXT NOT NULL CHECK(state IN ('draft','archived')),
  revision INTEGER NOT NULL CHECK(revision > 0),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  UNIQUE(scope_id,id)
);
CREATE UNIQUE INDEX workspace_notes_title ON workspace_notes(scope_id,title COLLATE NOCASE);
CREATE INDEX workspace_notes_recent ON workspace_notes(scope_id,updated_at DESC,id);
CREATE TABLE workspace_note_revisions(
  scope_id TEXT NOT NULL,
  note_id TEXT NOT NULL,
  revision INTEGER NOT NULL,
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  tags_json TEXT NOT NULL CHECK(json_valid(tags_json)),
  state TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY(scope_id,note_id,revision),
  FOREIGN KEY(scope_id,note_id) REFERENCES workspace_notes(scope_id,id) ON DELETE CASCADE
);
CREATE TABLE workspace_links(
  scope_id TEXT NOT NULL,
  source_id TEXT NOT NULL,
  raw_target TEXT NOT NULL,
  target_kind TEXT CHECK(target_kind IN ('note','memory')),
  target_id TEXT,
  PRIMARY KEY(scope_id,source_id,raw_target),
  FOREIGN KEY(scope_id,source_id) REFERENCES workspace_notes(scope_id,id) ON DELETE CASCADE,
  CHECK((target_kind IS NULL)=(target_id IS NULL))
);
CREATE INDEX workspace_links_target ON workspace_links(scope_id,target_kind,target_id);
