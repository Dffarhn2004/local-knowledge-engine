use super::db::{
    audit, check_idempotency_quota, check_quota, constant_time_equal, ensure_agent_grant_tx,
    idempotency_replay, idempotency_store, now, open, sensitive, sha, validate_idempotency_key,
    validate_session_actor_scope,
};
use super::ops::backup;
use super::types::*;
use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use std::{collections::HashSet, path::PathBuf};
use uuid::Uuid;

pub fn owner_token_matches(p: &DataPaths, token: &str) -> Result<bool, LkeError> {
    if token.is_empty() || token.len() > 1024 {
        return Ok(false);
    }
    let connection = open(&p.database())?;
    let stored: Option<String> = connection
        .query_row(
            "SELECT value FROM metadata WHERE key='owner_token_sha256'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let supplied = sha(token.as_bytes());
    Ok(stored
        .as_deref()
        .is_some_and(|value| constant_time_equal(value.as_bytes(), supplied.as_bytes())))
}

pub(crate) const MAX_RETENTION_CANDIDATES: i64 = 200;

pub(crate) fn retention_candidates(
    connection: &Connection,
    scope_id: &str,
    cutoff_at: i64,
    keep_revisions: i64,
) -> Result<(Vec<RetentionCandidate>, bool), LkeError> {
    let mut statement = connection.prepare(
        "WITH ranked AS (
            SELECT r.scope_id,r.node_id,r.revision,r.content_sha256,r.created_at,
                   length(CAST(r.title AS BLOB))+length(CAST(r.content AS BLOB)) AS revision_bytes,
                   row_number() OVER(PARTITION BY r.node_id ORDER BY r.revision DESC) AS recency
            FROM node_revisions r
            WHERE r.scope_id=?1 AND r.is_current=0 AND r.state='superseded'
         )
         SELECT r.node_id,r.revision,r.content_sha256,r.revision_bytes,r.created_at
         FROM ranked r
         WHERE r.recency>?2 AND r.created_at<=?3
           AND NOT EXISTS(
               SELECT 1 FROM memory_pins p
               WHERE p.scope_id=r.scope_id AND p.node_id=r.node_id
           )
           AND NOT EXISTS(
               SELECT 1 FROM conflicts c
               WHERE c.scope_id=r.scope_id AND c.node_id=r.node_id
                 AND (c.state='open' OR c.base_revision=r.revision)
           )
           AND NOT EXISTS(
               SELECT 1 FROM memory_feedback f
               WHERE f.scope_id=r.scope_id AND f.node_id=r.node_id AND f.revision=r.revision
           )
           AND NOT EXISTS(
               SELECT 1 FROM compaction_plans p
               WHERE p.scope_id=r.scope_id AND p.node_id=r.node_id
                 AND p.expected_revision=r.revision
           )
           AND NOT EXISTS(
               SELECT 1 FROM compaction_operations o
               WHERE o.scope_id=r.scope_id AND o.node_id=r.node_id
                 AND (o.previous_revision=r.revision OR o.new_revision=r.revision)
           )
         ORDER BY r.created_at,r.node_id,r.revision
         LIMIT ?4",
    )?;
    let rows = statement.query_map(
        rusqlite::params![
            scope_id,
            keep_revisions,
            cutoff_at,
            MAX_RETENTION_CANDIDATES + 1
        ],
        |row| {
            Ok(RetentionCandidate {
                node_id: row.get(0)?,
                revision: row.get(1)?,
                content_sha256: row.get(2)?,
                revision_bytes: row.get(3)?,
                created_at: row.get(4)?,
            })
        },
    )?;
    let mut candidates = rows.collect::<Result<Vec<_>, _>>()?;
    let truncated = candidates.len() as i64 > MAX_RETENTION_CANDIDATES;
    if truncated {
        candidates.truncate(MAX_RETENTION_CANDIDATES as usize);
    }
    Ok((candidates, truncated))
}

pub(crate) fn retention_hash(
    scope_id: &str,
    older_than_days: i64,
    keep_revisions: i64,
    cutoff_at: i64,
    candidates: &[RetentionCandidate],
    truncated: bool,
) -> Result<String, LkeError> {
    Ok(sha(&serde_json::to_vec(&(
        scope_id,
        older_than_days,
        keep_revisions,
        cutoff_at,
        candidates,
        truncated,
    ))?))
}

