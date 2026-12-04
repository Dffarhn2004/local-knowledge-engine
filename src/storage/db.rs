use crate::error::LkeError;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub(crate) const MIGRATION_1: &str = include_str!("../../migrations/0001_initial.sql");
pub(crate) const MIGRATION_2: &str = include_str!("../../migrations/0002_agents_sessions.sql");
pub(crate) const MIGRATION_3: &str = include_str!("../../migrations/0003_conflicts.sql");
pub(crate) const MIGRATION_4: &str = include_str!("../../migrations/0004_feedback_pins.sql");
pub(crate) const MIGRATION_5: &str = include_str!("../../migrations/0005_compaction.sql");
pub(crate) const MIGRATION_6: &str = include_str!("../../migrations/0006_retention.sql");
pub(crate) const MIGRATION_7: &str = include_str!("../../migrations/0007_skill_feedback.sql");
pub(crate) const MIGRATION_8: &str =
    include_str!("../../migrations/0008_master_import_quarantine.sql");
pub(crate) const MIGRATION_9: &str =
    include_str!("../../migrations/0009_master_pack_lifecycle.sql");
pub(crate) const MIGRATION_10: &str =
    include_str!("../../migrations/0010_master_pack_activation_history.sql");
pub(crate) const MIGRATION_11: &str = include_str!("../../migrations/0011_node_redirects.sql");
pub(crate) const MIGRATION_12: &str = include_str!("../../migrations/0012_project_skill_links.sql");
pub(crate) const MIGRATION_13: &str =
    include_str!("../../migrations/0013_skill_feedback_task_type.sql");
pub(crate) const MIGRATION_14: &str =
    include_str!("../../migrations/0014_master_skill_resources.sql");
pub(crate) const MIGRATION_15: &str = include_str!("../../migrations/0015_graph_merge_undo.sql");
pub(crate) const MIGRATION_16: &str = include_str!("../../migrations/0016_embeddings.sql");
pub(crate) const MIGRATION_17: &str = include_str!("../../migrations/0017_semantic_reviews.sql");
pub(crate) const MIGRATION_18: &str = include_str!("../../migrations/0018_maintenance_jobs.sql");
pub(crate) const MIGRATION_19: &str = include_str!("../../migrations/0019_chat_history.sql");
pub(crate) const MIGRATION_20: &str = include_str!("../../migrations/0020_workspace_notes.sql");
pub(crate) const MIGRATION_21: &str = include_str!("../../migrations/0021_vault_sync.sql");
pub(crate) const MIGRATION_22: &str = include_str!("../../migrations/0022_note_workflow.sql");
pub(crate) const MIGRATION_23: &str = include_str!("../../migrations/0023_project_workflow.sql");
pub(crate) const MIGRATIONS: [(i64, &str); 23] = [
    (1, MIGRATION_1),
    (2, MIGRATION_2),
    (3, MIGRATION_3),
    (4, MIGRATION_4),
    (5, MIGRATION_5),
    (6, MIGRATION_6),
    (7, MIGRATION_7),
    (8, MIGRATION_8),
    (9, MIGRATION_9),
    (10, MIGRATION_10),
    (11, MIGRATION_11),
    (12, MIGRATION_12),
    (13, MIGRATION_13),
    (14, MIGRATION_14),
    (15, MIGRATION_15),
    (16, MIGRATION_16),
    (17, MIGRATION_17),
    (18, MIGRATION_18),
    (19, MIGRATION_19),
    (20, MIGRATION_20),
    (21, MIGRATION_21),
    (22, MIGRATION_22),
    (23, MIGRATION_23),
];
pub(crate) const LATEST_SCHEMA_VERSION: i64 = 23;

