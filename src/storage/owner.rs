//! Owner-dashboard operations. Callers must have authenticated the owner (session and CSRF).

use super::db::{audit, check_quota, now, open, safe_evidence_ref, sensitive, sha};
use super::master::project_skill_evaluation;
use super::memory::{get, memory_details};
use super::ops::backup;
use super::retrieval::upsert_embedding_for_memory;
use super::types::*;
use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior};
use serde::Serialize;
use uuid::Uuid;

const MAX_MANUAL_BACKUPS: usize = 100;

#[derive(Debug, Clone, Serialize)]
pub struct OwnerMemoryItem {
    pub id: String,
    pub key: String,
    pub kind: String,
    pub revision: i64,
    pub title: String,
    pub excerpt: String,
    pub state: String,
    pub pinned: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct OwnerMemoryPage {
    pub memories: Vec<OwnerMemoryItem>,
    pub total: i64,
    pub next_offset: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeRelation {
    pub edge_id: String,
    pub relation: String,
    pub direction: String,
    pub node_id: String,
    pub title: String,
    pub state: String,
    pub evidence_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeRelations {
    pub items: Vec<NodeRelation>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentGrantSummary {
    pub scope_id: String,
    pub plane: String,
    pub project_name: Option<String>,
    pub can_read: bool,
    pub can_write: bool,
}

/// Never carries the credential or its hash.
#[derive(Debug, Clone, Serialize)]
pub struct AgentSummary {
    pub agent_id: String,
    pub name: String,
    pub created_at: i64,
    pub revoked_at: Option<i64>,
    pub last_session_at: Option<i64>,
    pub recorded_writes: i64,
    pub last_write_at: Option<i64>,
    pub grants: Vec<AgentGrantSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentList {
    pub agents: Vec<AgentSummary>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupFile {
    pub name: String,
    pub bytes: u64,
    pub modified_at: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupList {
    pub backups: Vec<BackupFile>,
    pub total: usize,
}

fn valid_id(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 128
}

/// Substring match with LIKE wildcards in the owner's text treated literally.
fn like_pattern(query: &str) -> String {
    if query.is_empty() {
        return String::new();
    }
    let escaped = query
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

pub fn owner_list_memories(
    p: &DataPaths,
    scope_id: &str,
    query: &str,
    state: &str,
    offset: usize,
    limit: usize,
) -> Result<OwnerMemoryPage, LkeError> {
    let query = query.trim();
    if !valid_id(scope_id)
        || query.len() > 200
        || query.contains('\0')
        || !matches!(state, "" | "active" | "draft" | "disputed" | "archived")
        || offset > 1_000_000
        || !(1..=50).contains(&limit)
    {
        return Err(LkeError::Input("invalid memory list request".into()));
    }
    let pattern = like_pattern(query);
    let connection = open(&p.database())?;
    let total: i64 = connection.query_row(
        r"SELECT count(*) FROM nodes n
          JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
          JOIN scopes s ON s.id=n.scope_id AND s.plane<>'master'
          WHERE n.scope_id=?1 AND r.state IN('active','draft','disputed','archived')
            AND (?2='' OR r.state=?2)
            AND (?3='' OR r.title LIKE ?3 ESCAPE '\' OR n.canonical_key LIKE ?3 ESCAPE '\'
                 OR r.content LIKE ?3 ESCAPE '\')",
        rusqlite::params![scope_id, state, pattern],
        |row| row.get(0),
    )?;
    let mut statement = connection.prepare(
        r"SELECT n.id,n.canonical_key,n.node_type,r.revision,r.title,substr(r.content,1,160),
                 r.state,
                 EXISTS(SELECT 1 FROM memory_pins m WHERE m.scope_id=n.scope_id AND m.node_id=n.id),
                 r.created_at
          FROM nodes n
          JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
          JOIN scopes s ON s.id=n.scope_id AND s.plane<>'master'
          WHERE n.scope_id=?1 AND r.state IN('active','draft','disputed','archived')
            AND (?2='' OR r.state=?2)
            AND (?3='' OR r.title LIKE ?3 ESCAPE '\' OR n.canonical_key LIKE ?3 ESCAPE '\'
                 OR r.content LIKE ?3 ESCAPE '\')
          ORDER BY r.created_at DESC,n.canonical_key COLLATE NOCASE,n.id
          LIMIT ?4 OFFSET ?5",
    )?;
    let memories = statement
        .query_map(
            rusqlite::params![scope_id, state, pattern, limit as i64, offset as i64],
            |row| {
                Ok(OwnerMemoryItem {
                    id: row.get(0)?,
                    key: row.get(1)?,
                    kind: row.get(2)?,
                    revision: row.get(3)?,
                    title: row.get(4)?,
                    excerpt: row.get(5)?,
                    state: row.get(6)?,
                    pinned: row.get::<_, i64>(7)? == 1,
                    updated_at: row.get(8)?,
                })
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let end = offset.saturating_add(memories.len());
    let next_offset = ((end as i64) < total && !memories.is_empty()).then_some(end);
    Ok(OwnerMemoryPage {
        memories,
        total,
        next_offset,
    })
}

const MAX_DRAFT_PAGE: usize = 10;

#[derive(Debug, Clone, Serialize)]
pub struct PreviousRevision {
    pub revision: i64,
    pub title: String,
    pub content: String,
    pub verification: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DraftItem {
    pub id: String,
    pub kind: String,
    pub revision: i64,
    pub title: String,
    pub content: String,
    pub verification: String,
    pub created_at: i64,
    pub pinned: bool,
    pub sources: Vec<String>,
    /// Present when the draft replaced earlier text of the same memory.
    pub previous: Option<PreviousRevision>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DraftPage {
    pub drafts: Vec<DraftItem>,
    pub total: i64,
    pub next_offset: Option<usize>,
}

/// Drafts of one scope with everything needed to judge them, oldest first.
pub fn owner_list_drafts(
    p: &DataPaths,
    scope_id: &str,
    offset: usize,
    limit: usize,
) -> Result<DraftPage, LkeError> {
    if !valid_id(scope_id) || offset > 1_000_000 || !(1..=MAX_DRAFT_PAGE).contains(&limit) {
        return Err(LkeError::Input("invalid draft list request".into()));
    }
    let connection = open(&p.database())?;
    let total: i64 = connection.query_row(
        "SELECT count(*) FROM node_revisions r
         JOIN scopes s ON s.id=r.scope_id AND s.plane<>'master'
         WHERE r.scope_id=?1 AND r.is_current=1 AND r.state='draft'",
        [scope_id],
        |row| row.get(0),
    )?;
    let mut statement = connection.prepare(
        "SELECT n.id,n.node_type,r.revision,r.title,r.content,r.verification,r.created_at,
                EXISTS(SELECT 1 FROM memory_pins m WHERE m.scope_id=n.scope_id AND m.node_id=n.id)
         FROM nodes n
         JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
         JOIN scopes s ON s.id=n.scope_id AND s.plane<>'master'
         WHERE n.scope_id=?1 AND r.state='draft'
         ORDER BY r.created_at,n.id
         LIMIT ?2 OFFSET ?3",
    )?;
    let mut drafts = statement
        .query_map(
            rusqlite::params![scope_id, limit as i64, offset as i64],
            |row| {
                Ok(DraftItem {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    revision: row.get(2)?,
                    title: row.get(3)?,
                    content: row.get(4)?,
                    verification: row.get(5)?,
                    created_at: row.get(6)?,
                    pinned: row.get::<_, i64>(7)? == 1,
                    sources: Vec::new(),
                    previous: None,
                })
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let mut earlier = connection.prepare(
        "SELECT revision,title,content,verification FROM node_revisions
         WHERE scope_id=?1 AND node_id=?2 AND revision<?3
         ORDER BY revision DESC LIMIT 1",
    )?;
    for draft in &mut drafts {
        draft.sources = memory_details(p, scope_id, &draft.id, draft.revision)?.sources;
        draft.previous = earlier
            .query_row(
                rusqlite::params![scope_id, draft.id, draft.revision],
                |row| {
                    Ok(PreviousRevision {
                        revision: row.get(0)?,
                        title: row.get(1)?,
                        content: row.get(2)?,
                        verification: row.get(3)?,
                    })
                },
            )
            .optional()?;
    }
    let end = offset.saturating_add(drafts.len());
    let next_offset = ((end as i64) < total && !drafts.is_empty()).then_some(end);
    Ok(DraftPage {
        drafts,
        total,
        next_offset,
    })
}

pub fn owner_node_relations(
    p: &DataPaths,
    scope_id: &str,
    node_id: &str,
    limit: usize,
) -> Result<NodeRelations, LkeError> {
    if !valid_id(scope_id) || !valid_id(node_id) || !(1..=50).contains(&limit) {
        return Err(LkeError::Input("invalid relation request".into()));
    }
    let connection = open(&p.database())?;
    let mut statement = connection.prepare(
        "SELECT e.id,e.relation,
                CASE WHEN e.source_id=?2 THEN 'outgoing' ELSE 'incoming' END,
                n.id,r.title,r.state,
                (SELECT count(*) FROM edge_evidence ee
                  WHERE ee.scope_id=e.scope_id AND ee.edge_id=e.id)
         FROM edges e
         JOIN nodes n ON n.scope_id=e.scope_id
           AND n.id=CASE WHEN e.source_id=?2 THEN e.target_id ELSE e.source_id END
         JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
         WHERE e.scope_id=?1 AND (e.source_id=?2 OR e.target_id=?2)
         ORDER BY e.relation,r.title,e.id
         LIMIT ?3",
    )?;
    let mut items = statement
        .query_map(
            rusqlite::params![scope_id, node_id, limit as i64 + 1],
            |row| {
                Ok(NodeRelation {
                    edge_id: row.get(0)?,
                    relation: row.get(1)?,
                    direction: row.get(2)?,
                    node_id: row.get(3)?,
                    title: row.get(4)?,
                    state: row.get(5)?,
                    evidence_count: row.get(6)?,
                })
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let truncated = items.len() > limit;
    items.truncate(limit);
    Ok(NodeRelations { items, truncated })
}

/// Current revision of a non-Master node, refused when `expected_revision` is stale.
fn current_for_owner(
    t: &Transaction<'_>,
    scope_id: &str,
    node_id: &str,
    expected_revision: i64,
) -> Result<Memory, LkeError> {
    let current = t
        .query_row(
            "SELECT n.id,n.scope_id,n.canonical_key,r.revision,r.title,r.content,r.state
             FROM nodes n
             JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
             JOIN scopes s ON s.id=n.scope_id AND s.plane<>'master'
             WHERE n.scope_id=?1 AND n.id=?2",
            rusqlite::params![scope_id, node_id],
            |r| {
                Ok(Memory {
                    id: r.get(0)?,
                    scope: r.get(1)?,
                    key: r.get(2)?,
                    revision: r.get(3)?,
                    title: r.get(4)?,
                    content: r.get(5)?,
                    state: r.get(6)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| LkeError::NotFound("memory not found in scope".into()))?;
    if current.revision != expected_revision {
        return Err(LkeError::Conflict("stale revision".into()));
    }
    Ok(current)
}

/// Writes an owner-authored revision. Earlier revisions and their evidence are kept.
pub fn correct_memory_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    node_id: &str,
    expected_revision: i64,
    title: &str,
    content: &str,
    source_ref: Option<&str>,
) -> Result<Memory, LkeError> {
    let source_ref = source_ref.map(str::trim).filter(|value| !value.is_empty());
    if !valid_id(scope_id)
        || !valid_id(node_id)
        || title.trim().is_empty()
        || title.len() > 512
        || content.is_empty()
        || content.len() > 16384
        || title.contains('\0')
        || content.contains('\0')
        || source_ref.is_some_and(|value| {
            value.len() > 1024 || value.contains('\0') || !safe_evidence_ref(value)
        })
    {
        return Err(LkeError::Input("invalid correction request".into()));
    }
    if sensitive(title) || sensitive(content) || source_ref.is_some_and(sensitive) {
        return Err(LkeError::Input("secret-like content rejected".into()));
    }
    let mut connection = open(&p.database())?;
    let t = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current = current_for_owner(&t, scope_id, node_id, expected_revision)?;
    if !matches!(current.state.as_str(), "active" | "draft") {
        return Err(LkeError::Conflict(
            "only active or draft memory can be corrected".into(),
        ));
    }
    if current.title == title && current.content == content {
        return Err(LkeError::Input("correction changes nothing".into()));
    }
    check_quota(
        &t,
        scope_id,
        title.len() + content.len() + source_ref.map_or(0, str::len) + 1024,
        false,
    )?;
    let revision = current
        .revision
        .checked_add(1)
        .ok_or_else(|| LkeError::Quota("memory revision limit reached".into()))?;
    let at = now()?;
    t.execute(
        "UPDATE node_revisions SET is_current=0,state='superseded'
         WHERE scope_id=?1 AND node_id=?2 AND is_current=1",
        rusqlite::params![scope_id, node_id],
    )?;
    t.execute(
        "INSERT INTO node_revisions(
            scope_id,node_id,revision,title,content,content_sha256,
            verification,state,created_at,is_current
         ) VALUES(?1,?2,?3,?4,?5,?6,'owner_confirmed','active',?7,1)",
        rusqlite::params![
            scope_id,
            node_id,
            revision,
            title,
            content,
            sha(content.as_bytes()),
            at
        ],
    )?;
    for reference in std::iter::once("owner-correction").chain(source_ref) {
        let evidence = Uuid::new_v4().to_string();
        t.execute(
            "INSERT INTO evidence(id,scope_id,source_ref,created_at) VALUES(?1,?2,?3,?4)",
            rusqlite::params![evidence, scope_id, reference, at],
        )?;
        t.execute(
            "INSERT INTO revision_evidence(scope_id,node_id,revision,evidence_id)
             VALUES(?1,?2,?3,?4)",
            rusqlite::params![scope_id, node_id, revision, evidence],
        )?;
    }
    audit(
        &t,
        scope_id,
        "memory.correct",
        node_id,
        at,
        &serde_json::json!({"revision":revision}).to_string(),
    )?;
    let memory = Memory {
        id: current.id,
        scope: current.scope,
        key: current.key,
        revision,
        title: title.into(),
        content: content.into(),
        state: "active".into(),
    };
    // Best-effort local index update; failures must not block the durable write.
    let _ = upsert_embedding_for_memory(&t, p, &memory);
    t.commit()?;
    Ok(memory)
}

const OWNER_KINDS: &[&str] = &[
    "fact",
    "decision",
    "requirement",
    "preference",
    "concept",
    "issue",
    "solution",
    "task",
];

/// A memory the owner writes by hand. It starts active and owner-confirmed. A title already
/// used by a current memory in the scope is refused, so a repeated submit cannot duplicate it.
pub fn create_memory_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    kind: &str,
    title: &str,
    content: &str,
    source_ref: Option<&str>,
) -> Result<Memory, LkeError> {
    let title = title.trim();
    let source_ref = source_ref.map(str::trim).filter(|value| !value.is_empty());
    if !valid_id(scope_id)
        || scope_id == "master"
        || !OWNER_KINDS.contains(&kind)
        || title.is_empty()
        || title.len() > 512
        || title.chars().any(char::is_control)
        || content.trim().is_empty()
        || content.len() > 16384
        || content.contains('\0')
        || source_ref.is_some_and(|value| {
            value.len() > 1024 || value.contains('\0') || !safe_evidence_ref(value)
        })
    {
        return Err(LkeError::Input("invalid memory".into()));
    }
    if sensitive(title) || sensitive(content) || source_ref.is_some_and(sensitive) {
        return Err(LkeError::Input("secret-like content rejected".into()));
    }
    let mut connection = open(&p.database())?;
    let t = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let known: i64 = t.query_row(
        "SELECT EXISTS(SELECT 1 FROM scopes WHERE id=?1 AND plane<>'master')",
        [scope_id],
        |r| r.get(0),
    )?;
    if known != 1 {
        return Err(LkeError::NotFound("scope not found".into()));
    }
    let taken: i64 = t.query_row(
        "SELECT EXISTS(SELECT 1 FROM node_revisions
         WHERE scope_id=?1 AND is_current=1 AND lower(title)=lower(?2))",
        rusqlite::params![scope_id, title],
        |r| r.get(0),
    )?;
    if taken == 1 {
        return Err(LkeError::Conflict(
            "a memory with this title already exists".into(),
        ));
    }
    check_quota(
        &t,
        scope_id,
        title.len() + content.len() + source_ref.map_or(0, str::len) + 1024,
        true,
    )?;
    let id = Uuid::new_v4().to_string();
    let key = format!("owner:{id}");
    let at = now()?;
    t.execute(
        "INSERT INTO nodes VALUES(?1,?2,?3,?4,?5)",
        rusqlite::params![id, scope_id, key, kind, at],
    )?;
    t.execute(
        "INSERT INTO node_revisions(
            scope_id,node_id,revision,title,content,content_sha256,
            verification,state,created_at,is_current
         ) VALUES(?1,?2,1,?3,?4,?5,'owner_confirmed','active',?6,1)",
        rusqlite::params![scope_id, id, title, content, sha(content.as_bytes()), at],
    )?;
    for reference in std::iter::once("owner-entry").chain(source_ref) {
        let evidence = Uuid::new_v4().to_string();
        t.execute(
            "INSERT INTO evidence(id,scope_id,source_ref,created_at) VALUES(?1,?2,?3,?4)",
            rusqlite::params![evidence, scope_id, reference, at],
        )?;
        t.execute(
            "INSERT INTO revision_evidence(scope_id,node_id,revision,evidence_id)
             VALUES(?1,?2,1,?3)",
            rusqlite::params![scope_id, id, evidence],
        )?;
    }
    audit(
        &t,
        scope_id,
        "memory.owner_create",
        &id,
        at,
        &serde_json::json!({"revision":1}).to_string(),
    )?;
    let memory = Memory {
        id,
        scope: scope_id.into(),
        key,
        revision: 1,
        title: title.into(),
        content: content.into(),
        state: "active".into(),
    };
    // Best-effort local index update; failures must not block the durable write.
    let _ = upsert_embedding_for_memory(&t, p, &memory);
    t.commit()?;
    Ok(memory)
}

/// Hides a memory from search and routing without deleting any revision or evidence.
pub fn archive_memory_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    node_id: &str,
    expected_revision: i64,
    reason: &str,
) -> Result<(), LkeError> {
    let reason = reason.trim();
    if !valid_id(scope_id)
        || !valid_id(node_id)
        || reason.is_empty()
        || reason.len() > 512
        || reason.chars().any(char::is_control)
        || sensitive(reason)
    {
        return Err(LkeError::Input("invalid archive request".into()));
    }
    let mut connection = open(&p.database())?;
    let t = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current = current_for_owner(&t, scope_id, node_id, expected_revision)?;
    if !matches!(current.state.as_str(), "active" | "draft") {
        return Err(LkeError::Conflict(
            "only active or draft memory can be archived".into(),
        ));
    }
    let blocked: i64 = t.query_row(
        "SELECT
            EXISTS(SELECT 1 FROM memory_pins WHERE scope_id=?1 AND node_id=?2)
            OR EXISTS(SELECT 1 FROM semantic_reviews WHERE scope_id=?1 AND state='open'
                      AND (left_node_id=?2 OR right_node_id=?2))
            OR EXISTS(SELECT 1 FROM compaction_plans WHERE scope_id=?1 AND node_id=?2
                      AND state='proposed' AND expires_at>unixepoch())",
        rusqlite::params![scope_id, node_id],
        |row| row.get(0),
    )?;
    if blocked != 0 {
        return Err(LkeError::Conflict(
            "unpin and close pending reviews before archiving".into(),
        ));
    }
    let at = now()?;
    t.execute(
        "UPDATE node_revisions SET state='archived'
         WHERE scope_id=?1 AND node_id=?2 AND revision=?3 AND is_current=1",
        rusqlite::params![scope_id, node_id, expected_revision],
    )?;
    audit(
        &t,
        scope_id,
        "memory.archive",
        node_id,
        at,
        &serde_json::json!({"revision":expected_revision,"reason":reason}).to_string(),
    )?;
    t.commit()?;
    Ok(())
}

/// Returns an archived memory to draft so the owner confirms it again.
pub fn restore_memory_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    node_id: &str,
    expected_revision: i64,
) -> Result<(), LkeError> {
    if !valid_id(scope_id) || !valid_id(node_id) {
        return Err(LkeError::Input("invalid restore request".into()));
    }
    let mut connection = open(&p.database())?;
    let t = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current = current_for_owner(&t, scope_id, node_id, expected_revision)?;
    if current.state != "archived" {
        return Err(LkeError::Conflict("memory is not archived".into()));
    }
    let at = now()?;
    t.execute(
        "UPDATE node_revisions SET state='draft'
         WHERE scope_id=?1 AND node_id=?2 AND revision=?3 AND is_current=1",
        rusqlite::params![scope_id, node_id, expected_revision],
    )?;
    audit(
        &t,
        scope_id,
        "memory.restore",
        node_id,
        at,
        &serde_json::json!({"revision":expected_revision}).to_string(),
    )?;
    let memory = Memory {
        state: "draft".into(),
        ..current
    };
    let _ = upsert_embedding_for_memory(&t, p, &memory);
    t.commit()?;
    Ok(())
}

pub fn owner_list_agents(p: &DataPaths, limit: usize) -> Result<AgentList, LkeError> {
    if !(1..=200).contains(&limit) {
        return Err(LkeError::Input("agent limit must be 1–200".into()));
    }
    let connection = open(&p.database())?;
    let mut statement = connection.prepare(
        "SELECT a.agent_id,a.name,a.created_at,a.revoked_at,
                (SELECT max(updated_at) FROM sessions s WHERE s.agent_id=a.agent_id),
                (SELECT count(*) FROM audit_events e WHERE e.action='memory.write'
                   AND json_extract(e.metadata_json,'$.actor')=a.agent_id),
                (SELECT max(created_at) FROM audit_events e WHERE e.action='memory.write'
                   AND json_extract(e.metadata_json,'$.actor')=a.agent_id)
         FROM agents a
         ORDER BY a.revoked_at IS NOT NULL,a.created_at DESC,a.agent_id
         LIMIT ?1",
    )?;
    let mut agents = statement
        .query_map([limit as i64 + 1], |row| {
            Ok(AgentSummary {
                agent_id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
                revoked_at: row.get(3)?,
                last_session_at: row.get(4)?,
                recorded_writes: row.get(5)?,
                last_write_at: row.get(6)?,
                grants: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let truncated = agents.len() > limit;
    agents.truncate(limit);
    let mut grants = connection.prepare(
        "SELECT g.scope_id,s.plane,p.name,g.can_read,g.can_write
         FROM agent_grants g
         JOIN scopes s ON s.id=g.scope_id
         LEFT JOIN projects p ON p.scope_id=g.scope_id
         WHERE g.agent_id=?1
         ORDER BY s.plane,p.name,g.scope_id
         LIMIT 50",
    )?;
    for agent in &mut agents {
        agent.grants = grants
            .query_map([&agent.agent_id], |row| {
                Ok(AgentGrantSummary {
                    scope_id: row.get(0)?,
                    plane: row.get(1)?,
                    project_name: row.get(2)?,
                    can_read: row.get::<_, i64>(3)? == 1,
                    can_write: row.get::<_, i64>(4)? == 1,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
    }
    Ok(AgentList { agents, truncated })
}

fn backup_files(p: &DataPaths) -> Result<Vec<BackupFile>, LkeError> {
    let mut files = Vec::new();
    let entries = match std::fs::read_dir(&p.backups) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(files),
        Err(error) => return Err(LkeError::Io(error)),
    };
    for entry in entries {
        let entry = entry.map_err(LkeError::Io)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        // `DirEntry::metadata` does not follow symlinks.
        let metadata = entry.metadata().map_err(LkeError::Io)?;
        if !metadata.is_file() || !name.ends_with(".sqlite3") {
            continue;
        }
        let modified_at = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |age| age.as_secs());
        files.push(BackupFile {
            name,
            bytes: metadata.len(),
            modified_at,
        });
    }
    files.sort_by(|a, b| {
        b.modified_at
            .cmp(&a.modified_at)
            .then_with(|| b.name.cmp(&a.name))
    });
    Ok(files)
}

pub fn owner_list_backups(p: &DataPaths) -> Result<BackupList, LkeError> {
    let mut backups = backup_files(p)?;
    let total = backups.len();
    backups.truncate(50);
    Ok(BackupList { backups, total })
}

/// Creates a verified full-database backup in the managed folder. Returns the file name only.
pub fn backup_after_dashboard_auth(p: &DataPaths) -> Result<String, LkeError> {
    if backup_files(p)?.len() >= MAX_MANUAL_BACKUPS {
        return Err(LkeError::Quota(
            "backup folder is full; remove old backups first".into(),
        ));
    }
    let path = backup(p, None)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| LkeError::Integrity("backup has no file name".into()))?;
    let mut connection = open(&p.database())?;
    let t = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    audit(&t, "personal", "backup.create", &name, now()?, "{}")?;
    t.commit()?;
    Ok(name)
}

const CHAT_MEMORIES: usize = 12;
const CHAT_MEMORY_BYTES: usize = 4000;
const CHAT_CONTEXT_BYTES: usize = 24_000;

#[derive(Debug, Clone, Serialize)]
pub struct ChatMemory {
    pub node_id: String,
    pub revision: i64,
    pub state: String,
    pub title: String,
    pub content: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatSkill {
    pub skill_id: String,
    pub version: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatContext {
    pub scope_id: String,
    pub total_memories: i64,
    pub memories: Vec<ChatMemory>,
    pub skills: Vec<ChatSkill>,
}

fn truncate_bytes(value: &str, max: usize) -> (String, bool) {
    if value.len() <= max {
        return (value.to_string(), false);
    }
    let mut end = max;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    (value[..end].to_string(), true)
}

/// Bounded excerpt of one scope for an owner chat: memories matching words in the latest message,
/// then the most recent ones. Archived memory is never included.
pub fn owner_chat_context(
    p: &DataPaths,
    scope_id: &str,
    owner_texts: &[&str],
) -> Result<ChatContext, LkeError> {
    if owner_texts.iter().any(|text| sensitive(text)) {
        return Err(LkeError::Input("secret-like content rejected".into()));
    }
    let recent = owner_list_memories(p, scope_id, "", "", 0, 20)?;
    let message = owner_texts.first().copied().unwrap_or_default();
    let mut words = message
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.len() >= 4 && word.len() <= 64)
        .collect::<Vec<_>>();
    words.dedup();
    words.truncate(8);
    let mut ids = Vec::<String>::new();
    for word in words {
        for item in owner_list_memories(p, scope_id, word, "", 0, 4)?.memories {
            if item.state != "archived" && !ids.contains(&item.id) {
                ids.push(item.id);
            }
        }
    }
    for item in &recent.memories {
        if item.state != "archived" && !ids.contains(&item.id) {
            ids.push(item.id.clone());
        }
    }
    let mut memories = Vec::new();
    let mut used = 0;
    for id in ids {
        if memories.len() >= CHAT_MEMORIES || used >= CHAT_CONTEXT_BYTES {
            break;
        }
        let memory = get(p, scope_id, &id)?;
        if memory.state == "archived" || sensitive(&memory.content) {
            continue;
        }
        let budget = CHAT_MEMORY_BYTES.min(CHAT_CONTEXT_BYTES - used);
        let (content, truncated) = truncate_bytes(&memory.content, budget);
        used += content.len();
        memories.push(ChatMemory {
            node_id: memory.id,
            revision: memory.revision,
            state: memory.state,
            title: memory.title,
            content,
            truncated,
        });
    }
    let connection = open(&p.database())?;
    let is_project: i64 = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE scope_id=?1)",
        [scope_id],
        |row| row.get(0),
    )?;
    let mut skills = Vec::new();
    if is_project == 1 {
        let evaluation = project_skill_evaluation(p, scope_id, 50)?;
        for skill in evaluation["available_skills"]
            .as_array()
            .into_iter()
            .flatten()
            .take(50)
        {
            if let (Some(skill_id), Some(version), Some(title)) = (
                skill["skill_id"].as_str(),
                skill["version"].as_str(),
                skill["title"].as_str(),
            ) {
                skills.push(ChatSkill {
                    skill_id: skill_id.into(),
                    version: version.into(),
                    title: title.into(),
                });
            }
        }
    }
    Ok(ChatContext {
        scope_id: scope_id.into(),
        total_memories: recent.total,
        memories,
        skills,
    })
}

/// Records that an excerpt was handed to an external agent. No message or content is stored.
pub fn owner_record_chat(
    p: &DataPaths,
    scope_id: &str,
    provider: &str,
    memories: usize,
) -> Result<(), LkeError> {
    let mut connection = open(&p.database())?;
    let t = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    audit(
        &t,
        scope_id,
        "chat.request",
        provider,
        now()?,
        &serde_json::json!({"memories_sent":memories}).to_string(),
    )?;
    t.commit()?;
    Ok(())
}
