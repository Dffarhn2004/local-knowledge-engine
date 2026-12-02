use super::db::{
    audit, check_idempotency_quota, check_quota, constant_time_equal, ensure_agent_grant_tx,
    idempotency_replay, idempotency_store, now, open, safe_evidence_ref, sensitive, sha,
    validate_idempotency_key, validate_session_actor_scope,
};
use super::retrieval::upsert_embedding_for_memory;
use super::types::*;
use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use std::collections::HashSet;
use uuid::Uuid;

pub fn write(p: &DataPaths, i: Write) -> Result<Memory, LkeError> {
    write_as(p, "owner-cli", i)
}
pub fn write_as(p: &DataPaths, actor: &str, i: Write) -> Result<Memory, LkeError> {
    if actor.trim().is_empty() || actor.len() > 128 {
        return Err(LkeError::Input("invalid write actor".into()));
    }
    if i.scope == "master" {
        return Err(LkeError::Input(
            "Master is read-only to general memory".into(),
        ));
    }
    if i.key.trim().is_empty()
        || i.key.len() > 200
        || i.kind.trim().is_empty()
        || i.kind.len() > 64
        || i.content.is_empty()
        || i.content.len() > 16384
        || i.title.trim().is_empty()
        || i.title.len() > 512
        || i.source_ref.trim().is_empty()
        || i.source_ref.len() > 1024
        || !safe_evidence_ref(&i.source_ref)
        || i.idempotency_key.is_empty()
        || i.idempotency_key.len() > 128
        || !i
            .idempotency_key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c))
        || [
            i.key.as_str(),
            i.kind.as_str(),
            i.title.as_str(),
            i.content.as_str(),
            i.source_ref.as_str(),
        ]
        .iter()
        .any(|value| value.as_bytes().contains(&0))
    {
        return Err(LkeError::Input(
            "empty, invalid, or oversized fields".into(),
        ));
    }
    if sensitive(&i.key) || sensitive(&i.title) || sensitive(&i.content) || sensitive(&i.source_ref)
    {
        return Err(LkeError::Input("secret-like content rejected".into()));
    }
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let payload = serde_json::to_vec(&i)?;
    let h = sha(&payload);
    let old: Option<(String, String)> = t
        .query_row(
            "SELECT hash,result_json FROM idempotency WHERE scope_id=?1 AND actor=?2 AND key=?3",
            rusqlite::params![i.scope, actor, i.idempotency_key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((a, b)) = old {
        if a != h {
            return Err(LkeError::Conflict("idempotency key reused".into()));
        }
        return Ok(serde_json::from_str(&b)?);
    }
    check_quota(
        &t,
        &i.scope,
        i.title.len() + i.content.len() + i.source_ref.len() + 512,
        false,
    )?;
    let current:Option<Memory>=t.query_row("SELECT n.id,n.scope_id,n.canonical_key,r.revision,r.title,r.content,r.state FROM nodes n JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id WHERE n.scope_id=?1 AND n.canonical_key=?2 AND r.is_current=1",rusqlite::params![i.scope,i.key],|r|Ok(Memory{id:r.get(0)?,scope:r.get(1)?,key:r.get(2)?,revision:r.get(3)?,title:r.get(4)?,content:r.get(5)?,state:r.get(6)?})).optional()?;
    let n = now()?;
    check_idempotency_quota(&t, &i.scope)?;
    let m = if let Some(o) = current {
        if o.title == i.title && o.content == i.content {
            o
        } else {
            if o.state == "disputed" {
                return Err(LkeError::Conflict(
                    "memory has open conflict candidates; owner resolution is required".into(),
                ));
            }
            if o.state == "archived" {
                return Err(LkeError::Conflict(
                    "memory is archived; the owner must restore it first".into(),
                ));
            }
            if i.expected_revision != Some(o.revision) {
                return Err(LkeError::Conflict(
                    "stale or missing expected revision".into(),
                ));
            }
            let next_revision = o
                .revision
                .checked_add(1)
                .ok_or_else(|| LkeError::Quota("memory revision limit reached".into()))?;
            t.execute("UPDATE node_revisions SET is_current=0,state='superseded' WHERE scope_id=?1 AND node_id=?2 AND is_current=1",rusqlite::params![i.scope,o.id])?;
            insert(&t, &i, &o.id, next_revision, n)?
        }
    } else {
        if i.expected_revision.is_some() {
            return Err(LkeError::Conflict(
                "expected revision supplied for a new memory".into(),
            ));
        }
        check_quota(
            &t,
            &i.scope,
            i.title.len() + i.content.len() + i.source_ref.len() + 1024,
            true,
        )?;
        let id = Uuid::new_v4().to_string();
        t.execute(
            "INSERT INTO nodes VALUES(?1,?2,?3,?4,?5)",
            rusqlite::params![id, i.scope, i.key, i.kind, n],
        )?;
        insert(&t, &i, &id, 1, n)?
    };
    t.execute(
        "INSERT INTO idempotency VALUES(?1,?2,?3,?4,?5,?6)",
        rusqlite::params![
            i.scope,
            actor,
            i.idempotency_key,
            h,
            serde_json::to_string(&m)?,
            n
        ],
    )?;
    audit(
        &t,
        &i.scope,
        "memory.write",
        &m.id,
        n,
        &serde_json::json!({"revision":m.revision,"actor":actor}).to_string(),
    )?;
    // Best-effort local index update; failures must not block the durable write.
    let _ = upsert_embedding_for_memory(&t, p, &m);
    t.commit()?;
    Ok(m)
}
pub(crate) fn insert(
    t: &rusqlite::Transaction<'_>,
    i: &Write,
    id: &str,
    rev: i64,
    n: i64,
) -> Result<Memory, LkeError> {
    let e = Uuid::new_v4().to_string();
    t.execute(
        "INSERT INTO evidence VALUES(?1,?2,?3,?4)",
        rusqlite::params![e, i.scope, i.source_ref, n],
    )?;
    t.execute(
        "INSERT INTO node_revisions VALUES(?1,?2,?3,?4,?5,?6,'observed','draft',?7,1)",
        rusqlite::params![
            i.scope,
            id,
            rev,
            i.title,
            i.content,
            sha(i.content.as_bytes()),
            n
        ],
    )?;
    t.execute(
        "INSERT INTO revision_evidence VALUES(?1,?2,?3,?4)",
        rusqlite::params![i.scope, id, rev, e],
    )?;
    Ok(Memory {
        id: id.into(),
        scope: i.scope.clone(),
        key: i.key.clone(),
        revision: rev,
        title: i.title.clone(),
        content: i.content.clone(),
        state: "draft".into(),
    })
}
pub(crate) fn resolve_node_redirect(
    connection: &Connection,
    scope_id: &str,
    node_id: &str,
) -> Result<String, LkeError> {
    let mut current = node_id.to_string();
    let mut seen = HashSet::new();
    for _ in 0..16 {
        if !seen.insert(current.clone()) {
            return Err(LkeError::Integrity("node redirect cycle detected".into()));
        }
        let next: Option<String> = connection
            .query_row(
                "SELECT target_id FROM node_redirects WHERE scope_id=?1 AND source_id=?2",
                rusqlite::params![scope_id, current],
                |row| row.get(0),
            )
            .optional()?;
        match next {
            Some(target) => current = target,
            None => return Ok(current),
        }
    }
    Err(LkeError::Integrity(
        "node redirect chain exceeds 16 links".into(),
    ))
}
pub fn get(p: &DataPaths, s: &str, id: &str) -> Result<Memory, LkeError> {
    let c = open(&p.database())?;
    let resolved_id = resolve_node_redirect(&c, s, id)?;
    c.query_row("SELECT n.id,n.scope_id,n.canonical_key,r.revision,r.title,r.content,r.state FROM nodes n JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id WHERE n.scope_id=?1 AND n.id=?2 AND r.is_current=1",rusqlite::params![s,resolved_id],|r|Ok(Memory{id:r.get(0)?,scope:r.get(1)?,key:r.get(2)?,revision:r.get(3)?,title:r.get(4)?,content:r.get(5)?,state:r.get(6)?})).optional()?.ok_or_else(||LkeError::NotFound("memory not found".into()))
}
pub fn memory_details(
    p: &DataPaths,
    scope: &str,
    node_id: &str,
    revision: i64,
) -> Result<MemoryDetails, LkeError> {
    let c = open(&p.database())?;
    let mut statement = c.prepare(
        "SELECT n.node_type,r.verification,e.source_ref
         FROM nodes n
         JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id
         LEFT JOIN revision_evidence re ON re.scope_id=r.scope_id AND re.node_id=r.node_id AND re.revision=r.revision
         LEFT JOIN evidence e ON e.scope_id=re.scope_id AND e.id=re.evidence_id
         WHERE n.scope_id=?1 AND n.id=?2 AND r.revision=?3
         ORDER BY e.created_at,e.id LIMIT 21",
    )?;
    let rows = statement.query_map(rusqlite::params![scope, node_id, revision], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })?;
    let mut node_type = None;
    let mut verification = None;
    let mut sources = Vec::new();
    for row in rows {
        let (kind, verified, source) = row?;
        node_type.get_or_insert(kind);
        verification.get_or_insert(verified);
        if let Some(source) = source
            && safe_evidence_ref(&source)
            && !sources.contains(&source)
            && sources.len() < 20
        {
            sources.push(source);
        }
    }
    Ok(MemoryDetails {
        node_type: node_type
            .ok_or_else(|| LkeError::NotFound("memory revision not found".into()))?,
        verification: verification.unwrap_or_else(|| "observed".into()),
        sources,
    })
}