pub fn propose_retention_plan_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    older_than_days: i64,
    keep_revisions: i64,
) -> Result<RetentionPlan, LkeError> {
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || !(30..=3650).contains(&older_than_days)
        || !(1..=50).contains(&keep_revisions)
    {
        return Err(LkeError::Input(
            "retention policy is outside its safe bounds".into(),
        ));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let plane: Option<String> = transaction
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    if plane.as_deref() == Some("master") || plane.is_none() {
        return Err(LkeError::Forbidden(
            "retention cleanup is limited to personal or project scopes".into(),
        ));
    }
    let at = now()?;
    transaction.execute(
        "UPDATE retention_plans SET state='expired'
         WHERE scope_id=?1 AND state='proposed' AND expires_at<=?2",
        rusqlite::params![scope_id, at],
    )?;
    let pending: i64 = transaction.query_row(
        "SELECT count(*) FROM retention_plans WHERE scope_id=?1 AND state='proposed'",
        [scope_id],
        |row| row.get(0),
    )?;
    if pending >= 20 {
        return Err(LkeError::Quota(
            "scope retention preview limit reached".into(),
        ));
    }
    let cutoff_at = at - older_than_days * 86_400;
    let (candidates, truncated) =
        retention_candidates(&transaction, scope_id, cutoff_at, keep_revisions)?;
    let candidates_json = serde_json::to_string(&candidates)?;
    if candidates_json.len() > 128_000 {
        return Err(LkeError::Quota("retention preview is too large".into()));
    }
    let expected_hash = retention_hash(
        scope_id,
        older_than_days,
        keep_revisions,
        cutoff_at,
        &candidates,
        truncated,
    )?;
    let id = Uuid::new_v4().to_string();
    let expires_at = at + 3_600;
    let estimated_bytes = candidates
        .iter()
        .map(|candidate| candidate.revision_bytes)
        .sum();
    check_quota(&transaction, scope_id, candidates_json.len() + 512, false)?;
    transaction.execute(
        "INSERT INTO retention_plans(
            plan_id,scope_id,older_than_days,keep_revisions,cutoff_at,
            candidates_json,candidate_count,estimated_bytes,truncated,
            expected_hash,state,created_at,expires_at
         ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'proposed',?11,?12)",
        rusqlite::params![
            id,
            scope_id,
            older_than_days,
            keep_revisions,
            cutoff_at,
            candidates_json,
            candidates.len() as i64,
            estimated_bytes,
            truncated,
            expected_hash,
            at,
            expires_at
        ],
    )?;
    audit(
        &transaction,
        scope_id,
        "retention.preview",
        &id,
        at,
        &serde_json::json!({
            "candidate_count": candidates.len(),
            "estimated_bytes": estimated_bytes,
            "truncated": truncated,
            "older_than_days": older_than_days,
            "keep_revisions": keep_revisions
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(RetentionPlan {
        id,
        scope_id: scope_id.into(),
        older_than_days,
        keep_revisions,
        candidate_count: candidates.len() as i64,
        estimated_bytes,
        truncated,
        expected_hash,
        state: "proposed".into(),
        expires_at,
        created_at: at,
    })
}

pub fn list_retention_plans(
    p: &DataPaths,
    scope_id: &str,
    limit: usize,
) -> Result<Vec<RetentionPlan>, LkeError> {
    if scope_id.trim().is_empty() || scope_id.len() > 128 || !(1..=20).contains(&limit) {
        return Err(LkeError::Input("retention plan limit must be 1–20".into()));
    }
    let connection = open(&p.database())?;
    let mut statement = connection.prepare(
        "SELECT plan_id,scope_id,older_than_days,keep_revisions,
                candidate_count,estimated_bytes,truncated,
                expected_hash,state,expires_at,created_at
         FROM retention_plans
         WHERE scope_id=?1 AND state='proposed' AND expires_at>unixepoch()
         ORDER BY created_at DESC,plan_id LIMIT ?2",
    )?;
    let rows = statement.query_map(rusqlite::params![scope_id, limit as i64], |row| {
        Ok(RetentionPlan {
            id: row.get(0)?,
            scope_id: row.get(1)?,
            older_than_days: row.get(2)?,
            keep_revisions: row.get(3)?,
            candidate_count: row.get(4)?,
            estimated_bytes: row.get(5)?,
            truncated: row.get(6)?,
            expected_hash: row.get(7)?,
            state: row.get(8)?,
            expires_at: row.get(9)?,
            created_at: row.get(10)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(LkeError::from)
}

pub fn apply_retention_plan_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    plan_id: &str,
    expected_hash: &str,
) -> Result<RetentionApplyResult, LkeError> {
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || plan_id.trim().is_empty()
        || plan_id.len() > 128
        || expected_hash.len() != 64
    {
        return Err(LkeError::Input("invalid retention approval".into()));
    }
    let plan_row = {
        let connection = open(&p.database())?;
        let row: Option<RetentionPlanRow> = connection
            .query_row(
                "SELECT scope_id,older_than_days,keep_revisions,cutoff_at,
                        candidates_json,truncated,expected_hash,state,expires_at
                 FROM retention_plans WHERE scope_id=?1 AND plan_id=?2",
                rusqlite::params![scope_id, plan_id],
                |row| {
                    Ok(RetentionPlanRow {
                        scope_id: row.get(0)?,
                        older_than_days: row.get(1)?,
                        keep_revisions: row.get(2)?,
                        cutoff_at: row.get(3)?,
                        candidates_json: row.get(4)?,
                        truncated: row.get(5)?,
                        expected_hash: row.get(6)?,
                        state: row.get(7)?,
                        expires_at: row.get(8)?,
                    })
                },
            )
            .optional()?;
        row.ok_or_else(|| LkeError::NotFound("retention plan not found".into()))?
    };
    if plan_row.state != "proposed" || plan_row.expected_hash != expected_hash {
        return Err(LkeError::Conflict(
            "retention plan is no longer pending or hash changed".into(),
        ));
    }
    let candidates: Vec<RetentionCandidate> = serde_json::from_str(&plan_row.candidates_json)?;
    if retention_hash(
        &plan_row.scope_id,
        plan_row.older_than_days,
        plan_row.keep_revisions,
        plan_row.cutoff_at,
        &candidates,
        plan_row.truncated,
    )? != plan_row.expected_hash
    {
        return Err(LkeError::Integrity("retention plan hash mismatch".into()));
    }
    if plan_row.expires_at <= now()? {
        let connection = open(&p.database())?;
        connection.execute(
            "UPDATE retention_plans SET state='expired'
             WHERE scope_id=?1 AND plan_id=?2 AND state='proposed'",
            rusqlite::params![scope_id, plan_id],
        )?;
        return Err(LkeError::Conflict("retention plan expired".into()));
    }
    let backup_file = if candidates.is_empty() {
        None
    } else {
        let path = backup(p, None)?;
        Some(
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        )
    };
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let plane: Option<String> = transaction
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    if plane.as_deref() == Some("master") || plane.is_none() {
        return Err(LkeError::Forbidden(
            "retention cleanup is limited to personal or project scopes".into(),
        ));
    }
    let state_and_hash: Option<(String, String, i64)> = transaction
        .query_row(
            "SELECT state,expected_hash,expires_at FROM retention_plans
             WHERE scope_id=?1 AND plan_id=?2",
            rusqlite::params![scope_id, plan_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let (state, current_plan_hash, expires_at) =
        state_and_hash.ok_or_else(|| LkeError::NotFound("retention plan not found".into()))?;
    if state != "proposed" || current_plan_hash != expected_hash || expires_at <= now()? {
        return Err(LkeError::Conflict(
            "retention plan changed or expired".into(),
        ));
    }
    let (current_candidates, truncated) = retention_candidates(
        &transaction,
        scope_id,
        plan_row.cutoff_at,
        plan_row.keep_revisions,
    )?;
    let current_hash = retention_hash(
        scope_id,
        plan_row.older_than_days,
        plan_row.keep_revisions,
        plan_row.cutoff_at,
        &current_candidates,
        truncated,
    )?;
    if current_hash != plan_row.expected_hash || current_candidates != candidates {
        return Err(LkeError::Conflict(
            "retention candidates changed; create a fresh preview".into(),
        ));
    }
    let at = now()?;
    let mut deleted_revisions = 0_i64;
    let mut deleted_evidence = 0_i64;
    for candidate in &candidates {
        let evidence_ids = {
            let mut statement = transaction.prepare(
                "SELECT evidence_id FROM revision_evidence
                 WHERE scope_id=?1 AND node_id=?2 AND revision=?3",
            )?;
            let rows = statement.query_map(
                rusqlite::params![scope_id, candidate.node_id, candidate.revision],
                |row| row.get::<_, String>(0),
            )?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        transaction.execute(
            "DELETE FROM revision_evidence
             WHERE scope_id=?1 AND node_id=?2 AND revision=?3",
            rusqlite::params![scope_id, candidate.node_id, candidate.revision],
        )?;
        let changed = transaction.execute(
            "DELETE FROM node_revisions
             WHERE scope_id=?1 AND node_id=?2 AND revision=?3
               AND is_current=0 AND state='superseded'
               AND content_sha256=?4",
            rusqlite::params![
                scope_id,
                candidate.node_id,
                candidate.revision,
                candidate.content_sha256
            ],
        )?;
        if changed != 1 {
            return Err(LkeError::Conflict(
                "a retention candidate changed during cleanup".into(),
            ));
        }
        deleted_revisions += 1;
        for evidence_id in evidence_ids {
            deleted_evidence += transaction.execute(
                "DELETE FROM evidence
                 WHERE scope_id=?1 AND id=?2
                   AND NOT EXISTS(SELECT 1 FROM revision_evidence WHERE scope_id=?1 AND evidence_id=?2)
                   AND NOT EXISTS(SELECT 1 FROM edge_evidence WHERE scope_id=?1 AND evidence_id=?2)
                   AND NOT EXISTS(SELECT 1 FROM conflicts WHERE scope_id=?1 AND evidence_id=?2)",
                rusqlite::params![scope_id, evidence_id],
            )? as i64;
        }
    }
    let applied = transaction.execute(
        "UPDATE retention_plans SET state='applied'
         WHERE scope_id=?1 AND plan_id=?2 AND state='proposed' AND expected_hash=?3",
        rusqlite::params![scope_id, plan_id, expected_hash],
    )?;
    if applied != 1 {
        return Err(LkeError::Conflict(
            "retention plan was already applied".into(),
        ));
    }
    let estimated_bytes = candidates
        .iter()
        .map(|candidate| candidate.revision_bytes)
        .sum();
    audit(
        &transaction,
        scope_id,
        "retention.apply",
        plan_id,
        at,
        &serde_json::json!({
            "deleted_revisions": deleted_revisions,
            "deleted_evidence": deleted_evidence,
            "estimated_bytes": estimated_bytes,
            "backup_file": backup_file.as_deref()
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(RetentionApplyResult {
        plan_id: plan_id.into(),
        deleted_revisions,
        deleted_evidence,
        estimated_bytes,
        backup_file,
    })
}

pub(crate) fn compaction_hash(
    scope_id: &str,
    node_id: &str,
    expected_revision: i64,
    input_revisions: &[i64],
    proposed_title: &str,
    proposed_content: &str,
) -> Result<String, LkeError> {
    Ok(sha(&serde_json::to_vec(&(
        scope_id,
        node_id,
        expected_revision,
        input_revisions,
        proposed_title,
        proposed_content,
    ))?))
}

pub fn propose_compaction(
    p: &DataPaths,
    agent_id: &str,
    input: CompactionWrite,
) -> Result<CompactionPlan, LkeError> {
    let CompactionWrite {
        scope_id,
        node_id,
        expected_revision,
        mut input_revisions,
        proposed_title,
        proposed_content,
        idempotency_key,
    } = input;
    validate_session_actor_scope(agent_id, &scope_id)?;
    validate_idempotency_key(&idempotency_key)?;
    input_revisions.sort_unstable();
    if node_id.trim().is_empty()
        || node_id.len() > 128
        || expected_revision < 1
        || !(2..=10).contains(&input_revisions.len())
        || input_revisions.windows(2).any(|pair| pair[0] == pair[1])
        || !input_revisions.contains(&expected_revision)
        || proposed_title.trim().is_empty()
        || proposed_title.len() > 512
        || proposed_content.is_empty()
        || proposed_content.len() > 16_384
        || [
            node_id.as_str(),
            proposed_title.as_str(),
            proposed_content.as_str(),
        ]
        .iter()
        .any(|value| value.as_bytes().contains(&0) || sensitive(value))
    {
        return Err(LkeError::Input("invalid compaction proposal".into()));
    }
    let payload_hash = compaction_hash(
        &scope_id,
        &node_id,
        expected_revision,
        &input_revisions,
        &proposed_title,
        &proposed_content,
    )?;
    let input_json = serde_json::to_string(&input_revisions)?;
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_agent_grant_tx(&transaction, agent_id, &scope_id, true)?;
    if let Some(existing) = idempotency_replay::<CompactionPlan>(
        &transaction,
        &scope_id,
        agent_id,
        &idempotency_key,
        &payload_hash,
    )? {
        return Ok(existing);
    }
    let plane: Option<String> = transaction
        .query_row("SELECT plane FROM scopes WHERE id=?1", [&scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    if plane.as_deref() == Some("master") || plane.is_none() {
        return Err(LkeError::Forbidden(
            "compaction requires a writable memory scope".into(),
        ));
    }
    let at = now()?;
    transaction.execute(
        "UPDATE compaction_plans SET state='expired'
         WHERE scope_id=?1 AND state='proposed' AND expires_at<=?2",
        rusqlite::params![scope_id, at],
    )?;
    let current: Option<(i64, String, String, String)> = transaction
        .query_row(
            "SELECT revision,title,content,state FROM node_revisions
             WHERE scope_id=?1 AND node_id=?2 AND is_current=1",
            rusqlite::params![scope_id, node_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let (current_revision, current_title, current_content, current_state) =
        current.ok_or_else(|| LkeError::NotFound("compaction node not found".into()))?;
    if current_revision != expected_revision {
        return Err(LkeError::Conflict(format!(
            "stale compaction base; current revision is {current_revision}"
        )));
    }
    if current_state != "active" {
        return Err(LkeError::Conflict(
            "only an active, undisputed node can be compacted".into(),
        ));
    }
    if current_title == proposed_title && current_content == proposed_content {
        return Err(LkeError::Input(
            "compaction proposal does not change the current assertion".into(),
        ));
    }
    let pinned: i64 = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM memory_pins WHERE scope_id=?1 AND node_id=?2)",
        rusqlite::params![scope_id, node_id],
        |row| row.get(0),
    )?;
    if pinned == 1 {
        return Err(LkeError::Conflict(
            "pinned memory cannot be compacted automatically".into(),
        ));
    }
    let conflicts: i64 = transaction.query_row(
        "SELECT count(*) FROM conflicts WHERE scope_id=?1 AND node_id=?2 AND state='open'",
        rusqlite::params![scope_id, node_id],
        |row| row.get(0),
    )?;
    if conflicts != 0 {
        return Err(LkeError::Conflict(
            "memory with open conflicts cannot be compacted".into(),
        ));
    }
    for revision in &input_revisions {
        let exists: i64 = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM node_revisions WHERE scope_id=?1 AND node_id=?2 AND revision=?3)",
            rusqlite::params![scope_id,node_id,revision],
            |row| row.get(0),
        )?;
        if exists != 1 {
            return Err(LkeError::Input(
                "compaction input revisions must belong to the same node and scope".into(),
            ));
        }
    }
    let pending: i64 = transaction.query_row(
        "SELECT count(*) FROM compaction_plans WHERE scope_id=?1 AND state='proposed'",
        [&scope_id],
        |row| row.get(0),
    )?;
    if pending >= 100 {
        return Err(LkeError::Quota(
            "scope compaction plan limit reached".into(),
        ));
    }
    let total_plans: i64 = transaction.query_row(
        "SELECT count(*) FROM compaction_plans WHERE scope_id=?1",
        [&scope_id],
        |row| row.get(0),
    )?;
    if total_plans >= 10_000 {
        return Err(LkeError::Quota(
            "scope compaction history limit reached".into(),
        ));
    }
    check_quota(
        &transaction,
        &scope_id,
        proposed_title.len() + proposed_content.len() + input_json.len() + 512,
        false,
    )?;
    check_idempotency_quota(&transaction, &scope_id)?;
    let id = Uuid::new_v4().to_string();
    let expires_at = at.saturating_add(24 * 60 * 60);
    let plan = CompactionPlan {
        id: id.clone(),
        scope_id: scope_id.clone(),
        node_id: node_id.clone(),
        expected_revision,
        input_revisions: input_revisions.clone(),
        proposed_title: proposed_title.clone(),
        proposed_content: proposed_content.clone(),
        expected_hash: payload_hash.clone(),
        state: "proposed".into(),
        expires_at,
        created_at: at,
        created_by: agent_id.into(),
    };
    transaction.execute(
        "INSERT INTO compaction_plans(
            plan_id,scope_id,node_id,expected_revision,input_revisions_json,
            proposed_title,proposed_content,expected_hash,state,expires_at,
            created_at,created_by
         ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'proposed',?9,?10,?11)",
        rusqlite::params![
            id,
            &scope_id,
            &node_id,
            expected_revision,
            input_json,
            &proposed_title,
            &proposed_content,
            payload_hash,
            expires_at,
            at,
            agent_id
        ],
    )?;
    idempotency_store(
        &transaction,
        &scope_id,
        agent_id,
        &idempotency_key,
        &payload_hash,
        &plan,
        at,
    )?;
    audit(
        &transaction,
        &scope_id,
        "compaction.propose",
        &id,
        at,
        &serde_json::json!({
            "node_id":node_id,
            "expected_revision":expected_revision,
            "input_revisions":input_revisions,
            "proposal_sha256":sha(proposed_content.as_bytes())
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(plan)
}

pub fn list_compaction_plans(
    p: &DataPaths,
    scope_id: &str,
    limit: usize,
) -> Result<Vec<CompactionPlan>, LkeError> {
    if scope_id.trim().is_empty() || scope_id.len() > 128 || !(1..=50).contains(&limit) {
        return Err(LkeError::Input("compaction limit must be 1–50".into()));
    }
    let connection = open(&p.database())?;
    let mut statement = connection.prepare(
        "SELECT plan_id,scope_id,node_id,expected_revision,input_revisions_json,
                proposed_title,proposed_content,expected_hash,state,expires_at,
                created_at,created_by
         FROM compaction_plans
         WHERE scope_id=?1 AND state='proposed' AND expires_at>?2
         ORDER BY created_at,plan_id LIMIT ?3",
    )?;
    let rows = statement.query_map(rusqlite::params![scope_id, now()?, limit as i64], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, String>(7)?,
            row.get::<_, String>(8)?,
            row.get::<_, i64>(9)?,
            row.get::<_, i64>(10)?,
            row.get::<_, String>(11)?,
        ))
    })?;
    let mut plans = Vec::new();
    for row in rows {
        let (
            id,
            scope_id,
            node_id,
            expected_revision,
            input_json,
            proposed_title,
            proposed_content,
            expected_hash,
            state,
            expires_at,
            created_at,
            created_by,
        ) = row?;
        plans.push(CompactionPlan {
            id,
            scope_id,
            node_id,
            expected_revision,
            input_revisions: serde_json::from_str(&input_json)?,
            proposed_title,
            proposed_content,
            expected_hash,
            state,
            expires_at,
            created_at,
            created_by,
        });
    }
    Ok(plans)
}

pub fn list_compaction_operations(
    p: &DataPaths,
    scope_id: &str,
    limit: usize,
) -> Result<Vec<CompactionOperation>, LkeError> {
    if scope_id.trim().is_empty() || scope_id.len() > 128 || !(1..=50).contains(&limit) {
        return Err(LkeError::Input("compaction limit must be 1–50".into()));
    }
    let connection = open(&p.database())?;
    let mut statement = connection.prepare(
        "SELECT operation_id,plan_id,scope_id,node_id,previous_revision,
                previous_state,new_revision,created_at,undone_at
         FROM compaction_operations WHERE scope_id=?1
         ORDER BY created_at DESC,operation_id LIMIT ?2",
    )?;
    let rows = statement.query_map(rusqlite::params![scope_id, limit as i64], |row| {
        Ok(CompactionOperation {
            id: row.get(0)?,
            plan_id: row.get(1)?,
            scope_id: row.get(2)?,
            node_id: row.get(3)?,
            previous_revision: row.get(4)?,
            previous_state: row.get(5)?,
            new_revision: row.get(6)?,
            created_at: row.get(7)?,
            undone_at: row.get(8)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(LkeError::from)
}

pub fn reject_compaction_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    plan_id: &str,
    expected_hash: &str,
) -> Result<(), LkeError> {
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let plan: Option<(String, i64, String)> = transaction
        .query_row(
            "SELECT expected_hash,expires_at,node_id FROM compaction_plans
         WHERE scope_id=?1 AND plan_id=?2 AND state='proposed'",
            rusqlite::params![scope_id, plan_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let (stored_hash, expires_at, node_id) =
        plan.ok_or_else(|| LkeError::NotFound("pending compaction plan not found".into()))?;
    if stored_hash != expected_hash {
        return Err(LkeError::Conflict("compaction plan hash changed".into()));
    }
    let at = now()?;
    if expires_at <= at {
        transaction.execute(
            "UPDATE compaction_plans SET state='expired' WHERE scope_id=?1 AND plan_id=?2",
            rusqlite::params![scope_id, plan_id],
        )?;
        audit(
            &transaction,
            scope_id,
            "compaction.expire",
            plan_id,
            at,
            "{}",
        )?;
        transaction.commit()?;
        return Err(LkeError::Conflict("compaction plan expired".into()));
    }
    transaction.execute(
        "UPDATE compaction_plans SET state='rejected' WHERE scope_id=?1 AND plan_id=?2 AND state='proposed'",
        rusqlite::params![scope_id,plan_id],
    )?;
    audit(
        &transaction,
        scope_id,
        "compaction.reject",
        plan_id,
        at,
        &serde_json::json!({"node_id":node_id}).to_string(),
    )?;
    transaction.commit()?;
    Ok(())
}

pub fn apply_compaction_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    plan_id: &str,
    expected_hash: &str,
) -> Result<CompactionOperation, LkeError> {
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || plan_id.trim().is_empty()
        || plan_id.len() > 128
        || expected_hash.len() != 64
    {
        return Err(LkeError::Input("invalid compaction approval".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let plan_data: Option<CompactionPlanRow> = transaction
        .query_row(
            "SELECT scope_id,node_id,expected_revision,input_revisions_json,
                proposed_title,proposed_content,expected_hash,state,expires_at,
                created_by,created_at,plan_id
         FROM compaction_plans WHERE scope_id=?1 AND plan_id=?2",
            rusqlite::params![scope_id, plan_id],
            |row| {
                Ok(CompactionPlanRow {
                    scope_id: row.get(0)?,
                    node_id: row.get(1)?,
                    expected_revision: row.get(2)?,
                    input_revisions_json: row.get(3)?,
                    proposed_title: row.get(4)?,
                    proposed_content: row.get(5)?,
                    expected_hash: row.get(6)?,
                    state: row.get(7)?,
                    expires_at: row.get(8)?,
                    created_by: row.get(9)?,
                    created_at: row.get(10)?,
                    plan_id: row.get(11)?,
                })
            },
        )
        .optional()?;
    let CompactionPlanRow {
        scope_id: plan_scope,
        node_id,
        expected_revision,
        input_revisions_json: input_json,
        proposed_title,
        proposed_content,
        expected_hash: stored_hash,
        state,
        expires_at,
        created_by: _created_by,
        created_at: _created_at,
        plan_id: _plan_id,
    } = plan_data.ok_or_else(|| LkeError::NotFound("compaction plan not found".into()))?;
    if state != "proposed" {
        return Err(LkeError::Conflict(
            "compaction plan is no longer pending".into(),
        ));
    }
    if stored_hash != expected_hash {
        return Err(LkeError::Conflict("compaction plan hash changed".into()));
    }
    let input_revisions: Vec<i64> = serde_json::from_str(&input_json)?;
    if compaction_hash(
        &plan_scope,
        &node_id,
        expected_revision,
        &input_revisions,
        &proposed_title,
        &proposed_content,
    )? != stored_hash
    {
        return Err(LkeError::Integrity(
            "compaction plan content hash mismatch".into(),
        ));
    }
    let at = now()?;
    if expires_at <= at {
        transaction.execute(
            "UPDATE compaction_plans SET state='expired' WHERE scope_id=?1 AND plan_id=?2",
            rusqlite::params![scope_id, plan_id],
        )?;
        audit(
            &transaction,
            scope_id,
            "compaction.expire",
            plan_id,
            at,
            "{}",
        )?;
        transaction.commit()?;
        return Err(LkeError::Conflict("compaction plan expired".into()));
    }
    let current: Option<(String, String, i64, String, String, String)> = transaction
        .query_row(
            "SELECT n.canonical_key,n.node_type,r.revision,r.title,r.content,r.state
         FROM nodes n JOIN node_revisions r
          ON r.scope_id=n.scope_id AND r.node_id=n.id
         WHERE n.scope_id=?1 AND n.id=?2 AND r.is_current=1",
            rusqlite::params![scope_id, node_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .optional()?;
    let (_key, _kind, current_revision, current_title, current_content, current_state) =
        current.ok_or_else(|| LkeError::NotFound("compaction node not found".into()))?;
    if current_revision != expected_revision || current_state != "active" {
        return Err(LkeError::Conflict(
            "compaction input revision changed".into(),
        ));
    }
    if current_title == proposed_title && current_content == proposed_content {
        return Err(LkeError::Conflict(
            "compaction result duplicates current assertion".into(),
        ));
    }
    let pinned: i64 = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM memory_pins WHERE scope_id=?1 AND node_id=?2)",
        rusqlite::params![scope_id, node_id],
        |row| row.get(0),
    )?;
    let conflicts: i64 = transaction.query_row(
        "SELECT count(*) FROM conflicts WHERE scope_id=?1 AND node_id=?2 AND state='open'",
        rusqlite::params![scope_id, node_id],
        |row| row.get(0),
    )?;
    if pinned != 0 || conflicts != 0 {
        return Err(LkeError::Conflict(
            "pinned or disputed memories cannot be compacted".into(),
        ));
    }
    let mut evidence_ids = HashSet::new();
    for revision in &input_revisions {
        let mut statement = transaction.prepare(
            "SELECT evidence_id FROM revision_evidence
             WHERE scope_id=?1 AND node_id=?2 AND revision=?3",
        )?;
        let rows = statement.query_map(rusqlite::params![scope_id, node_id, revision], |row| {
            row.get::<_, String>(0)
        })?;
        for row in rows {
            evidence_ids.insert(row?);
        }
    }
    let evidence_count = evidence_ids.len();
    if evidence_ids.is_empty() {
        return Err(LkeError::Integrity(
            "compaction input has no evidence".into(),
        ));
    }
    check_quota(
        &transaction,
        scope_id,
        proposed_title.len() + proposed_content.len() + 512,
        false,
    )?;
    let new_revision = current_revision + 1;
    transaction.execute(
        "UPDATE node_revisions SET is_current=0,state='superseded'
         WHERE scope_id=?1 AND node_id=?2 AND revision=?3 AND is_current=1",
        rusqlite::params![scope_id, node_id, current_revision],
    )?;
    transaction.execute(
        "INSERT INTO node_revisions(
            scope_id,node_id,revision,title,content,content_sha256,
            verification,state,created_at,is_current
         ) VALUES(?1,?2,?3,?4,?5,?6,'owner_confirmed','active',?7,1)",
        rusqlite::params![
            scope_id,
            node_id,
            new_revision,
            proposed_title,
            proposed_content,
            sha(proposed_content.as_bytes()),
            at
        ],
    )?;
    for evidence_id in evidence_ids {
        transaction.execute(
            "INSERT OR IGNORE INTO revision_evidence(scope_id,node_id,revision,evidence_id)
             VALUES(?1,?2,?3,?4)",
            rusqlite::params![scope_id, node_id, new_revision, evidence_id],
        )?;
    }
    let operation_id = Uuid::new_v4().to_string();
    let operation = CompactionOperation {
        id: operation_id.clone(),
        plan_id: plan_id.into(),
        scope_id: scope_id.into(),
        node_id: node_id.clone(),
        previous_revision: current_revision,
        previous_state: current_state.clone(),
        new_revision,
        created_at: at,
        undone_at: None,
    };
    transaction.execute(
        "INSERT INTO compaction_operations(
            operation_id,plan_id,scope_id,node_id,previous_revision,previous_state,
            new_revision,created_at,undone_at
         ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,NULL)",
        rusqlite::params![
            operation.id,
            operation.plan_id,
            scope_id,
            node_id,
            current_revision,
            current_state,
            new_revision,
            at
        ],
    )?;
    transaction.execute(
        "UPDATE compaction_plans SET state='applied' WHERE scope_id=?1 AND plan_id=?2 AND state='proposed'",
        rusqlite::params![scope_id,plan_id],
    )?;
    audit(
        &transaction,
        scope_id,
        "compaction.apply",
        plan_id,
        at,
        &serde_json::json!({
            "operation_id":operation.id,"node_id":node_id,"previous_revision":current_revision,
            "new_revision":new_revision,"evidence_count":evidence_count
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(operation)
}

pub fn undo_compaction_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    operation_id: &str,
) -> Result<Memory, LkeError> {
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let operation: Option<(String, String, i64, String, i64, Option<i64>)> = transaction
        .query_row(
            "SELECT node_id,plan_id,previous_revision,previous_state,new_revision,undone_at
         FROM compaction_operations WHERE scope_id=?1 AND operation_id=?2",
            rusqlite::params![scope_id, operation_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .optional()?;
    let (node_id, plan_id, previous_revision, previous_state, new_revision, undone_at) =
        operation.ok_or_else(|| LkeError::NotFound("compaction operation not found".into()))?;
    if undone_at.is_some() {
        return Err(LkeError::Conflict(
            "compaction operation is already undone".into(),
        ));
    }
    let current:Option<(i64,String)>=transaction.query_row(
        "SELECT revision,state FROM node_revisions WHERE scope_id=?1 AND node_id=?2 AND is_current=1",
        rusqlite::params![scope_id,node_id],
        |row|Ok((row.get(0)?,row.get(1)?))
    ).optional()?;
    let (current_revision, current_state) =
        current.ok_or_else(|| LkeError::NotFound("compaction node not found".into()))?;
    if current_revision != new_revision || current_state != "active" {
        return Err(LkeError::Conflict(
            "memory changed after compaction; undo is stale".into(),
        ));
    }
    let conflicts: i64 = transaction.query_row(
        "SELECT count(*) FROM conflicts WHERE scope_id=?1 AND node_id=?2 AND state='open'",
        rusqlite::params![scope_id, node_id],
        |row| row.get(0),
    )?;
    if conflicts > 0 {
        return Err(LkeError::Conflict(
            "memory has an open conflict; resolve it before undo".into(),
        ));
    }
    let at = now()?;
    transaction.execute(
        "UPDATE node_revisions SET is_current=0,state='superseded'
         WHERE scope_id=?1 AND node_id=?2 AND revision=?3 AND is_current=1",
        rusqlite::params![scope_id, node_id, new_revision],
    )?;
    transaction.execute(
        "UPDATE node_revisions SET is_current=1,state=?4
         WHERE scope_id=?1 AND node_id=?2 AND revision=?3",
        rusqlite::params![scope_id, node_id, previous_revision, previous_state],
    )?;
    transaction.execute(
        "UPDATE compaction_operations SET undone_at=?3
         WHERE scope_id=?1 AND operation_id=?2 AND undone_at IS NULL",
        rusqlite::params![scope_id, operation_id, at],
    )?;
    transaction.execute(
        "UPDATE compaction_plans SET state='undone'
         WHERE scope_id=?1 AND plan_id=?2 AND state='applied'",
        rusqlite::params![scope_id, plan_id],
    )?;
    let result: Memory = transaction.query_row(
        "SELECT n.id,n.scope_id,n.canonical_key,r.revision,r.title,r.content,r.state
         FROM nodes n JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id
         WHERE n.scope_id=?1 AND n.id=?2 AND r.is_current=1",
        rusqlite::params![scope_id, node_id],
        |row| {
            Ok(Memory {
                id: row.get(0)?,
                scope: row.get(1)?,
                key: row.get(2)?,
                revision: row.get(3)?,
                title: row.get(4)?,
                content: row.get(5)?,
                state: row.get(6)?,
            })
        },
    )?;
    audit(
        &transaction,
        scope_id,
        "compaction.undo",
        operation_id,
        at,
        &serde_json::json!({
            "plan_id":plan_id,"node_id":node_id,"restored_revision":previous_revision
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(result)
}

pub fn is_pinned(p: &DataPaths, scope_id: &str, node_id: &str) -> Result<bool, LkeError> {
    let connection = open(&p.database())?;
    let found: i64 = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM memory_pins WHERE scope_id=?1 AND node_id=?2)",
        rusqlite::params![scope_id, node_id],
        |row| row.get(0),
    )?;
    Ok(found == 1)
}

pub fn pin_node_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    node_id: &str,
    reason: &str,
) -> Result<(), LkeError> {
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || node_id.trim().is_empty()
        || node_id.len() > 128
        || reason.len() > 512
        || sensitive(reason)
        || reason.chars().any(char::is_control)
        || reason.as_bytes().contains(&0)
    {
        return Err(LkeError::Input("invalid pin request".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let node: i64 = transaction.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM nodes n JOIN scopes s ON s.id=n.scope_id
            WHERE n.scope_id=?1 AND n.id=?2 AND s.plane<>'master'
        )",
        rusqlite::params![scope_id, node_id],
        |row| row.get(0),
    )?;
    if node != 1 {
        return Err(LkeError::NotFound("memory not found in scope".into()));
    }
    let at = now()?;
    transaction.execute(
        "INSERT INTO memory_pins(scope_id,node_id,pinned_at,reason,created_by)
         VALUES(?1,?2,?3,?4,'owner-dashboard')
         ON CONFLICT(scope_id,node_id) DO UPDATE SET
           pinned_at=excluded.pinned_at,reason=excluded.reason,created_by=excluded.created_by",
        rusqlite::params![scope_id, node_id, at, reason],
    )?;
    audit(
        &transaction,
        scope_id,
        "memory.pin",
        node_id,
        at,
        &serde_json::json!({"reason":reason}).to_string(),
    )?;
    transaction.commit()?;
    Ok(())
}

pub fn unpin_node_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    node_id: &str,
) -> Result<bool, LkeError> {
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || node_id.trim().is_empty()
        || node_id.len() > 128
    {
        return Err(LkeError::Input("invalid unpin request".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let removed = transaction.execute(
        "DELETE FROM memory_pins WHERE scope_id=?1 AND node_id=?2",
        rusqlite::params![scope_id, node_id],
    )? > 0;
    if removed {
        let at = now()?;
        audit(&transaction, scope_id, "memory.unpin", node_id, at, "{}")?;
    }
    transaction.commit()?;
    Ok(removed)
}

pub fn record_feedback(
    p: &DataPaths,
    agent_id: &str,
    input: FeedbackWrite,
) -> Result<FeedbackRecord, LkeError> {
    let FeedbackWrite {
        scope_id,
        node_id,
        revision,
        useful,
        reason,
        idempotency_key,
    } = input;
    validate_session_actor_scope(agent_id, &scope_id)?;
    validate_idempotency_key(&idempotency_key)?;
    if node_id.trim().is_empty()
        || node_id.len() > 128
        || revision < 1
        || reason
            .as_deref()
            .is_some_and(|value| value.len() > 1000 || sensitive(value))
    {
        return Err(LkeError::Input("invalid feedback request".into()));
    }
    let payload = serde_json::json!({
        "operation":"record_feedback","scope_id":scope_id,"node_id":node_id,
        "revision":revision,"useful":useful,"reason":reason
    });
    let payload_hash = sha(&serde_json::to_vec(&payload)?);
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_agent_grant_tx(&transaction, agent_id, &scope_id, true)?;
    if let Some(existing) = idempotency_replay::<FeedbackRecord>(
        &transaction,
        &scope_id,
        agent_id,
        &idempotency_key,
        &payload_hash,
    )? {
        return Ok(existing);
    }
    let exists: i64 = transaction.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM node_revisions
            WHERE scope_id=?1 AND node_id=?2 AND revision=?3
        )",
        rusqlite::params![scope_id, node_id, revision],
        |row| row.get(0),
    )?;
    if exists != 1 {
        return Err(LkeError::NotFound(
            "memory revision not found in scope".into(),
        ));
    }
    check_quota(
        &transaction,
        &scope_id,
        reason.as_deref().map_or(0, str::len).saturating_add(256),
        false,
    )?;
    let created_at = now()?;
    check_idempotency_quota(&transaction, &scope_id)?;
    let record = FeedbackRecord {
        id: Uuid::new_v4().to_string(),
        scope_id: scope_id.clone(),
        node_id: node_id.clone(),
        revision,
        useful,
        reason: reason.clone(),
        created_at,
    };
    transaction.execute(
        "INSERT INTO memory_feedback(
            feedback_id,scope_id,node_id,revision,agent_id,useful,reason,created_at
         ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        rusqlite::params![
            record.id,
            &scope_id,
            &node_id,
            revision,
            agent_id,
            i64::from(useful),
            reason,
            created_at
        ],
    )?;
    idempotency_store(
        &transaction,
        &scope_id,
        agent_id,
        &idempotency_key,
        &payload_hash,
        &record,
        created_at,
    )?;
    audit(
        &transaction,
        &scope_id,
        "memory.feedback",
        &record.id,
        created_at,
        &serde_json::json!({"node_id":node_id,"revision":revision,"useful":useful}).to_string(),
    )?;
    transaction.commit()?;
    Ok(record)
}

pub fn memory_stats(p: &DataPaths, scope_id: &str) -> Result<MemoryStats, LkeError> {
    if scope_id.trim().is_empty() || scope_id.len() > 128 {
        return Err(LkeError::Input("invalid project scope".into()));
    }
    let connection = open(&p.database())?;
    let plane: Option<String> = connection
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    if plane.is_none() {
        return Err(LkeError::NotFound("scope not found".into()));
    }
    let (total_nodes,active_nodes,draft_nodes,disputed_nodes,archived_nodes,edges,open_conflicts,pending_compactions,pinned_nodes,feedback_entries,active_sessions,scope_bytes):
        (i64,i64,i64,i64,i64,i64,i64,i64,i64,i64,i64,i64) =
        connection.query_row(
            "SELECT
                (SELECT count(*) FROM nodes WHERE scope_id=?1),
                (SELECT count(*) FROM node_revisions WHERE scope_id=?1 AND is_current=1 AND state='active'),
                (SELECT count(*) FROM node_revisions WHERE scope_id=?1 AND is_current=1 AND state='draft'),
                (SELECT count(*) FROM node_revisions WHERE scope_id=?1 AND is_current=1 AND state='disputed'),
                (SELECT count(*) FROM node_revisions WHERE scope_id=?1 AND is_current=1 AND state='archived'),
                (SELECT count(*) FROM edges WHERE scope_id=?1),
                (SELECT count(*) FROM conflicts WHERE scope_id=?1 AND state='open'),
                (SELECT count(*) FROM compaction_plans WHERE scope_id=?1 AND state='proposed' AND expires_at>unixepoch()),
                (SELECT count(*) FROM memory_pins WHERE scope_id=?1),
                ((SELECT count(*) FROM memory_feedback WHERE scope_id=?1)+(SELECT count(*) FROM skill_feedback WHERE scope_id=?1)+(SELECT count(*) FROM project_skill_links WHERE scope_id=?1)),
                (SELECT count(*) FROM sessions WHERE scope_id=?1 AND status='active'),
                (SELECT COALESCE(sum(length(CAST(r.title AS BLOB))+length(CAST(r.content AS BLOB))),0)
                   FROM node_revisions r WHERE r.scope_id=?1)
                  +(SELECT COALESCE(sum(length(CAST(e.source_ref AS BLOB))),0) FROM evidence e WHERE e.scope_id=?1)
                  +(SELECT COALESCE(sum(length(CAST(c.candidate_title AS BLOB))+length(CAST(c.candidate_content AS BLOB))),0) FROM conflicts c WHERE c.scope_id=?1)
                  +(SELECT COALESCE(sum(length(CAST(f.reason AS BLOB))),0) FROM memory_feedback f WHERE f.scope_id=?1)
                  +(SELECT COALESCE(sum(length(CAST(p.reason AS BLOB))),0) FROM memory_pins p WHERE p.scope_id=?1)
                  +(SELECT COALESCE(sum(length(CAST(cp.proposed_title AS BLOB))+length(CAST(cp.proposed_content AS BLOB))),0) FROM compaction_plans cp WHERE cp.scope_id=?1)
                  +(SELECT COALESCE(sum(length(CAST(rp.candidates_json AS BLOB))),0) FROM retention_plans rp WHERE rp.scope_id=?1)
                  +(SELECT COALESCE(sum(COALESCE(length(CAST(sf.reason AS BLOB)),0)+COALESCE(length(CAST(sf.evidence_ref AS BLOB)),0)),0) FROM skill_feedback sf WHERE sf.scope_id=?1)",
            [scope_id],
            |row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?,row.get(5)?,row.get(6)?,row.get(7)?,row.get(8)?,row.get(9)?,row.get(10)?,row.get(11)?))
        )?;
    let global_used_bytes:i64=connection.query_row(
        "SELECT
            (SELECT COALESCE(sum(length(CAST(title AS BLOB))+length(CAST(content AS BLOB))),0) FROM node_revisions)
           +(SELECT COALESCE(sum(length(CAST(source_ref AS BLOB))),0) FROM evidence)
           +(SELECT COALESCE(sum(length(CAST(candidate_title AS BLOB))+length(CAST(candidate_content AS BLOB))),0) FROM conflicts)
           +(SELECT COALESCE(sum(length(CAST(reason AS BLOB))),0) FROM memory_feedback)
           +(SELECT COALESCE(sum(length(CAST(reason AS BLOB))),0) FROM memory_pins)
           +(SELECT COALESCE(sum(length(CAST(proposed_title AS BLOB))+length(CAST(proposed_content AS BLOB))),0) FROM compaction_plans)
           +(SELECT COALESCE(sum(length(CAST(candidates_json AS BLOB))),0) FROM retention_plans)
           +(SELECT COALESCE(sum(COALESCE(length(CAST(reason AS BLOB)),0)+COALESCE(length(CAST(evidence_ref AS BLOB)),0)),0) FROM skill_feedback)+(SELECT COALESCE(sum(length(CAST(reason AS BLOB))),0) FROM project_skill_links)+(SELECT COALESCE(sum(length(CAST(body AS BLOB))),0) FROM chat_messages)",
        [],
        |row|row.get(0)
    )?;
    Ok(MemoryStats {
        scope_id: scope_id.into(),
        total_nodes,
        active_nodes,
        draft_nodes,
        disputed_nodes,
        archived_nodes,
        edges,
        open_conflicts,
        pending_compactions,
        pinned_nodes,
        feedback_entries,
        active_sessions,
        scope_bytes,
        global_used_bytes,
        quota_bytes: 3_i64 * 1024 * 1024 * 1024,
    })
}

pub fn dashboard_stats(p: &DataPaths) -> Result<DashboardStats, LkeError> {
    let connection = open(&p.database())?;
    let (
        projects,
        active_nodes,
        draft_nodes,
        disputed_nodes,
        archived_nodes,
        edges,
        active_agents,
        pinned_nodes,
        pending_compactions,
    ): (i64, i64, i64, i64, i64, i64, i64, i64, i64) = connection.query_row(
        "SELECT
            (SELECT count(*) FROM projects),
            (SELECT count(*) FROM node_revisions WHERE is_current=1 AND state='active'),
            (SELECT count(*) FROM node_revisions WHERE is_current=1 AND state='draft'),
            (SELECT count(*) FROM node_revisions WHERE is_current=1 AND state='disputed'),
            (SELECT count(*) FROM node_revisions WHERE is_current=1 AND state='archived'),
            (SELECT count(*) FROM edges),
            (SELECT count(*) FROM agents WHERE revoked_at IS NULL),
            (SELECT count(*) FROM memory_pins),
            (SELECT count(*) FROM compaction_plans WHERE state='proposed' AND expires_at>unixepoch())",
        [],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
                row.get(8)?,
            ))
        },
    )?;
    let database = p.database();
    let mut database_bytes = std::fs::metadata(&database)
        .map(|metadata| metadata.len())
        .unwrap_or_default();
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{}", database.to_string_lossy(), suffix));
        database_bytes = database_bytes.saturating_add(
            std::fs::metadata(sidecar)
                .map(|metadata| metadata.len())
                .unwrap_or_default(),
        );
    }
    Ok(DashboardStats {
        projects,
        active_nodes,
        draft_nodes,
        disputed_nodes,
        archived_nodes,
        edges,
        active_agents,
        pinned_nodes,
        pending_compactions,
        database_bytes,
    })
}
