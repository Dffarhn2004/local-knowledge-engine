ALTER TABLE skill_feedback
    ADD COLUMN task_type TEXT NOT NULL DEFAULT 'unknown'
    CHECK(task_type IN ('implement','review','debug','design','test','plan','unknown'));

CREATE INDEX skill_feedback_by_scope_task_type
    ON skill_feedback(scope_id,skill_id,version,task_type,created_at DESC);
