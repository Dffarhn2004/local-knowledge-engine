CREATE TABLE master_pack_activation_history(
    event_id INTEGER PRIMARY KEY AUTOINCREMENT,
    import_id TEXT NOT NULL REFERENCES master_imports(import_id),
    pack_id TEXT NOT NULL,
    version TEXT NOT NULL,
    manifest_sha256 TEXT NOT NULL CHECK(length(manifest_sha256)=64),
    event_type TEXT NOT NULL CHECK(event_type IN('activated','rolled_back','disabled')),
    created_at INTEGER NOT NULL,
    FOREIGN KEY(pack_id,version) REFERENCES master_packs(pack_id,version)
);
CREATE INDEX master_pack_activation_history_by_pack
    ON master_pack_activation_history(pack_id,event_id DESC);