pub(crate) fn now() -> Result<i64, LkeError> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| LkeError::Integrity(e.to_string()))?
        .as_secs() as i64)
}
pub(crate) fn sha(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
pub(crate) fn open(p: &Path) -> Result<Connection, LkeError> {
    let c = Connection::open(p)?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.pragma_update(None, "foreign_keys", "ON")?;
    c.pragma_update(None, "journal_mode", "WAL")?;
    c.pragma_update(None, "synchronous", "FULL")?;
    Ok(c)
}
pub(crate) fn migrate(c: &mut Connection) -> Result<(), LkeError> {
    let mut version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > LATEST_SCHEMA_VERSION {
        return Err(LkeError::Integrity(
            "database schema newer than binary".into(),
        ));
    }
    c.execute_batch("CREATE TABLE IF NOT EXISTS schema_migrations(version INTEGER PRIMARY KEY,checksum TEXT NOT NULL,applied_at INTEGER NOT NULL);")?;
    for (migration_version, migration) in MIGRATIONS {
        let expected = sha(migration.as_bytes());
        let old: Option<String> = c
            .query_row(
                "SELECT checksum FROM schema_migrations WHERE version=?1",
                [migration_version],
                |r| r.get(0),
            )
            .optional()?;
        match old {
            Some(old) if old != expected => {
                return Err(LkeError::Integrity(format!(
                    "migration {migration_version} checksum mismatch"
                )));
            }
            Some(_) if version < migration_version => {
                return Err(LkeError::Integrity(format!(
                    "migration {migration_version} exists but user_version is stale"
                )));
            }
            Some(_) => {}
            None if version != migration_version - 1 => {
                return Err(LkeError::Integrity(format!(
                    "migration {migration_version} is missing from schema history"
                )));
            }
            None => {
                let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
                t.execute_batch(migration)?;
                if migration_version == 22 { super::notes::backfill_properties(&t)?; }
                t.execute(
                    "INSERT INTO schema_migrations VALUES(?1,?2,?3)",
                    rusqlite::params![migration_version, expected, now()?],
                )?;
                t.pragma_update(None, "user_version", migration_version)?;
                t.commit()?;
                version = migration_version;
            }
        }
    }
    if version != LATEST_SCHEMA_VERSION {
        return Err(LkeError::Integrity("database migration incomplete".into()));
    }
    Ok(())
}

pub(crate) fn sensitive(value: &str) -> bool {
    let compact: String = value.chars().filter(|c| !c.is_whitespace()).collect();
    let lower = compact.to_ascii_lowercase();
    [
        "-----begin",
        "github_pat_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "xoxb-",
        "xoxp-",
        "akia",
    ]
    .iter()
    .any(|m| lower.contains(m))
        || (lower.starts_with("sk-") && lower.len() > 24)
        || value.lines().any(|line| {
            let line = line.trim_start().to_ascii_lowercase();
            [
                "password",
                "passwd",
                "secret",
                "api_key",
                "access_token",
                "private_key",
            ]
            .iter()
            .any(|k| line.starts_with(k) && (line.contains('=') || line.contains(':')))
        })
}
pub(crate) fn safe_evidence_ref(value: &str) -> bool {
    let value = value.trim();
    let bytes = value.as_bytes();
    !value.is_empty()
        && !value.starts_with('/')
        && !value.starts_with('\\')
        && !Path::new(value).is_absolute()
        && !(bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
}
pub(crate) fn canonical_root(path: &str, label: &str) -> Result<String, LkeError> {
    let canonical = std::fs::canonicalize(path).map_err(|e| LkeError::Input(e.to_string()))?;
    if !canonical.is_dir() {
        return Err(LkeError::Input(format!("{label} must be a directory")));
    }
    let mut root = canonical
        .to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/");
    if cfg!(windows) {
        root = root.to_lowercase();
    }
    Ok(root)
}
pub(crate) fn check_quota(
    t: &rusqlite::Transaction<'_>,
    scope: &str,
    extra: usize,
    new_node: bool,
) -> Result<(), LkeError> {
    let revisions: i64 = t.query_row(
        "SELECT COALESCE(sum(length(CAST(title AS BLOB))+length(CAST(content AS BLOB))),0) FROM node_revisions",
        [],
        |r| r.get(0),
    )?;
    let evidence: i64 = t.query_row(
        "SELECT COALESCE(sum(length(CAST(source_ref AS BLOB))),0) FROM evidence",
        [],
        |r| r.get(0),
    )?;
    let queues: i64 = t.query_row(
        "SELECT
            (SELECT COALESCE(sum(length(CAST(candidate_title AS BLOB))+length(CAST(candidate_content AS BLOB))),0) FROM conflicts)
           +(SELECT COALESCE(sum(length(CAST(reason AS BLOB))),0) FROM memory_feedback)
           +(SELECT COALESCE(sum(length(CAST(reason AS BLOB))),0) FROM memory_pins)
           +(SELECT COALESCE(sum(length(CAST(proposed_title AS BLOB))+length(CAST(proposed_content AS BLOB))),0) FROM compaction_plans)
           +(SELECT COALESCE(sum(length(CAST(candidates_json AS BLOB))),0) FROM retention_plans)
           +(SELECT COALESCE(sum(COALESCE(length(CAST(reason AS BLOB)),0)+COALESCE(length(CAST(evidence_ref AS BLOB)),0)),0) FROM skill_feedback)+(SELECT COALESCE(sum(length(CAST(reason AS BLOB))),0) FROM project_skill_links)+(SELECT COALESCE(sum(length(CAST(body AS BLOB))),0) FROM chat_messages)
           +(SELECT COALESCE(sum(length(CAST(title AS BLOB))+length(CAST(body AS BLOB))+length(CAST(tags_json AS BLOB))),0) FROM workspace_note_revisions)
           +(SELECT COALESCE(sum(length(CAST(title AS BLOB))+length(CAST(body AS BLOB))+length(CAST(tags_json AS BLOB))),0) FROM workspace_note_publications)
           +(SELECT COALESCE(sum(length(CAST(title AS BLOB))+length(CAST(body AS BLOB))+length(CAST(tags_json AS BLOB))),0) FROM workspace_note_recoveries)
           +(SELECT COALESCE(sum(length(CAST(title AS BLOB))+length(CAST(body AS BLOB))+length(CAST(source_ref AS BLOB))),0) FROM workspace_inbox)
           +(SELECT COALESCE(sum(length(CAST(title AS BLOB))+length(CAST(body AS BLOB))+length(CAST(source_ref AS BLOB))),0) FROM workspace_work_items)
           +(SELECT COALESCE(sum(length(CAST(title AS BLOB))+length(CAST(snapshot_json AS BLOB))),0) FROM workspace_context_packs)",
        [],
        |r| r.get(0),
    )?;
    if revisions
        .saturating_add(evidence)
        .saturating_add(queues)
        .saturating_add(extra as i64)
        > 3 * 1024 * 1024 * 1024
    {
        return Err(LkeError::Quota("local memory budget reached 3 GiB".into()));
    }
    let plane: Option<String> = t
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope], |r| {
            r.get(0)
        })
        .optional()?;
    let plane = plane.ok_or_else(|| LkeError::NotFound("scope not found".into()))?;
    if plane == "master" {
        return Err(LkeError::Input(
            "Master registry is read-only to general memory writes".into(),
        ));
    }
    if new_node {
        let count: i64 = t.query_row(
            "SELECT count(*) FROM nodes WHERE scope_id=?1",
            [scope],
            |r| r.get(0),
        )?;
        if count >= 20_000 {
            return Err(LkeError::Quota("scope node limit reached 20,000".into()));
        }
    }
    Ok(())
}
pub(crate) fn check_idempotency_quota(
    t: &rusqlite::Transaction<'_>,
    scope: &str,
) -> Result<(), LkeError> {
    let (count, bytes): (i64, i64) = t.query_row(
        "SELECT count(*),COALESCE(sum(length(CAST(result_json AS BLOB))),0) FROM idempotency WHERE scope_id=?1",
        [scope],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if count >= 100_000 || bytes >= 100 * 1024 * 1024 {
        return Err(LkeError::Quota("idempotency history limit reached".into()));
    }
    Ok(())
}
pub(crate) fn audit(
    t: &rusqlite::Transaction<'_>,
    scope: &str,
    action: &str,
    id: &str,
    at: i64,
    metadata: &str,
) -> Result<(), LkeError> {
    let bytes: i64 = t.query_row(
        "SELECT COALESCE(sum(length(metadata_json)),0) FROM audit_events",
        [],
        |r| r.get(0),
    )?;
    if bytes.saturating_add(metadata.len() as i64) > 100 * 1024 * 1024 {
        return Err(LkeError::Quota("audit limit reached".into()));
    }
    t.execute(
        "INSERT INTO audit_events VALUES(?1,?2,?3,?4,?5,?6)",
        rusqlite::params![Uuid::new_v4().to_string(), scope, action, id, at, metadata],
    )?;
    Ok(())
}

pub(crate) fn validate_idempotency_key(key: &str) -> Result<(), LkeError> {
    if key.is_empty()
        || key.len() > 128
        || !key
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_.:".contains(character))
    {
        return Err(LkeError::Input("invalid idempotency key".into()));
    }
    Ok(())
}

pub(crate) fn validate_session_actor_scope(agent_id: &str, scope_id: &str) -> Result<(), LkeError> {
    if agent_id.trim().is_empty()
        || agent_id.len() > 128
        || scope_id.trim().is_empty()
        || scope_id.len() > 128
    {
        return Err(LkeError::Input("invalid session identity or scope".into()));
    }
    Ok(())
}

pub(crate) fn validate_session_metadata(
    goal: Option<&str>,
    branch: Option<&str>,
    commit_sha: Option<&str>,
) -> Result<(), LkeError> {
    if goal.is_some_and(|value| value.trim().is_empty() || value.len() > 2000 || sensitive(value))
        || branch.is_some_and(|value| {
            value.trim().is_empty() || value.len() > 255 || value.chars().any(char::is_control)
        })
        || commit_sha.is_some_and(|value| {
            !(7..=64).contains(&value.len()) || !value.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    {
        return Err(LkeError::Input("invalid session metadata".into()));
    }
    Ok(())
}

pub(crate) fn validate_session_summary(value: &serde_json::Value) -> Result<String, LkeError> {
    let object = value
        .as_object()
        .ok_or_else(|| LkeError::Input("session summary must be a JSON object".into()))?;
    const ALLOWED: &[&str] = &[
        "goal",
        "completed",
        "pending",
        "blockers",
        "decisions",
        "affected_paths",
        "validation",
        "start_commit",
        "end_commit",
        "next_action",
        "unresolved_conflicts",
    ];
    if object.keys().any(|key| !ALLOWED.contains(&key.as_str())) {
        return Err(LkeError::Input(
            "session summary contains an unsupported field".into(),
        ));
    }
    const LIST_FIELDS: &[&str] = &[
        "completed",
        "pending",
        "blockers",
        "decisions",
        "affected_paths",
        "unresolved_conflicts",
    ];
    for field in LIST_FIELDS {
        if let Some(value) = object.get(*field) {
            let items = value.as_array().ok_or_else(|| {
                LkeError::Input(format!("session summary {field} must be a string array"))
            })?;
            if items.len() > 20
                || items.iter().any(|item| {
                    item.as_str().is_none_or(|text| {
                        text.len() > 512 || text.chars().any(char::is_control) || sensitive(text)
                    })
                })
            {
                return Err(LkeError::Input(format!(
                    "session summary {field} exceeds its item limit"
                )));
            }
        }
    }
    for (field, max_len) in [("goal", 2000), ("next_action", 512)] {
        if let Some(value) = object.get(field) {
            let text = value.as_str().ok_or_else(|| {
                LkeError::Input(format!("session summary {field} must be a string"))
            })?;
            if text.len() > max_len || text.chars().any(char::is_control) || sensitive(text) {
                return Err(LkeError::Input(format!(
                    "session summary {field} exceeds its text limit"
                )));
            }
        }
    }
    for field in ["start_commit", "end_commit"] {
        if let Some(value) = object.get(field) {
            let text = value.as_str().ok_or_else(|| {
                LkeError::Input(format!("session summary {field} must be a commit hash"))
            })?;
            if !(7..=64).contains(&text.len()) || !text.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(LkeError::Input(format!(
                    "session summary {field} is invalid"
                )));
            }
        }
    }
    if let Some(value) = object.get("validation") {
        let validation = value.as_object().ok_or_else(|| {
            LkeError::Input("session summary validation must be an object".into())
        })?;
        const VALIDATION_FIELDS: &[&str] = &["command", "result", "commit"];
        if validation
            .keys()
            .any(|key| !VALIDATION_FIELDS.contains(&key.as_str()))
        {
            return Err(LkeError::Input(
                "session validation contains an unsupported field".into(),
            ));
        }
        for (field, max_len) in [("command", 512), ("result", 256)] {
            if let Some(value) = validation.get(field) {
                let text = value.as_str().ok_or_else(|| {
                    LkeError::Input(format!("session validation {field} must be a string"))
                })?;
                if text.len() > max_len || text.chars().any(char::is_control) || sensitive(text) {
                    return Err(LkeError::Input(
                        "session validation text exceeds its limit".into(),
                    ));
                }
            }
        }
        if let Some(value) = validation.get("commit") {
            let text = value.as_str().ok_or_else(|| {
                LkeError::Input("session validation commit must be a hash".into())
            })?;
            if !(7..=64).contains(&text.len()) || !text.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(LkeError::Input(
                    "session validation commit is invalid".into(),
                ));
            }
        }
    }
    let encoded = serde_json::to_string(value)?;
    if encoded.len() > 4096 || sensitive(&encoded) {
        return Err(LkeError::Input(
            "session summary exceeds 4 KiB or contains secret-like data".into(),
        ));
    }
    Ok(encoded)
}

pub(crate) fn ensure_agent_grant_tx(
    transaction: &rusqlite::Transaction<'_>,
    agent_id: &str,
    scope_id: &str,
    write: bool,
) -> Result<(), LkeError> {
    let allowed: i64 = transaction.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM agents a
            JOIN agent_grants g ON g.agent_id=a.agent_id
            WHERE a.agent_id=?1 AND a.revoked_at IS NULL AND g.scope_id=?2
              AND g.can_read=1 AND (?3=0 OR g.can_write=1)
        )",
        rusqlite::params![agent_id, scope_id, i64::from(write)],
        |row| row.get(0),
    )?;
    if allowed != 1 {
        return Err(LkeError::Forbidden(
            "agent scope grant is missing or revoked".into(),
        ));
    }
    Ok(())
}

