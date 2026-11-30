use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{OptionalExtension, TransactionBehavior};
use uuid::Uuid;
use super::db::{
    audit, ensure_agent_grant_tx, idempotency_replay, idempotency_store,
    now, open, sha, validate_idempotency_key, validate_session_actor_scope,
    validate_session_metadata, validate_session_summary,
};
use super::types::*;

pub(crate) fn session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRecord> {
    Ok(SessionRecord {
        id: row.get(0)?,
        scope_id: row.get(1)?,
        agent_id: row.get(2)?,
        goal: row.get(3)?,
        branch: row.get(4)?,
        commit_sha: row.get(5)?,
        status: row.get(6)?,
        latest_sequence: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}


pub(crate) fn session_by_id(
    transaction: &rusqlite::Transaction<'_>,
    scope_id: &str,
    session_id: &str,
) -> Result<SessionRecord, LkeError> {
    transaction
        .query_row(
            "SELECT id,scope_id,agent_id,goal,branch,commit_sha,status,latest_sequence,created_at,updated_at
             FROM sessions WHERE scope_id=?1 AND id=?2",
            rusqlite::params![scope_id, session_id],
            session_row,
        )
        .optional()?
        .ok_or_else(|| LkeError::NotFound("session not found".into()))
}

pub(crate) fn insert_checkpoint(
    transaction: &rusqlite::Transaction<'_>,
    scope_id: &str,
    session_id: &str,
    sequence: i64,
    summary_json: &str,
    created_at: i64,
) -> Result<String, LkeError> {
    let id = Uuid::new_v4().to_string();
    transaction.execute(
        "INSERT INTO checkpoints(id,scope_id,session_id,sequence,summary_json,created_at)
         VALUES(?1,?2,?3,?4,?5,?6)",
        rusqlite::params![id, scope_id, session_id, sequence, summary_json, created_at],
    )?;
    transaction.execute(
        "DELETE FROM checkpoints WHERE scope_id=?1 AND session_id=?2 AND sequence<=?3",
        rusqlite::params![scope_id, session_id, sequence.saturating_sub(3)],
    )?;
    Ok(id)
}

pub fn session_start(
    p: &DataPaths,
    agent_id: &str,
    scope_id: &str,
    goal: &str,
    branch: Option<&str>,
    commit_sha: Option<&str>,
    idempotency_key: &str,
) -> Result<SessionRecord, LkeError> {
    validate_session_actor_scope(agent_id, scope_id)?;
    validate_session_metadata(Some(goal), branch, commit_sha)?;
    validate_idempotency_key(idempotency_key)?;
    let payload = serde_json::json!({
        "operation":"session_start","scope_id":scope_id,"goal":goal,
        "branch":branch,"commit_sha":commit_sha
    });
    let hash = sha(&serde_json::to_vec(&payload)?);
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_agent_grant_tx(&transaction, agent_id, scope_id, true)?;
    if let Some(existing) = idempotency_replay::<SessionRecord>(
        &transaction,
        scope_id,
        agent_id,
        idempotency_key,
        &hash,
    )? {
        return Ok(existing);
    }
    let active: i64 = transaction.query_row(
        "SELECT count(*) FROM sessions WHERE agent_id=?1 AND status='active'",
        [agent_id],
        |row| row.get(0),
    )?;
    if active >= 100 {
        return Err(LkeError::Quota("agent active session limit reached".into()));
    }
    let created_at = now()?;
    let record = SessionRecord {
        id: Uuid::new_v4().to_string(),
        scope_id: scope_id.to_string(),
        agent_id: agent_id.to_string(),
        goal: goal.to_string(),
        branch: branch.map(str::to_string),
        commit_sha: commit_sha.map(str::to_string),
        status: "active".into(),
        latest_sequence: 0,
        created_at,
        updated_at: created_at,
    };
    transaction.execute(
        "INSERT INTO sessions(id,scope_id,agent_id,goal,branch,commit_sha,status,latest_sequence,created_at,updated_at)
         VALUES(?1,?2,?3,?4,?5,?6,'active',0,?7,?7)",
        rusqlite::params![
            record.id,
            record.scope_id,
            record.agent_id,
            record.goal,
            record.branch,
            record.commit_sha,
            created_at
        ],
    )?;
    audit(
        &transaction,
        scope_id,
        "session.start",
        &record.id,
        created_at,
        &serde_json::json!({"agent_id":agent_id}).to_string(),
    )?;
    idempotency_store(
        &transaction,
        scope_id,
        agent_id,
        idempotency_key,
        &hash,
        &record,
        created_at,
    )?;
    transaction.commit()?;
    Ok(record)
}

pub fn session_checkpoint(
    p: &DataPaths,
    agent_id: &str,
    scope_id: &str,
    session_id: &str,
    expected_sequence: i64,
    summary: &serde_json::Value,
    idempotency_key: &str,
) -> Result<SessionCheckpoint, LkeError> {
    validate_session_actor_scope(agent_id, scope_id)?;
    if session_id.trim().is_empty() || session_id.len() > 64 || expected_sequence < 0 {
        return Err(LkeError::Input(
            "invalid checkpoint session or sequence".into(),
        ));
    }
    let summary_json = validate_session_summary(summary)?;
    validate_idempotency_key(idempotency_key)?;
    let payload = serde_json::json!({
        "operation":"session_checkpoint","scope_id":scope_id,"session_id":session_id,
        "expected_sequence":expected_sequence,"summary":summary
    });
    let hash = sha(&serde_json::to_vec(&payload)?);
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_agent_grant_tx(&transaction, agent_id, scope_id, true)?;
    if let Some(existing) = idempotency_replay::<SessionCheckpoint>(
        &transaction,
        scope_id,
        agent_id,
        idempotency_key,
        &hash,
    )? {
        return Ok(existing);
    }
    let session = session_by_id(&transaction, scope_id, session_id)?;
    if session.agent_id != agent_id {
        return Err(LkeError::Forbidden(
            "session belongs to another agent".into(),
        ));
    }
    if session.status != "active" || session.latest_sequence != expected_sequence {
        return Err(LkeError::Conflict(
            "session status or checkpoint sequence changed".into(),
        ));
    }
    let sequence = expected_sequence
        .checked_add(1)
        .ok_or_else(|| LkeError::Input("checkpoint sequence overflow".into()))?;
    let created_at = now()?;
    let id = insert_checkpoint(
        &transaction,
        scope_id,
        session_id,
        sequence,
        &summary_json,
        created_at,
    )?;
    let changed = transaction.execute(
        "UPDATE sessions SET latest_sequence=?1,updated_at=?2
         WHERE scope_id=?3 AND id=?4 AND agent_id=?5 AND status='active' AND latest_sequence=?6",
        rusqlite::params![
            sequence,
            created_at,
            scope_id,
            session_id,
            agent_id,
            expected_sequence
        ],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "session checkpoint compare-and-swap failed".into(),
        ));
    }
    let checkpoint = SessionCheckpoint {
        id,
        session_id: session_id.into(),
        sequence,
        created_at,
    };
    audit(
        &transaction,
        scope_id,
        "session.checkpoint",
        session_id,
        created_at,
        &serde_json::json!({"sequence":sequence,"agent_id":agent_id}).to_string(),
    )?;
    idempotency_store(
        &transaction,
        scope_id,
        agent_id,
        idempotency_key,
        &hash,
        &checkpoint,
        created_at,
    )?;
    transaction.commit()?;
    Ok(checkpoint)
}

