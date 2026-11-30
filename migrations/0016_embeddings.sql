CREATE TABLE embedding_models(
    model_key TEXT PRIMARY KEY,
    model_id TEXT NOT NULL,
    version TEXT NOT NULL,
    algorithm TEXT NOT NULL,
    dimensions INTEGER NOT NULL CHECK(dimensions BETWEEN 32 AND 1024),
    license TEXT NOT NULL CHECK(length(license) BETWEEN 1 AND 128),
    license_note TEXT NOT NULL CHECK(length(license_note) <= 2048),
    weights_sha256 TEXT NOT NULL CHECK(length(weights_sha256)=64),
    install_path TEXT NOT NULL CHECK(length(install_path) BETWEEN 1 AND 1024),
    approx_disk_bytes INTEGER NOT NULL CHECK(approx_disk_bytes >= 0),
    approx_memory_bytes INTEGER NOT NULL CHECK(approx_memory_bytes >= 0),
    state TEXT NOT NULL CHECK(state IN('installed','active','disabled')),
    installed_at INTEGER NOT NULL,
    activated_at INTEGER,
    CHECK((state='active' AND activated_at IS NOT NULL) OR
          (state<>'active' AND activated_at IS NULL))
);
CREATE UNIQUE INDEX embedding_models_one_active
    ON embedding_models(state) WHERE state='active';
CREATE TABLE embedding_vectors(
    scope_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    model_key TEXT NOT NULL,
    content_sha256 TEXT NOT NULL CHECK(length(content_sha256)=64),
    vector BLOB NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY(scope_id,node_id,revision,model_key),
    FOREIGN KEY(scope_id,node_id) REFERENCES nodes(scope_id,id),
    FOREIGN KEY(model_key) REFERENCES embedding_models(model_key)
);
CREATE INDEX embedding_vectors_by_scope_model
    ON embedding_vectors(scope_id,model_key,updated_at DESC);
