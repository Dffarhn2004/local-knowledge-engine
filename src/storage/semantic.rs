//! Owner-reviewed semantic / similarity candidate decisions.
//! Heuristic candidates stay read-only until the owner opens a review object.

use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{OptionalExtension, TransactionBehavior};
use uuid::Uuid;

use super::db::{audit, now, open, safe_evidence_ref, sensitive, sha};
use super::graph::{similarity_tokens, text_excerpt};
use super::memory::{relate_as, write_as};
use super::ops::backup;
use super::types::Write;

const MAX_OPEN_REVIEWS: i64 = 50;
const MAX_DECISION_NOTE: usize = 2000;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SemanticReviewRecord {
    pub id: String,
    pub scope_id: String,
    pub left_node_id: String,
    pub right_node_id: String,
    pub left_revision: i64,
    pub right_revision: i64,
    pub candidate_basis: String,
    pub score_percent: i64,
    pub shared_tokens: Vec<String>,
    pub stale_state_hash: String,
    pub state: String,
    pub decision_note: Option<String>,
    pub evidence_ref: Option<String>,
    pub merged_node_id: Option<String>,
    pub created_at: i64,
    pub resolved_at: Option<i64>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticReviewOpenRequest {
    pub scope_id: String,
    pub left_node_id: String,
    pub right_node_id: String,
    pub score_percent: u8,
    pub basis: String,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticReviewResolveRequest {
    pub scope_id: String,
    pub expected_hash: String,
    pub decision: String,
    pub decision_note: String,
    pub evidence_ref: Option<String>,
    pub merged_title: Option<String>,
    pub merged_content: Option<String>,
    pub merged_key: Option<String>,
}

pub(crate) fn pair_order(left: &str, right: &str) -> (String, String) {
    if left <= right {
        (left.to_string(), right.to_string())
    } else {
        (right.to_string(), left.to_string())
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn semantic_stale_hash(
    scope_id: &str,
    left_id: &str,
    left_revision: i64,
    left_sha: &str,
    right_id: &str,
    right_revision: i64,
    right_sha: &str,
    left_pinned: bool,
    right_pinned: bool,
) -> Result<String, LkeError> {
    Ok(sha(&serde_json::to_vec(&(
        scope_id,
        left_id,
        left_revision,
        left_sha,
        right_id,
        right_revision,
        right_sha,
        left_pinned,
        right_pinned,
    ))?))
}

type CurrentPairSnapshot = (
    i64,
    String,
    String,
    String,
    bool,
    i64,
    String,
    String,
    String,
    bool,
);

fn load_current_pair(
    connection: &rusqlite::Connection,
    scope_id: &str,
    left_node_id: &str,
    right_node_id: &str,
) -> Result<CurrentPairSnapshot, LkeError> {
    let left: Option<(i64, String, String, String, i64)> = connection
        .query_row(
            "SELECT r.revision,r.title,r.content,r.content_sha256,
                    EXISTS(SELECT 1 FROM memory_pins p WHERE p.scope_id=r.scope_id AND p.node_id=r.node_id)
             FROM node_revisions r
             WHERE r.scope_id=?1 AND r.node_id=?2 AND r.is_current=1 AND r.state IN('active','disputed')",
            rusqlite::params![scope_id, left_node_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .optional()?;
    let right: Option<(i64, String, String, String, i64)> = connection
        .query_row(
            "SELECT r.revision,r.title,r.content,r.content_sha256,
                    EXISTS(SELECT 1 FROM memory_pins p WHERE p.scope_id=r.scope_id AND p.node_id=r.node_id)
             FROM node_revisions r
             WHERE r.scope_id=?1 AND r.node_id=?2 AND r.is_current=1 AND r.state IN('active','disputed')",
            rusqlite::params![scope_id, right_node_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .optional()?;
    let left = left.ok_or_else(|| LkeError::NotFound("left candidate node not found".into()))?;
    let right = right.ok_or_else(|| LkeError::NotFound("right candidate node not found".into()))?;
    Ok((
        left.0,
        left.1,
        left.2,
        left.3,
        left.4 != 0,
        right.0,
        right.1,
        right.2,
        right.3,
        right.4 != 0,
    ))
}

pub fn open_semantic_review_after_dashboard_auth(
    p: &DataPaths,
    request: SemanticReviewOpenRequest,
) -> Result<SemanticReviewRecord, LkeError> {
    let SemanticReviewOpenRequest {
        scope_id,
        left_node_id,
        right_node_id,
        score_percent,
        basis,
    } = request;
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || left_node_id.trim().is_empty()
        || right_node_id.trim().is_empty()
        || left_node_id == right_node_id
        || basis.trim().is_empty()
        || basis.len() > 512
        || sensitive(&basis)
    {
        return Err(LkeError::Input("invalid semantic review request".into()));
    }
    let (left_node_id, right_node_id) = pair_order(&left_node_id, &right_node_id);
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let plane: Option<String> = transaction
        .query_row("SELECT plane FROM scopes WHERE id=?1", [&scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    let plane = plane.ok_or_else(|| LkeError::NotFound("scope not found".into()))?;
    if plane == "master" {
        return Err(LkeError::Forbidden(
            "semantic reviews are unavailable for Master".into(),
        ));
    }
    let open_count: i64 = transaction.query_row(
        "SELECT count(*) FROM semantic_reviews WHERE scope_id=?1 AND state='open'",
        [&scope_id],
        |row| row.get(0),
    )?;
    if open_count >= MAX_OPEN_REVIEWS {
        return Err(LkeError::Quota(
            "open semantic review queue is full (50)".into(),
        ));
    }
    let existing: Option<String> = transaction
        .query_row(
            "SELECT review_id FROM semantic_reviews
             WHERE scope_id=?1 AND left_node_id=?2 AND right_node_id=?3 AND state='open'",
            rusqlite::params![&scope_id, &left_node_id, &right_node_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Err(LkeError::Conflict(format!(
            "open semantic review already exists: {id}"
        )));
    }
    let (
        left_revision,
        left_title,
        left_content,
        left_sha,
        left_pinned,
        right_revision,
        right_title,
        right_content,
        right_sha,
        right_pinned,
    ) = load_current_pair(&transaction, &scope_id, &left_node_id, &right_node_id)?;
    let left_tokens = similarity_tokens(&format!("{left_title} {left_content}"));
    let right_tokens = similarity_tokens(&format!("{right_title} {right_content}"));
    let mut shared = left_tokens
        .intersection(&right_tokens)
        .cloned()
        .collect::<Vec<_>>();
    shared.sort();
    shared.truncate(24);
    let hash = semantic_stale_hash(
        &scope_id,
        &left_node_id,
        left_revision,
        &left_sha,
        &right_node_id,
        right_revision,
        &right_sha,
        left_pinned,
        right_pinned,
    )?;
    let created_at = now()?;
    let id = Uuid::new_v4().to_string();
    let basis = format!(
        "{}; shared tokens: {}",
        basis.trim(),
        if shared.is_empty() {
            "(none retained)".into()
        } else {
            shared.join(", ")
        }
    );
    transaction.execute(
        "INSERT INTO semantic_reviews(
            review_id,scope_id,left_node_id,right_node_id,left_revision,right_revision,
            left_content_sha256,right_content_sha256,candidate_basis,score_percent,
            shared_tokens_json,stale_state_hash,state,decision_note,evidence_ref,
            merged_node_id,created_at,resolved_at
         ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,'open',NULL,NULL,NULL,?13,NULL)",
        rusqlite::params![
            id,
            scope_id,
            left_node_id,
            right_node_id,
            left_revision,
            right_revision,
            left_sha,
            right_sha,
            basis,
            score_percent as i64,
            serde_json::to_string(&shared)?,
            hash,
            created_at
        ],
    )?;
    audit(
        &transaction,
        &scope_id,
        "semantic_review.open",
        &id,
        created_at,
        &serde_json::json!({
            "left_node_id":left_node_id,
            "right_node_id":right_node_id,
            "score_percent":score_percent,
            "auto_merge":false
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(SemanticReviewRecord {
        id,
        scope_id,
        left_node_id,
        right_node_id,
        left_revision,
        right_revision,
        candidate_basis: basis,
        score_percent: score_percent as i64,
        shared_tokens: shared,
        stale_state_hash: hash,
        state: "open".into(),
        decision_note: None,
        evidence_ref: None,
        merged_node_id: None,
        created_at,
        resolved_at: None,
    })
}

pub fn list_semantic_reviews(
    p: &DataPaths,
    scope_id: &str,
    limit: usize,
) -> Result<Vec<SemanticReviewRecord>, LkeError> {
    if scope_id.trim().is_empty() || !(1..=50).contains(&limit) {
        return Err(LkeError::Input("semantic review limit must be 1–50".into()));
    }
    let connection = open(&p.database())?;
    let mut statement = connection.prepare(
        "SELECT review_id,scope_id,left_node_id,right_node_id,left_revision,right_revision,
                candidate_basis,score_percent,shared_tokens_json,stale_state_hash,state,
                decision_note,evidence_ref,merged_node_id,created_at,resolved_at
         FROM semantic_reviews
         WHERE scope_id=?1 AND state='open'
         ORDER BY created_at DESC,review_id LIMIT ?2",
    )?;
    let rows = statement.query_map(rusqlite::params![scope_id, limit as i64], |row| {
        let shared_json: String = row.get(8)?;
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, i64>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, i64>(7)?,
            shared_json,
            row.get::<_, String>(9)?,
            row.get::<_, String>(10)?,
            row.get::<_, Option<String>>(11)?,
            row.get::<_, Option<String>>(12)?,
            row.get::<_, Option<String>>(13)?,
            row.get::<_, i64>(14)?,
            row.get::<_, Option<i64>>(15)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (
            id,
            scope_id,
            left_node_id,
            right_node_id,
            left_revision,
            right_revision,
            candidate_basis,
            score_percent,
            shared_json,
            stale_state_hash,
            state,
            decision_note,
            evidence_ref,
            merged_node_id,
            created_at,
            resolved_at,
        ) = row?;
        let shared_tokens: Vec<String> = serde_json::from_str(&shared_json).unwrap_or_default();
        out.push(SemanticReviewRecord {
            id,
            scope_id,
            left_node_id,
            right_node_id,
            left_revision,
            right_revision,
            candidate_basis,
            score_percent,
            shared_tokens,
            stale_state_hash,
            state,
            decision_note,
            evidence_ref,
            merged_node_id,
            created_at,
            resolved_at,
        });
    }
    Ok(out)
}

pub fn resolve_semantic_review_after_dashboard_auth(
    p: &DataPaths,
    review_id: &str,
    request: SemanticReviewResolveRequest,
) -> Result<serde_json::Value, LkeError> {
    let SemanticReviewResolveRequest {
        scope_id,
        expected_hash,
        decision,
        decision_note,
        evidence_ref,
        merged_title,
        merged_content,
        merged_key,
    } = request;
    if review_id.trim().is_empty()
        || review_id.len() > 128
        || scope_id.trim().is_empty()
        || expected_hash.len() != 64
        || !expected_hash.bytes().all(|b| b.is_ascii_hexdigit())
        || decision_note.trim().is_empty()
        || decision_note.len() > MAX_DECISION_NOTE
        || sensitive(&decision_note)
    {
        return Err(LkeError::Input(
            "invalid semantic review resolution request".into(),
        ));
    }
    let decision = decision.trim();
    if !matches!(
        decision,
        "keep_both" | "mark_contradiction" | "author_merged"
    ) {
        return Err(LkeError::Input(
            "decision must be keep_both, mark_contradiction, or author_merged".into(),
        ));
    }
    if decision != "keep_both" {
        let evidence = evidence_ref.as_deref().unwrap_or("").trim();
        if evidence.is_empty()
            || evidence.len() > 1024
            || !safe_evidence_ref(evidence)
            || sensitive(evidence)
        {
            return Err(LkeError::Input(
                "evidence_ref is required for contradiction and merged decisions".into(),
            ));
        }
    }
    if decision == "author_merged" {
        let title = merged_title.as_deref().unwrap_or("").trim();
        let content = merged_content.as_deref().unwrap_or("").trim();
        let key = merged_key.as_deref().unwrap_or("").trim();
        if title.is_empty()
            || content.is_empty()
            || key.is_empty()
            || title.len() > 512
            || content.len() > 16384
            || key.len() > 200
            || sensitive(title)
            || sensitive(content)
            || sensitive(key)
        {
            return Err(LkeError::Input(
                "author_merged requires merged_key, merged_title, and merged_content".into(),
            ));
        }
    }

    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    type OpenReviewRow = (
        String,
        String,
        i64,
        String,
        i64,
        String,
        String,
        i64,
        String,
    );
    let review: Option<OpenReviewRow> = transaction
        .query_row(
            "SELECT left_node_id,right_node_id,left_revision,left_content_sha256,
                    right_revision,right_content_sha256,candidate_basis,score_percent,stale_state_hash
             FROM semantic_reviews
             WHERE scope_id=?1 AND review_id=?2 AND state='open'",
            rusqlite::params![&scope_id, review_id],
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
        )
        .optional()?;
    let (
        left_node_id,
        right_node_id,
        _left_revision,
        _left_sha,
        _right_revision,
        _right_sha,
        candidate_basis,
        score_percent,
        stored_hash,
    ) = review.ok_or_else(|| LkeError::NotFound("open semantic review not found".into()))?;
    if stored_hash != expected_hash {
        transaction.execute(
            "UPDATE semantic_reviews SET state='stale_rejected',resolved_at=?3,decision_note=?4
             WHERE scope_id=?1 AND review_id=?2 AND state='open'",
            rusqlite::params![
                scope_id,
                review_id,
                now()?,
                "stale state hash refused; reopen after refreshing candidates"
            ],
        )?;
        transaction.commit()?;
        return Err(LkeError::Conflict(
            "semantic review is stale; reopen after refreshing candidates".into(),
        ));
    }
    let (
        left_revision,
        left_title,
        left_content,
        left_sha,
        left_pinned,
        right_revision,
        right_title,
        right_content,
        right_sha,
        right_pinned,
    ) = load_current_pair(&transaction, &scope_id, &left_node_id, &right_node_id)?;
    let live_hash = semantic_stale_hash(
        &scope_id,
        &left_node_id,
        left_revision,
        &left_sha,
        &right_node_id,
        right_revision,
        &right_sha,
        left_pinned,
        right_pinned,
    )?;
    if live_hash != expected_hash {
        transaction.execute(
            "UPDATE semantic_reviews SET state='stale_rejected',resolved_at=?3,decision_note=?4
             WHERE scope_id=?1 AND review_id=?2 AND state='open'",
            rusqlite::params![
                scope_id,
                review_id,
                now()?,
                "live pair changed after review opened"
            ],
        )?;
        transaction.commit()?;
        return Err(LkeError::Conflict(
            "candidate pair changed after the review was opened".into(),
        ));
    }
    // Release the validation lock before backup and follow-on writes.
    transaction.commit()?;
    let needs_backup = decision == "mark_contradiction" || decision == "author_merged";
    let backup_file = if needs_backup {
        let path = backup(p, None)?;
        Some(path.display().to_string())
    } else {
        None
    };

    let resolved_at = now()?;
    let mut merged_node_id: Option<String> = None;
    let evidence = evidence_ref.as_deref().unwrap_or("").trim().to_string();

    match decision {
        "keep_both" => {}
        "mark_contradiction" => {
            // Mark both current revisions disputed so contradictory claims coexist until later review.
            let mut connection = open(&p.database())?;
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            for (node_id, revision) in [
                (&left_node_id, left_revision),
                (&right_node_id, right_revision),
            ] {
                let updated = tx.execute(
                    "UPDATE node_revisions SET state='disputed'
                     WHERE scope_id=?1 AND node_id=?2 AND revision=?3 AND is_current=1
                       AND state IN('active','disputed')",
                    rusqlite::params![scope_id, node_id, revision],
                )?;
                if updated != 1 {
                    return Err(LkeError::Conflict(
                        "could not mark candidate as disputed".into(),
                    ));
                }
            }
            tx.commit()?;
            let _ = relate_as(
                p,
                "owner-dashboard",
                super::types::RelationWrite {
                    scope: scope_id.clone(),
                    source: left_node_id.clone(),
                    target: right_node_id.clone(),
                    relation: "contradicts".into(),
                    source_ref: evidence.clone(),
                    idempotency_key: format!("semantic-contradict-{review_id}"),
                },
            )?;
        }
        "author_merged" => {
            let title = merged_title.as_deref().unwrap().trim();
            let content = merged_content.as_deref().unwrap().trim();
            let key = merged_key.as_deref().unwrap().trim();
            let memory = write_as(
                p,
                "owner-dashboard",
                Write {
                    scope: scope_id.clone(),
                    key: key.into(),
                    kind: "decision".into(),
                    title: title.into(),
                    content: content.into(),
                    source_ref: evidence.clone(),
                    expected_revision: None,
                    idempotency_key: format!("semantic-merge-{review_id}"),
                },
            )?;
            merged_node_id = Some(memory.id.clone());
            let _ = relate_as(
                p,
                "owner-dashboard",
                super::types::RelationWrite {
                    scope: scope_id.clone(),
                    source: memory.id.clone(),
                    target: left_node_id.clone(),
                    relation: "derived_from".into(),
                    source_ref: evidence.clone(),
                    idempotency_key: format!("semantic-merge-left-{review_id}"),
                },
            )?;
            let _ = relate_as(
                p,
                "owner-dashboard",
                super::types::RelationWrite {
                    scope: scope_id.clone(),
                    source: memory.id.clone(),
                    target: right_node_id.clone(),
                    relation: "derived_from".into(),
                    source_ref: evidence.clone(),
                    idempotency_key: format!("semantic-merge-right-{review_id}"),
                },
            )?;
            // Do not archive or move pins; originals stay as provenance.
        }
        _ => unreachable!(),
    }

    let state = match decision {
        "keep_both" => "keep_both",
        "mark_contradiction" => "contradiction",
        "author_merged" => "merged",
        _ => unreachable!(),
    };
    let mut connection = open(&p.database())?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let updated = tx.execute(
        "UPDATE semantic_reviews
         SET state=?3,decision_note=?4,evidence_ref=?5,merged_node_id=?6,resolved_at=?7
         WHERE scope_id=?1 AND review_id=?2 AND state='open' AND stale_state_hash=?8",
        rusqlite::params![
            scope_id,
            review_id,
            state,
            decision_note.trim(),
            if evidence.is_empty() {
                None
            } else {
                Some(evidence.as_str())
            },
            merged_node_id.as_deref(),
            resolved_at,
            expected_hash
        ],
    )?;
    if updated != 1 {
        return Err(LkeError::Conflict(
            "semantic review changed during resolution".into(),
        ));
    }
    audit(
        &tx,
        &scope_id,
        "semantic_review.resolve",
        review_id,
        resolved_at,
        &serde_json::json!({
            "decision":state,
            "auto_merge":false,
            "merged_node_id":merged_node_id,
            "score_percent":score_percent,
            "basis":text_excerpt(&candidate_basis, 240)
        })
        .to_string(),
    )?;
    tx.commit()?;

    Ok(serde_json::json!({
        "review_id":review_id,
        "state":state,
        "merged_node_id":merged_node_id,
        "backup_file":backup_file,
        "auto_merge":false,
        "left_excerpt":text_excerpt(&format!("{left_title}\n{left_content}"), 240),
        "right_excerpt":text_excerpt(&format!("{right_title}\n{right_content}"), 240)
    }))
}