pub fn session_end(
    p: &DataPaths,
    agent_id: &str,
    request: SessionEndRequest,
) -> Result<SessionEnd, LkeError> {
    let SessionEndRequest {
        scope_id,
        session_id,
        expected_sequence,
        summary,
        state,
        idempotency_key,
    } = request;
    let (scope_id, session_id, state, idempotency_key) = (
        scope_id.as_str(),
        session_id.as_str(),
        state.as_str(),
        idempotency_key.as_str(),
    );
    validate_session_actor_scope(agent_id, scope_id)?;
    if session_id.trim().is_empty()
        || session_id.len() > 64
        || expected_sequence < 0
        || !matches!(state, "complete" | "partial")
    {
        return Err(LkeError::Input("invalid session end metadata".into()));
    }
    let summary_json = validate_session_summary(&summary)?;
    validate_idempotency_key(idempotency_key)?;
    let payload = serde_json::json!({
        "operation":"session_end","scope_id":scope_id,"session_id":session_id,
        "expected_sequence":expected_sequence,"summary":summary,"state":state
    });
    let hash = sha(&serde_json::to_vec(&payload)?);
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_agent_grant_tx(&transaction, agent_id, scope_id, true)?;
    if let Some(existing) =
        idempotency_replay::<SessionEnd>(&transaction, scope_id, agent_id, idempotency_key, &hash)?
    {
        return Ok(existing);
    }
    let session = session_by_id(&transaction, scope_id, session_id)?;
    if session.agent_id != agent_id {
        return Err(LkeError::Forbidden(
            "session belongs to another agent".into(),
        ));
    }
    if session.status != "active" || session.latest_sequence != expected_sequence {
        return Err(LkeError::Conflict(
            "session status or checkpoint sequence changed".into(),
        ));
    }
    let sequence = expected_sequence
        .checked_add(1)
        .ok_or_else(|| LkeError::Input("checkpoint sequence overflow".into()))?;
    let closed_at = now()?;
    let checkpoint_id = insert_checkpoint(
        &transaction,
        scope_id,
        session_id,
        sequence,
        &summary_json,
        closed_at,
    )?;
    let handover_id = Uuid::new_v4().to_string();
    transaction.execute(
        "INSERT INTO handovers(id,scope_id,session_id,summary_json,branch,commit_sha,state,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        rusqlite::params![
            handover_id,
            scope_id,
            session_id,
            summary_json,
            session.branch,
            session.commit_sha,
            state,
            closed_at
        ],
    )?;
    let changed = transaction.execute(
        "UPDATE sessions SET status='closed',latest_sequence=?1,updated_at=?2
         WHERE scope_id=?3 AND id=?4 AND agent_id=?5 AND status='active' AND latest_sequence=?6",
        rusqlite::params![
            sequence,
            closed_at,
            scope_id,
            session_id,
            agent_id,
            expected_sequence
        ],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "session end compare-and-swap failed".into(),
        ));
    }
    let result = SessionEnd {
        session_id: session_id.into(),
        checkpoint_id,
        handover_id,
        sequence,
        state: state.into(),
        closed_at,
    };
    audit(
        &transaction,
        scope_id,
        "session.end",
        session_id,
        closed_at,
        &serde_json::json!({"sequence":sequence,"state":state,"agent_id":agent_id}).to_string(),
    )?;
    idempotency_store(
        &transaction,
        scope_id,
        agent_id,
        idempotency_key,
        &hash,
        &result,
        closed_at,
    )?;
    transaction.commit()?;
    Ok(result)
}

