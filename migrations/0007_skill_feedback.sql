CREATE UNIQUE INDEX one_active_master_pack
    ON master_packs(active) WHERE active=1;
CREATE TABLE skill_feedback(
    feedback_id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL REFERENCES scopes(id),
    skill_id TEXT NOT NULL,
    version TEXT NOT NULL,
    agent_id TEXT NOT NULL REFERENCES agents(agent_id),
    useful INTEGER NOT NULL CHECK(useful IN(0,1)),
    evidence_ref TEXT CHECK(evidence_ref IS NULL OR length(evidence_ref)<=512),
    reason TEXT CHECK(reason IS NULL OR length(reason)<=1000),
    created_at INTEGER NOT NULL,
    FOREIGN KEY(skill_id,version) REFERENCES master_skills(skill_id,version)
);
CREATE INDEX skill_feedback_by_scope_skill
    ON skill_feedback(scope_id,skill_id,version,created_at DESC);
