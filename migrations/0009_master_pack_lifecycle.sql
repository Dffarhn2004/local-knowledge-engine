DROP INDEX one_active_master_pack;
CREATE UNIQUE INDEX one_active_master_pack
    ON master_packs(pack_id) WHERE active=1;
DROP INDEX master_imports_by_status;
ALTER TABLE master_imports RENAME TO master_imports_v8;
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
    status TEXT NOT NULL CHECK(status IN('quarantined','approved_pending_activation','activated','rejected')),
    review_notes TEXT CHECK(review_notes IS NULL OR length(review_notes)<=1000),
    created_at INTEGER NOT NULL,
    reviewed_at INTEGER,
    UNIQUE(pack_id,version)
);
INSERT INTO master_imports(
    import_id,pack_id,version,source_url,upstream_revision,source_path,
    license_identifier,license_text_sha256,manifest_json,manifest_sha256,
    status,review_notes,created_at,reviewed_at
)
SELECT
    import_id,pack_id,version,source_url,upstream_revision,source_path,
    license_identifier,license_text_sha256,manifest_json,manifest_sha256,
    status,review_notes,created_at,reviewed_at
FROM master_imports_v8;
DROP TABLE master_imports_v8;
CREATE INDEX master_imports_by_status
    ON master_imports(status,created_at DESC);