pub fn list_handovers(
    p: &DataPaths,
    agent_id: &str,
    scope_id: &str,
    limit: usize,
) -> Result<Vec<Handover>, LkeError> {
    validate_session_actor_scope(agent_id, scope_id)?;
    if !(1..=50).contains(&limit) {
        return Err(LkeError::Input(
            "handover list limit must be between 1 and 50".into(),
        ));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
    ensure_agent_grant_tx(&transaction, agent_id, scope_id, false)?;
    let raw_rows = {
        let mut statement = transaction.prepare(
            "SELECT id,session_id,summary_json,branch,commit_sha,state,created_at
             FROM handovers WHERE scope_id=?1
             ORDER BY created_at DESC,id DESC LIMIT ?2",
        )?;
        let rows = statement.query_map(rusqlite::params![scope_id, limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, i64>(6)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let handovers = raw_rows
        .into_iter()
        .map(
            |(id, session_id, summary_json, branch, commit_sha, state, created_at)| {
                let summary = serde_json::from_str(&summary_json)
                    .map_err(|_| LkeError::Integrity("stored handover is invalid".into()))?;
                Ok(Handover {
                    id,
                    session_id,
                    summary,
                    branch,
                    commit_sha,
                    state,
                    created_at,
                })
            },
        )
        .collect::<Result<Vec<_>, LkeError>>()?;
    transaction.commit()?;
    Ok(handovers)
}

pub fn get_handover(
    p: &DataPaths,
    agent_id: &str,
    scope_id: &str,
    session_id: &str,
) -> Result<Handover, LkeError> {
    validate_session_actor_scope(agent_id, scope_id)?;
    if session_id.trim().is_empty() || session_id.len() > 64 {
        return Err(LkeError::Input("invalid handover session".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
    ensure_agent_grant_tx(&transaction, agent_id, scope_id, false)?;
    let row: Option<HandoverRow> = transaction
        .query_row(
            "SELECT id,summary_json,branch,commit_sha,state,created_at
             FROM handovers WHERE scope_id=?1 AND session_id=?2
             ORDER BY created_at DESC,id DESC LIMIT 1",
            rusqlite::params![scope_id, session_id],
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
    let (id, summary_json, branch, commit_sha, state, created_at) =
        row.ok_or_else(|| LkeError::NotFound("handover not found".into()))?;
    let summary = serde_json::from_str(&summary_json)
        .map_err(|_| LkeError::Integrity("stored handover is invalid".into()))?;
    transaction.commit()?;
    Ok(Handover {
        id,
        session_id: session_id.into(),
        summary,
        branch,
        commit_sha,
        state,
        created_at,
    })
}

