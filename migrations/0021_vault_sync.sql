CREATE TABLE workspace_vaults(
  scope_id TEXT PRIMARY KEY REFERENCES scopes(id),
  root_path TEXT NOT NULL UNIQUE,
  attached_at INTEGER NOT NULL,
  last_scan_at INTEGER,
  last_error TEXT
);
CREATE TABLE workspace_vault_files(
  scope_id TEXT NOT NULL REFERENCES workspace_vaults(scope_id) ON DELETE CASCADE,
  note_id TEXT NOT NULL,
  relative_path TEXT NOT NULL,
  last_sha256 TEXT NOT NULL,
  synced_revision INTEGER NOT NULL,
  state TEXT NOT NULL CHECK(state IN('synced','conflict','missing')),
  PRIMARY KEY(scope_id,note_id),
  UNIQUE(scope_id,relative_path),
  FOREIGN KEY(scope_id,note_id) REFERENCES workspace_notes(scope_id,id) ON DELETE CASCADE
);