pub(crate) fn idempotency_replay<T: DeserializeOwned>(
    transaction: &rusqlite::Transaction<'_>,
    scope_id: &str,
    actor: &str,
    key: &str,
    hash: &str,
) -> Result<Option<T>, LkeError> {
    let old: Option<(String, String)> = transaction
        .query_row(
            "SELECT hash,result_json FROM idempotency WHERE scope_id=?1 AND actor=?2 AND key=?3",
            rusqlite::params![scope_id, actor, key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match old {
        Some((old_hash, result)) if old_hash == hash => Ok(Some(serde_json::from_str(&result)?)),
        Some(_) => Err(LkeError::Conflict("idempotency key reused".into())),
        None => Ok(None),
    }
}

pub(crate) fn idempotency_store<T: Serialize>(
    transaction: &rusqlite::Transaction<'_>,
    scope_id: &str,
    actor: &str,
    key: &str,
    hash: &str,
    value: &T,
    created_at: i64,
) -> Result<(), LkeError> {
    check_idempotency_quota(transaction, scope_id)?;
    transaction.execute(
        "INSERT INTO idempotency(scope_id,actor,key,hash,result_json,created_at)
         VALUES(?1,?2,?3,?4,?5,?6)",
        rusqlite::params![
            scope_id,
            actor,
            key,
            hash,
            serde_json::to_string(value)?,
            created_at
        ],
    )?;
    Ok(())
}
