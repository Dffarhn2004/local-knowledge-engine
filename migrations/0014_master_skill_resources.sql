CREATE TABLE master_skill_resources(
    skill_id TEXT NOT NULL,
    version TEXT NOT NULL,
    resource_id TEXT NOT NULL CHECK(length(resource_id) BETWEEN 1 AND 128),
    normalized_rel_path TEXT NOT NULL CHECK(length(normalized_rel_path) BETWEEN 1 AND 256),
    media_type TEXT NOT NULL CHECK(media_type IN('text/markdown','text/plain','application/json','text/csv')),
    content_sha256 TEXT NOT NULL CHECK(length(content_sha256)=64),
    content_text TEXT NOT NULL CHECK(length(CAST(content_text AS BLOB))<=12288),
    byte_len INTEGER NOT NULL CHECK(byte_len BETWEEN 1 AND 12288),
    execution_policy TEXT NOT NULL CHECK(execution_policy='text_only'),
    PRIMARY KEY(skill_id,version,resource_id),
    UNIQUE(skill_id,version,normalized_rel_path),
    FOREIGN KEY(skill_id,version) REFERENCES master_skills(skill_id,version) ON DELETE CASCADE
);
CREATE INDEX master_skill_resources_by_revision
    ON master_skill_resources(skill_id,version,normalized_rel_path);