pub fn review(
    p: &DataPaths,
    scope: &str,
    id: &str,
    revision: i64,
    owner_token: &str,
) -> Result<Memory, LkeError> {
    review_inner(p, scope, id, revision, Some(owner_token))
}

pub fn review_after_dashboard_auth(
    p: &DataPaths,
    scope: &str,
    id: &str,
    revision: i64,
) -> Result<Memory, LkeError> {
    review_inner(p, scope, id, revision, None)
}

pub(crate) fn review_inner(
    p: &DataPaths,
    scope: &str,
    id: &str,
    revision: i64,
    owner_token: Option<&str>,
) -> Result<Memory, LkeError> {
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(owner_token) = owner_token {
        let stored: Option<String> = t
            .query_row(
                "SELECT value FROM metadata WHERE key='owner_token_sha256'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let supplied = sha(owner_token.as_bytes());
        if !stored
            .as_deref()
            .is_some_and(|value| constant_time_equal(value.as_bytes(), supplied.as_bytes()))
        {
            return Err(LkeError::Input("owner token is invalid".into()));
        }
    }
    let current: Option<(i64, String)> = t
        .query_row(
            "SELECT revision,state FROM node_revisions WHERE scope_id=?1 AND node_id=?2 AND is_current=1",
            rusqlite::params![scope, id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (current, state) =
        current.ok_or_else(|| LkeError::NotFound("memory not found in scope".into()))?;
    if current != revision {
        return Err(LkeError::Conflict(format!(
            "stale revision; current is {current}"
        )));
    }
    if state == "disputed" {
        return Err(LkeError::Conflict(
            "disputed memory requires an explicit conflict decision".into(),
        ));
    }
    if state == "archived" {
        return Err(LkeError::Conflict(
            "archived memory must be restored before review".into(),
        ));
    }
    let n = now()?;
    let evidence = Uuid::new_v4().to_string();
    t.execute(
        "INSERT INTO evidence VALUES(?1,?2,'owner-review',?3)",
        rusqlite::params![evidence, scope, n],
    )?;
    t.execute(
        "INSERT INTO revision_evidence VALUES(?1,?2,?3,?4)",
        rusqlite::params![scope, id, revision, evidence],
    )?;
    t.execute("UPDATE node_revisions SET verification='owner_confirmed',state='active' WHERE scope_id=?1 AND node_id=?2 AND revision=?3 AND is_current=1",rusqlite::params![scope,id,revision])?;
    audit(
        &t,
        scope,
        "memory.review",
        id,
        n,
        &serde_json::json!({"revision":revision}).to_string(),
    )?;
    let result=t.query_row(
        "SELECT n.id,n.scope_id,n.canonical_key,r.revision,r.title,r.content,r.state FROM nodes n JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id WHERE n.scope_id=?1 AND n.id=?2 AND r.is_current=1",
        rusqlite::params![scope,id],
        |r| Ok(Memory{id:r.get(0)?,scope:r.get(1)?,key:r.get(2)?,revision:r.get(3)?,title:r.get(4)?,content:r.get(5)?,state:r.get(6)?})
    )?;
    t.commit()?;
    Ok(result)
}
pub fn report_conflict(
    p: &DataPaths,
    agent_id: &str,
    input: ConflictWrite,
) -> Result<ConflictRecord, LkeError> {
    let ConflictWrite {
        scope_id,
        node_id,
        expected_revision,
        candidate_title,
        candidate_content,
        evidence_ref,
        idempotency_key,
    } = input;
    validate_session_actor_scope(agent_id, &scope_id)?;
    validate_idempotency_key(&idempotency_key)?;
    if node_id.trim().is_empty()
        || node_id.len() > 128
        || expected_revision < 1
        || candidate_title.trim().is_empty()
        || candidate_title.len() > 512
        || candidate_content.is_empty()
        || candidate_content.len() > 16_384
        || evidence_ref.trim().is_empty()
        || evidence_ref.len() > 1024
        || !safe_evidence_ref(&evidence_ref)
        || [
            &node_id,
            &candidate_title,
            &candidate_content,
            &evidence_ref,
        ]
        .iter()
        .any(|value| value.as_bytes().contains(&0) || sensitive(value))
    {
        return Err(LkeError::Input(
            "invalid or secret-like conflict candidate".into(),
        ));
    }
    let payload = serde_json::json!({
        "operation":"report_conflict",
        "scope_id":scope_id,
        "node_id":node_id,
        "expected_revision":expected_revision,
        "candidate_title":candidate_title,
        "candidate_content":candidate_content,
        "evidence_ref":evidence_ref
    });
    let payload_hash = sha(&serde_json::to_vec(&payload)?);
    let candidate_hash = sha(&serde_json::to_vec(&(
        &candidate_title,
        &candidate_content,
    ))?);
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_agent_grant_tx(&transaction, agent_id, &scope_id, true)?;
    if let Some(existing) = idempotency_replay::<ConflictRecord>(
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
    if plane.as_deref() != Some("project") {
        return Err(LkeError::Input(
            "conflicts are only supported in project scopes".into(),
        ));
    }
    let current = transaction
        .query_row(
            "SELECT n.id,n.scope_id,n.canonical_key,r.revision,r.title,r.content,r.state
             FROM nodes n JOIN node_revisions r
               ON r.scope_id=n.scope_id AND r.node_id=n.id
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
        )
        .optional()?
        .ok_or_else(|| LkeError::NotFound("memory not found in project scope".into()))?;
    if current.revision != expected_revision {
        return Err(LkeError::Conflict(format!(
            "stale conflict base; current revision is {}",
            current.revision
        )));
    }
    if current.state == "archived" || current.state == "superseded" {
        return Err(LkeError::Conflict(
            "archived memory cannot receive a conflict candidate".into(),
        ));
    }
    if current.title == candidate_title && current.content == candidate_content {
        return Err(LkeError::Input(
            "candidate duplicates the current assertion".into(),
        ));
    }
    check_quota(
        &transaction,
        &scope_id,
        candidate_title.len() + candidate_content.len() + evidence_ref.len() + 512,
        false,
    )?;
    let created_at = now()?;
    check_idempotency_quota(&transaction, &scope_id)?;
    let duplicate = transaction
        .query_row(
            "SELECT c.conflict_id,c.scope_id,c.node_id,c.base_revision,
                    c.candidate_title,c.candidate_content,e.source_ref,
                    c.reported_by,c.state,c.created_at
             FROM conflicts c JOIN evidence e
               ON e.scope_id=c.scope_id AND e.id=c.evidence_id
             WHERE c.scope_id=?1 AND c.node_id=?2 AND c.base_revision=?3
               AND c.candidate_sha256=?4 AND c.state='open'",
            rusqlite::params![&scope_id, &node_id, expected_revision, &candidate_hash],
            |row| {
                Ok(ConflictRecord {
                    id: row.get(0)?,
                    scope_id: row.get(1)?,
                    node_id: row.get(2)?,
                    base_revision: row.get(3)?,
                    candidate_title: row.get(4)?,
                    candidate_content: row.get(5)?,
                    evidence_ref: row.get(6)?,
                    reported_by: row.get(7)?,
                    state: row.get(8)?,
                    created_at: row.get(9)?,
                })
            },
        )
        .optional()?;
    if let Some(existing) = duplicate {
        idempotency_store(
            &transaction,
            &scope_id,
            agent_id,
            &idempotency_key,
            &payload_hash,
            &existing,
            created_at,
        )?;
        transaction.commit()?;
        return Ok(existing);
    }
    let evidence_id = Uuid::new_v4().to_string();
    transaction.execute(
        "INSERT INTO evidence(id,scope_id,source_ref,created_at) VALUES(?1,?2,?3,?4)",
        rusqlite::params![evidence_id, &scope_id, &evidence_ref, created_at],
    )?;
    let id = Uuid::new_v4().to_string();
    transaction.execute(
        "INSERT INTO conflicts(
            conflict_id,scope_id,node_id,base_revision,candidate_title,
            candidate_content,candidate_sha256,evidence_id,reported_by,state,
            resolution_revision,resolution_note,created_at,resolved_at
         ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'open',NULL,NULL,?10,NULL)",
        rusqlite::params![
            id,
            scope_id,
            node_id,
            expected_revision,
            candidate_title,
            candidate_content,
            candidate_hash,
            evidence_id,
            agent_id,
            created_at
        ],
    )?;
    transaction.execute(
        "UPDATE node_revisions SET state='disputed'
         WHERE scope_id=?1 AND node_id=?2 AND revision=?3 AND is_current=1",
        rusqlite::params![scope_id, node_id, expected_revision],
    )?;
    let record = ConflictRecord {
        id: id.clone(),
        scope_id: scope_id.clone(),
        node_id: node_id.clone(),
        base_revision: expected_revision,
        candidate_title: candidate_title.clone(),
        candidate_content: candidate_content.clone(),
        evidence_ref: evidence_ref.clone(),
        reported_by: agent_id.into(),
        state: "open".into(),
        created_at,
    };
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
        "conflict.report",
        &id,
        created_at,
        &serde_json::json!({"node_id":node_id,"base_revision":expected_revision}).to_string(),
    )?;
    transaction.commit()?;
    Ok(record)
}

pub fn list_conflicts(
    p: &DataPaths,
    scope_id: &str,
    limit: usize,
) -> Result<Vec<ConflictRecord>, LkeError> {
    if scope_id.trim().is_empty() || scope_id.len() > 128 || !(1..=50).contains(&limit) {
        return Err(LkeError::Input("conflict limit must be 1–50".into()));
    }
    let connection = open(&p.database())?;
    let mut statement = connection.prepare(
        "SELECT c.conflict_id,c.scope_id,c.node_id,c.base_revision,
                c.candidate_title,c.candidate_content,e.source_ref,
                c.reported_by,c.state,c.created_at
         FROM conflicts c JOIN evidence e
           ON e.scope_id=c.scope_id AND e.id=c.evidence_id
         WHERE c.scope_id=?1 AND c.state='open'
         ORDER BY c.created_at DESC,c.conflict_id LIMIT ?2",
    )?;
    let rows = statement.query_map(rusqlite::params![scope_id, limit as i64], |row| {
        Ok(ConflictRecord {
            id: row.get(0)?,
            scope_id: row.get(1)?,
            node_id: row.get(2)?,
            base_revision: row.get(3)?,
            candidate_title: row.get(4)?,
            candidate_content: row.get(5)?,
            evidence_ref: row.get(6)?,
            reported_by: row.get(7)?,
            state: row.get(8)?,
            created_at: row.get(9)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(LkeError::from)
}

pub fn resolve_conflict_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    conflict_id: &str,
    expected_revision: i64,
    decision: &str,
) -> Result<Memory, LkeError> {
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || conflict_id.trim().is_empty()
        || conflict_id.len() > 128
        || expected_revision < 1
        || !matches!(decision, "keep_current" | "accept_candidate")
    {
        return Err(LkeError::Input(
            "invalid conflict resolution request".into(),
        ));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let conflict = transaction
        .query_row(
            "SELECT node_id,base_revision,candidate_title,candidate_content,evidence_id
             FROM conflicts WHERE scope_id=?1 AND conflict_id=?2 AND state='open'",
            rusqlite::params![scope_id, conflict_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| LkeError::NotFound("open conflict not found".into()))?;
    let (node_id, base_revision, candidate_title, candidate_content, evidence_id) = conflict;
    let current = transaction
        .query_row(
            "SELECT n.canonical_key,n.node_type,r.revision,r.title,r.content,r.state
             FROM nodes n JOIN node_revisions r
               ON r.scope_id=n.scope_id AND r.node_id=n.id
             WHERE n.scope_id=?1 AND n.id=?2 AND r.is_current=1",
            rusqlite::params![scope_id, node_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| LkeError::NotFound("conflict node not found".into()))?;
    let (key, _kind, current_revision, current_title, current_content, current_state) = current;
    if current_revision != expected_revision || current_revision != base_revision {
        return Err(LkeError::Conflict(format!(
            "stale conflict; current revision is {current_revision}"
        )));
    }
    if current_state != "disputed" {
        return Err(LkeError::Conflict(
            "conflict node is no longer disputed".into(),
        ));
    }
    let at = now()?;
    let result = if decision == "accept_candidate" {
        check_quota(
            &transaction,
            scope_id,
            candidate_title.len() + candidate_content.len() + 1024,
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
                candidate_title,
                candidate_content,
                sha(candidate_content.as_bytes()),
                at
            ],
        )?;
        transaction.execute(
            "INSERT INTO revision_evidence(scope_id,node_id,revision,evidence_id)
             VALUES(?1,?2,?3,?4)",
            rusqlite::params![scope_id, node_id, new_revision, evidence_id],
        )?;
        transaction.execute(
            "UPDATE conflicts SET state='accepted',resolution_revision=?3,
                resolution_note='owner_accepted_candidate',resolved_at=?4
             WHERE scope_id=?1 AND conflict_id=?2 AND state='open'",
            rusqlite::params![scope_id, conflict_id, new_revision, at],
        )?;
        transaction.execute(
            "UPDATE conflicts SET state='dismissed',resolution_revision=?3,
                resolution_note='stale_after_candidate_acceptance',resolved_at=?4
             WHERE scope_id=?1 AND node_id=?2 AND conflict_id<>?5 AND state='open'",
            rusqlite::params![scope_id, node_id, new_revision, at, conflict_id],
        )?;
        Memory {
            id: node_id.clone(),
            scope: scope_id.into(),
            key,
            revision: new_revision,
            title: candidate_title,
            content: candidate_content,
            state: "active".into(),
        }
    } else {
        transaction.execute(
            "UPDATE conflicts SET state='kept_current',resolution_revision=?3,
                resolution_note='owner_kept_current',resolved_at=?4
             WHERE scope_id=?1 AND conflict_id=?2 AND state='open'",
            rusqlite::params![scope_id, conflict_id, current_revision, at],
        )?;
        let remaining: i64 = transaction.query_row(
            "SELECT count(*) FROM conflicts WHERE scope_id=?1 AND node_id=?2 AND state='open'",
            rusqlite::params![scope_id, node_id],
            |row| row.get(0),
        )?;
        if remaining == 0 {
            let owner_evidence = Uuid::new_v4().to_string();
            transaction.execute(
                "INSERT INTO evidence(id,scope_id,source_ref,created_at)
                 VALUES(?1,?2,'owner-conflict-review',?3)",
                rusqlite::params![owner_evidence, scope_id, at],
            )?;
            transaction.execute(
                "INSERT INTO revision_evidence(scope_id,node_id,revision,evidence_id)
                 VALUES(?1,?2,?3,?4)",
                rusqlite::params![scope_id, node_id, current_revision, owner_evidence],
            )?;
            transaction.execute(
                "UPDATE node_revisions SET verification='owner_confirmed',state='active'
                 WHERE scope_id=?1 AND node_id=?2 AND revision=?3 AND is_current=1",
                rusqlite::params![scope_id, node_id, current_revision],
            )?;
            Memory {
                id: node_id.clone(),
                scope: scope_id.into(),
                key,
                revision: current_revision,
                title: current_title,
                content: current_content,
                state: "active".into(),
            }
        } else {
            Memory {
                id: node_id.clone(),
                scope: scope_id.into(),
                key,
                revision: current_revision,
                title: current_title,
                content: current_content,
                state: "disputed".into(),
            }
        }
    };
    audit(
        &transaction,
        scope_id,
        "conflict.resolve",
        conflict_id,
        at,
        &serde_json::json!({
            "node_id":node_id,
            "decision":decision,
            "revision":result.revision,
            "remaining_open_conflicts":if decision=="accept_candidate" {0_i64} else {
                transaction.query_row(
                    "SELECT count(*) FROM conflicts WHERE scope_id=?1 AND node_id=?2 AND state='open'",
                    rusqlite::params![scope_id,result.id],
                    |row| row.get::<_,i64>(0)
                )?
            }
        }).to_string(),
    )?;
    transaction.commit()?;
    Ok(result)
}

pub fn relate(
    p: &DataPaths,
    scope: &str,
    source: &str,
    target: &str,
    relation: &str,
    source_ref: &str,
) -> Result<String, LkeError> {
    let key = sha(serde_json::to_vec(&(scope, source, target, relation, source_ref))?.as_slice());
    relate_as(
        p,
        "owner-cli",
        RelationWrite {
            scope: scope.into(),
            source: source.into(),
            target: target.into(),
            relation: relation.into(),
            source_ref: source_ref.into(),
            idempotency_key: key,
        },
    )
}

pub fn relate_as(p: &DataPaths, actor: &str, input: RelationWrite) -> Result<String, LkeError> {
    let RelationWrite {
        scope,
        source,
        target,
        relation,
        source_ref,
        idempotency_key,
    } = input;
    let (scope, source, target, relation, source_ref, idempotency_key) = (
        scope.as_str(),
        source.as_str(),
        target.as_str(),
        relation.as_str(),
        source_ref.as_str(),
        idempotency_key.as_str(),
    );
    const RELATIONS: &[&str] = &[
        "contains",
        "uses",
        "depends_on",
        "implements",
        "satisfies",
        "violates",
        "affects",
        "caused_by",
        "resolved_by",
        "verified_by",
        "relates_to",
        "documents",
        "supersedes",
        "contradicts",
        "derived_from",
    ];
    if actor.trim().is_empty()
        || actor.len() > 128
        || !RELATIONS.contains(&relation)
        || source_ref.trim().is_empty()
        || source_ref.len() > 1024
        || !safe_evidence_ref(source_ref)
        || sensitive(source_ref)
        || idempotency_key.is_empty()
        || idempotency_key.len() > 128
        || !idempotency_key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c))
    {
        return Err(LkeError::Input(
            "invalid relation or evidence reference".into(),
        ));
    }
    if source == target && relation != "relates_to" {
        return Err(LkeError::Input(
            "self-edge only allowed for relates_to".into(),
        ));
    }
    let (source, target) = if relation == "relates_to" && source > target {
        (target, source)
    } else {
        (source, target)
    };
    let hash = sha(&serde_json::to_vec(&(
        scope, source, target, relation, source_ref,
    ))?);
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let old: Option<(String, String)> = t
        .query_row(
            "SELECT hash,result_json FROM idempotency WHERE scope_id=?1 AND actor=?2 AND key=?3",
            rusqlite::params![scope, actor, idempotency_key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((old_hash, result)) = old {
        if old_hash != hash {
            return Err(LkeError::Conflict("idempotency key reused".into()));
        }
        return Ok(serde_json::from_str(&result)?);
    }
    check_idempotency_quota(&t, scope)?;
    check_quota(&t, scope, source_ref.len() + 512, false)?;
    let endpoints: i64 = t.query_row(
        "SELECT count(*) FROM nodes WHERE scope_id=?1 AND id IN(?2,?3)",
        rusqlite::params![scope, source, target],
        |r| r.get(0),
    )?;
    let expected_endpoints = if source == target { 1 } else { 2 };
    if endpoints != expected_endpoints {
        return Err(LkeError::NotFound(
            "edge endpoint missing from scope".into(),
        ));
    }
    let n = now()?;
    let existing: Option<String> = t
        .query_row(
            "SELECT id FROM edges WHERE scope_id=?1 AND source_id=?2 AND target_id=?3 AND relation=?4",
            rusqlite::params![scope, source, target, relation],
            |r| r.get(0),
        )
        .optional()?;
    let edge_id = if let Some(edge_id) = existing {
        let evidence_exists: i64 = t.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM edge_evidence ee
                JOIN evidence e ON e.scope_id=ee.scope_id AND e.id=ee.evidence_id
                WHERE ee.scope_id=?1 AND ee.edge_id=?2 AND e.source_ref=?3
            )",
            rusqlite::params![scope, edge_id, source_ref],
            |r| r.get(0),
        )?;
        if evidence_exists == 0 {
            let evidence_id = Uuid::new_v4().to_string();
            t.execute(
                "INSERT INTO evidence VALUES(?1,?2,?3,?4)",
                rusqlite::params![evidence_id, scope, source_ref, n],
            )?;
            t.execute(
                "INSERT INTO edge_evidence VALUES(?1,?2,?3)",
                rusqlite::params![scope, edge_id, evidence_id],
            )?;
            audit(
                &t,
                scope,
                "edge.evidence",
                &edge_id,
                n,
                &serde_json::json!({"actor":actor}).to_string(),
            )?;
        }
        edge_id
    } else {
        let edge_id = Uuid::new_v4().to_string();
        let evidence_id = Uuid::new_v4().to_string();
        t.execute(
            "INSERT INTO edges VALUES(?1,?2,?3,?4,?5,?6)",
            rusqlite::params![edge_id, scope, source, target, relation, n],
        )?;
        t.execute(
            "INSERT INTO evidence VALUES(?1,?2,?3,?4)",
            rusqlite::params![evidence_id, scope, source_ref, n],
        )?;
        t.execute(
            "INSERT INTO edge_evidence VALUES(?1,?2,?3)",
            rusqlite::params![scope, edge_id, evidence_id],
        )?;
        audit(
            &t,
            scope,
            "edge.create",
            &edge_id,
            n,
            &serde_json::json!({"relation":relation,"actor":actor}).to_string(),
        )?;
        edge_id
    };
    t.execute(
        "INSERT INTO idempotency VALUES(?1,?2,?3,?4,?5,?6)",
        rusqlite::params![
            scope,
            actor,
            idempotency_key,
            hash,
            serde_json::to_string(&edge_id)?,
            n
        ],
    )?;
    t.commit()?;
    Ok(edge_id)
}
