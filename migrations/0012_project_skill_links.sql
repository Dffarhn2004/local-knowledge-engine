CREATE TABLE project_skill_links(
    link_id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL REFERENCES projects(scope_id) ON DELETE CASCADE,
    skill_id TEXT NOT NULL,
    version TEXT NOT NULL,
    relation TEXT NOT NULL CHECK(relation='exception'),
    evidence_id TEXT NOT NULL,
    reason TEXT NOT NULL CHECK(length(reason) BETWEEN 1 AND 1000),
    state TEXT NOT NULL CHECK(state IN('active','retracted')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY(skill_id,version) REFERENCES master_skills(skill_id,version),
    FOREIGN KEY(scope_id,evidence_id) REFERENCES evidence(scope_id,id)
);
CREATE UNIQUE INDEX one_active_project_skill_exception
    ON project_skill_links(scope_id,skill_id,version) WHERE state='active';
CREATE INDEX project_skill_links_by_scope
    ON project_skill_links(scope_id,state,updated_at DESC);
