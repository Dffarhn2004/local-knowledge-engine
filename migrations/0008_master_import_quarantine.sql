CREATE TABLE master_imports(
    import_id TEXT PRIMARY KEY,
    pack_id TEXT NOT NULL CHECK(length(pack_id) BETWEEN 1 AND 128),
    version TEXT NOT NULL CHECK(length(version) BETWEEN 1 AND 64),
    source_url TEXT NOT NULL CHECK(length(source_url)<=2048),
    upstream_revision TEXT NOT NULL CHECK(length(upstream_revision) BETWEEN 1 AND 128),
    source_path TEXT NOT NULL CHECK(length(source_path) BETWEEN 1 AND 256),
    license_identifier TEXT NOT NULL CHECK(length(license_identifier) BETWEEN 1 AND 128),
    license_text_sha256 TEXT CHECK(license_text_sha256 IS NULL OR length(license_text_sha256)=64),
    manifest_json TEXT NOT NULL CHECK(json_valid(manifest_json) AND length(CAST(manifest_json AS BLOB))<=262144),
    manifest_sha256 TEXT NOT NULL CHECK(length(manifest_sha256)=64),
    status TEXT NOT NULL CHECK(status IN('quarantined','approved_pending_activation','rejected')),
    review_notes TEXT CHECK(review_notes IS NULL OR length(review_notes)<=1000),
    created_at INTEGER NOT NULL,
    reviewed_at INTEGER,
    UNIQUE(pack_id,version)
);
CREATE INDEX master_imports_by_status
    ON master_imports(status,created_at DESC);
