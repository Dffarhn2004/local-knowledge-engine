use crate::{
    error::LkeError,
    paths::DataPaths,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use uuid::Uuid;
use super::db::{
    audit, check_quota, now, open, safe_evidence_ref, sensitive, sha,
};
use super::types::*;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) struct GraphMergeSnapshot {
    pub(crate) nodes: Vec<GraphMergeNodeSnapshot>,
    pub(crate) edges: Vec<GraphMergeEdgeSnapshot>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) struct GraphMergeNodeSnapshot {
    pub(crate) id: String,
    pub(crate) canonical_key: String,
    pub(crate) node_type: String,
    pub(crate) revisions: Vec<GraphMergeRevisionSnapshot>,
    pub(crate) revision_evidence: Vec<(i64, String)>,
    pub(crate) pin: Option<GraphMergePinSnapshot>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) struct GraphMergeRevisionSnapshot {
    pub(crate) revision: i64,
    pub(crate) title: String,
    pub(crate) content_sha256: String,
    pub(crate) verification: String,
    pub(crate) state: String,
    pub(crate) is_current: bool,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) struct GraphMergePinSnapshot {
    pub(crate) pinned_at: i64,
    pub(crate) reason: String,
    pub(crate) created_by: String,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) struct GraphMergeEdgeSnapshot {
    pub(crate) id: String,
    pub(crate) source_id: String,
    pub(crate) target_id: String,
    pub(crate) relation: String,
    pub(crate) created_at: i64,
    pub(crate) evidence_ids: Vec<String>,
}

use super::ops::backup;
use super::memory::{memory_details, resolve_node_redirect};

pub(crate) const GRAPH_BUNDLE_FORMAT: &str = "lke.portable-graph";
pub(crate) const GRAPH_BUNDLE_SCHEMA_VERSION: u8 = 1;
pub const MAX_GRAPH_BUNDLE_BYTES: usize = 64 * 1024 * 1024;
pub(crate) const MAX_GRAPH_NODES: usize = 20_000;
pub(crate) const MAX_GRAPH_EDGES: usize = 40_000;
pub(crate) const MAX_GRAPH_REVISIONS: usize = 100_000;
pub(crate) const MAX_GRAPH_EVIDENCE_REFS: usize = 200_000;
pub(crate) const MAX_GRAPH_CONFLICTS: usize = 100_000;
pub(crate) const GRAPH_RELATIONS: &[&str] = &[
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

pub(crate) fn validate_portable_graph(bundle: &PortableGraphBundle) -> Result<(usize, usize), LkeError> {
    let invalid = |reason: &str| LkeError::Input(format!("invalid graph bundle: {reason}"));
    if bundle.format != GRAPH_BUNDLE_FORMAT
        || bundle.schema_version != GRAPH_BUNDLE_SCHEMA_VERSION
        || bundle.exported_at < 0
        || !matches!(bundle.source_plane.as_str(), "personal" | "project")
    {
        return Err(invalid(
            "unsupported format, version, timestamp, or source scope",
        ));
    }
    if bundle.nodes.len() > MAX_GRAPH_NODES
        || bundle.edges.len() > MAX_GRAPH_EDGES
        || bundle.conflicts.len() > MAX_GRAPH_CONFLICTS
    {
        return Err(invalid("graph exceeds the item limits"));
    }

    let mut node_ids = BTreeSet::new();
    let mut canonical_keys = BTreeSet::new();
    let mut revision_count = 0usize;
    let mut evidence_count = 0usize;
    let mut current_revision_by_node = BTreeMap::new();
    for node in &bundle.nodes {
        if node.id.trim().is_empty()
            || node.id.len() > 128
            || node.id.as_bytes().contains(&0)
            || node.canonical_key.trim().is_empty()
            || node.canonical_key.len() > 200
            || node.node_type.trim().is_empty()
            || node.node_type.len() > 64
            || node.created_at < 0
            || [
                node.id.as_str(),
                node.canonical_key.as_str(),
                node.node_type.as_str(),
            ]
            .iter()
            .any(|value| value.as_bytes().contains(&0) || sensitive(value))
            || !node_ids.insert(node.id.clone())
            || !canonical_keys.insert(node.canonical_key.clone())
        {
            return Err(invalid("invalid or duplicate node"));
        }
        if node.revisions.is_empty() {
            return Err(invalid("every node must contain at least one revision"));
        }
        let mut revision_numbers = BTreeSet::new();
        let mut current_count = 0usize;
        let mut current_revision = 0i64;
        let mut max_revision = 0i64;
        let mut current_state = String::new();
        for revision in &node.revisions {
            if revision.revision < 1
                || revision.revision == i64::MAX
                || revision.created_at < 0
                || revision.evidence.is_empty()
                || revision.title.trim().is_empty()
                || revision.title.len() > 512
                || revision.content.is_empty()
                || revision.content.len() > 16_384
                || revision.title.as_bytes().contains(&0)
                || revision.content.as_bytes().contains(&0)
                || sensitive(&revision.title)
                || sensitive(&revision.content)
                || !matches!(
                    revision.verification.as_str(),
                    "observed" | "owner_confirmed"
                )
                || !matches!(
                    revision.state.as_str(),
                    "draft" | "active" | "disputed" | "superseded" | "archived"
                )
                || (revision.is_current && revision.state == "superseded")
                || revision.content_sha256 != sha(revision.content.as_bytes())
                || !revision_numbers.insert(revision.revision)
            {
                return Err(invalid("invalid or duplicate revision"));
            }
            max_revision = max_revision.max(revision.revision);
            if revision.is_current {
                current_count += 1;
                current_revision = revision.revision;
                current_state.clone_from(&revision.state);
            }
            revision_count = revision_count.saturating_add(1);
            for evidence in &revision.evidence {
                validate_portable_evidence(evidence)?;
                evidence_count = evidence_count.saturating_add(1);
            }
        }
        if current_count != 1 || current_revision != max_revision {
            return Err(invalid("each node must have exactly one current revision"));
        }
        current_revision_by_node.insert(node.id.clone(), (current_revision, current_state));
    }
    if revision_count > MAX_GRAPH_REVISIONS {
        return Err(invalid("graph exceeds the revision limit"));
    }

    let mut edge_ids = BTreeSet::new();
    let mut edge_keys = BTreeSet::new();
    for edge in &bundle.edges {
        if edge.id.trim().is_empty()
            || edge.id.len() > 128
            || edge.id.as_bytes().contains(&0)
            || edge.created_at < 0
            || !node_ids.contains(&edge.source_id)
            || !node_ids.contains(&edge.target_id)
            || !GRAPH_RELATIONS.contains(&edge.relation.as_str())
            || (edge.source_id == edge.target_id && edge.relation != "relates_to")
            || edge.evidence.is_empty()
            || !edge_ids.insert(edge.id.clone())
        {
            return Err(invalid("invalid or duplicate edge"));
        }
        let (source, target) = if edge.relation == "relates_to" && edge.source_id > edge.target_id {
            (&edge.target_id, &edge.source_id)
        } else {
            (&edge.source_id, &edge.target_id)
        };
        if !edge_keys.insert((source.clone(), target.clone(), edge.relation.clone())) {
            return Err(invalid("duplicate graph relation"));
        }
        for evidence in &edge.evidence {
            validate_portable_evidence(evidence)?;
            evidence_count = evidence_count.saturating_add(1);
        }
    }

    if !bundle.conflicts.is_empty() && bundle.source_plane != "project" {
        return Err(invalid("open conflicts are only valid for project graphs"));
    }
    for conflict in &bundle.conflicts {
        if conflict.created_at < 0
            || conflict.base_revision < 1
            || conflict.candidate_title.trim().is_empty()
            || conflict.candidate_title.len() > 512
            || conflict.candidate_content.is_empty()
            || conflict.candidate_content.len() > 16_384
            || conflict.candidate_title.as_bytes().contains(&0)
            || conflict.candidate_content.as_bytes().contains(&0)
            || sensitive(&conflict.candidate_title)
            || sensitive(&conflict.candidate_content)
            || conflict.reported_by.trim().is_empty()
            || conflict.reported_by.len() > 128
            || conflict.reported_by.as_bytes().contains(&0)
            || !current_revision_by_node
                .get(&conflict.node_id)
                .is_some_and(|(revision, state)| {
                    *revision == conflict.base_revision && state == "disputed"
                })
        {
            return Err(invalid("invalid open conflict"));
        }
        validate_portable_evidence(&conflict.evidence)?;
        evidence_count = evidence_count.saturating_add(1);
    }
    let conflicts_by_node: BTreeSet<&str> = bundle
        .conflicts
        .iter()
        .map(|conflict| conflict.node_id.as_str())
        .collect();
    if current_revision_by_node
        .iter()
        .any(|(node_id, (_, state))| {
            state == "disputed" && !conflicts_by_node.contains(node_id.as_str())
        })
    {
        return Err(invalid(
            "every disputed node must include its open conflict",
        ));
    }
    if evidence_count > MAX_GRAPH_EVIDENCE_REFS {
        return Err(invalid("graph exceeds the evidence reference limit"));
    }
    Ok((revision_count, evidence_count))
}

pub(crate) fn validate_portable_evidence(evidence: &PortableGraphEvidence) -> Result<(), LkeError> {
    if evidence.source_ref.trim().is_empty()
        || evidence.source_ref.len() > 1024
        || evidence.created_at < 0
        || evidence.source_ref.as_bytes().contains(&0)
        || !safe_evidence_ref(&evidence.source_ref)
        || sensitive(&evidence.source_ref)
    {
        return Err(LkeError::Input(
            "invalid graph bundle: invalid or secret-like evidence reference".into(),
        ));
    }
    Ok(())
}

pub(crate) fn add_graph_export_budget(budget: &mut usize, amount: usize) -> Result<(), LkeError> {
    *budget = budget.saturating_add(amount);
    if *budget > MAX_GRAPH_BUNDLE_BYTES {
        return Err(LkeError::Quota(format!(
            "graph export exceeds the {} MiB portable bundle limit",
            MAX_GRAPH_BUNDLE_BYTES / (1024 * 1024)
        )));
    }
    Ok(())
}

pub fn graph_export(p: &DataPaths, scope_id: &str) -> Result<String, LkeError> {
    if scope_id.trim().is_empty() || scope_id.len() > 128 {
        return Err(LkeError::Input("invalid graph scope".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
    let source_plane: Option<String> = transaction
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    let source_plane = source_plane.ok_or_else(|| LkeError::NotFound("scope not found".into()))?;
    if source_plane == "master" {
        return Err(LkeError::Forbidden(
            "the Master registry cannot be exported as a memory graph".into(),
        ));
    }

    let (node_count, edge_count, revision_count, evidence_count, conflict_count): (
        i64,
        i64,
        i64,
        i64,
        i64,
    ) = transaction.query_row(
        "SELECT
            (SELECT count(*) FROM nodes WHERE scope_id=?1),
            (SELECT count(*) FROM edges WHERE scope_id=?1),
            (SELECT count(*) FROM node_revisions WHERE scope_id=?1),
            (SELECT count(*) FROM revision_evidence WHERE scope_id=?1)
              +(SELECT count(*) FROM edge_evidence WHERE scope_id=?1)
              +(SELECT count(*) FROM conflicts WHERE scope_id=?1 AND state='open'),
            (SELECT count(*) FROM conflicts WHERE scope_id=?1 AND state='open')",
        [scope_id],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )?;
    if node_count > MAX_GRAPH_NODES as i64
        || edge_count > MAX_GRAPH_EDGES as i64
        || revision_count > MAX_GRAPH_REVISIONS as i64
        || evidence_count > MAX_GRAPH_EVIDENCE_REFS as i64
        || conflict_count > MAX_GRAPH_CONFLICTS as i64
    {
        return Err(LkeError::Quota(
            "scope exceeds portable graph item limits".into(),
        ));
    }
    if source_plane != "project" && conflict_count != 0 {
        return Err(LkeError::Integrity(
            "non-project scope contains open graph conflicts".into(),
        ));
    }

    let malformed: i64 = transaction.query_row(
        "SELECT
            EXISTS(SELECT 1 FROM nodes WHERE scope_id=?1 AND
                (length(CAST(id AS BLOB))>128 OR length(CAST(canonical_key AS BLOB))>200
                 OR length(CAST(node_type AS BLOB))>64))
            OR EXISTS(SELECT 1 FROM node_revisions WHERE scope_id=?1 AND
                (length(CAST(title AS BLOB))>512 OR length(CAST(content AS BLOB))>16384
                 OR length(CAST(content_sha256 AS BLOB))>64
                 OR length(CAST(verification AS BLOB))>32 OR length(CAST(state AS BLOB))>32))
            OR EXISTS(SELECT 1 FROM evidence ev WHERE ev.scope_id=?1
                 AND length(CAST(ev.source_ref AS BLOB))>1024
                 AND ev.id IN(
                    SELECT evidence_id FROM revision_evidence WHERE scope_id=?1
                    UNION SELECT evidence_id FROM edge_evidence WHERE scope_id=?1
                    UNION SELECT evidence_id FROM conflicts WHERE scope_id=?1 AND state='open'
                 ))
            OR EXISTS(SELECT 1 FROM edges WHERE scope_id=?1 AND
                (length(CAST(id AS BLOB))>128 OR length(CAST(source_id AS BLOB))>128
                 OR length(CAST(target_id AS BLOB))>128 OR length(CAST(relation AS BLOB))>64))
            OR EXISTS(SELECT 1 FROM conflicts WHERE scope_id=?1 AND state='open' AND
                (length(CAST(node_id AS BLOB))>128 OR length(CAST(candidate_title AS BLOB))>512
                 OR length(CAST(candidate_content AS BLOB))>16384
                 OR length(CAST(reported_by AS BLOB))>128))",
        [scope_id],
        |row| row.get(0),
    )?;
    if malformed != 0 {
        return Err(LkeError::Integrity(
            "scope contains oversized graph data that cannot be exported".into(),
        ));
    }
    let raw_bytes: i64 = transaction.query_row(
        "SELECT
            (SELECT COALESCE(sum(length(CAST(canonical_key AS BLOB))+length(CAST(node_type AS BLOB))),0)
             FROM nodes WHERE scope_id=?1)
            +(SELECT COALESCE(sum(length(CAST(title AS BLOB))+length(CAST(content AS BLOB))
                                  +length(CAST(content_sha256 AS BLOB))+length(CAST(verification AS BLOB))
                                  +length(CAST(state AS BLOB))),0)
              FROM node_revisions WHERE scope_id=?1)
            +(SELECT COALESCE(sum(length(CAST(source_ref AS BLOB))),0)
              FROM evidence WHERE scope_id=?1 AND id IN(
                SELECT evidence_id FROM revision_evidence WHERE scope_id=?1
                UNION SELECT evidence_id FROM edge_evidence WHERE scope_id=?1
                UNION SELECT evidence_id FROM conflicts WHERE scope_id=?1 AND state='open'
              ))
            +(SELECT COALESCE(sum(length(CAST(candidate_title AS BLOB))
                                  +length(CAST(candidate_content AS BLOB))
                                  +length(CAST(reported_by AS BLOB))),0)
              FROM conflicts WHERE scope_id=?1 AND state='open')",
        [scope_id],
        |row| row.get(0),
    )?;
    if raw_bytes < 0 || raw_bytes as u64 > MAX_GRAPH_BUNDLE_BYTES as u64 {
        return Err(LkeError::Quota(format!(
            "graph text exceeds the {} MiB portable bundle limit",
            MAX_GRAPH_BUNDLE_BYTES / (1024 * 1024)
        )));
    }

    let mut estimated_bytes = 512usize;
    let mut nodes = Vec::with_capacity(node_count as usize);
    let mut node_indexes = BTreeMap::new();
    {
        let mut statement = transaction.prepare(
            "SELECT id,canonical_key,node_type,created_at
             FROM nodes WHERE scope_id=?1 ORDER BY canonical_key COLLATE NOCASE,id",
        )?;
        let mut rows = statement.query([scope_id])?;
        while let Some(row) = rows.next()? {
            let node = PortableGraphNode {
                id: row.get(0)?,
                canonical_key: row.get(1)?,
                node_type: row.get(2)?,
                created_at: row.get(3)?,
                revisions: Vec::new(),
            };
            let encoded_size = serde_json::to_vec(&node)?.len();
            add_graph_export_budget(&mut estimated_bytes, encoded_size.saturating_add(1))?;
            node_indexes.insert(node.id.clone(), nodes.len());
            nodes.push(node);
        }
    }
    {
        let mut statement = transaction.prepare(
            "SELECT r.node_id,r.revision,r.title,r.content,r.content_sha256,
                    r.verification,r.state,r.created_at,r.is_current,
                    e.id,e.source_ref,e.created_at
             FROM node_revisions r
             LEFT JOIN revision_evidence re
               ON re.scope_id=r.scope_id AND re.node_id=r.node_id AND re.revision=r.revision
             LEFT JOIN evidence e
               ON e.scope_id=re.scope_id AND e.id=re.evidence_id
             WHERE r.scope_id=?1
             ORDER BY r.node_id,r.revision,e.id",
        )?;
        let mut rows = statement.query([scope_id])?;
        let mut previous: Option<(String, i64)> = None;
        let mut loaded_revisions = 0usize;
        let mut loaded_evidence = 0usize;
        while let Some(row) = rows.next()? {
            let node_id: String = row.get(0)?;
            let revision_number: i64 = row.get(1)?;
            let key = (node_id.clone(), revision_number);
            if previous.as_ref() != Some(&key) {
                let index = *node_indexes
                    .get(&node_id)
                    .ok_or_else(|| LkeError::Integrity("revision node is missing".into()))?;
                let revision = PortableGraphRevision {
                    revision: revision_number,
                    title: row.get(2)?,
                    content: row.get(3)?,
                    content_sha256: row.get(4)?,
                    verification: row.get(5)?,
                    state: row.get(6)?,
                    created_at: row.get(7)?,
                    is_current: row.get::<_, i64>(8)? == 1,
                    evidence: Vec::new(),
                };
                loaded_revisions = loaded_revisions.saturating_add(1);
                if loaded_revisions > MAX_GRAPH_REVISIONS {
                    return Err(LkeError::Quota(
                        "scope exceeds portable revision limits".into(),
                    ));
                }
                let encoded_size = serde_json::to_vec(&revision)?.len();
                add_graph_export_budget(&mut estimated_bytes, encoded_size.saturating_add(1))?;
                nodes[index].revisions.push(revision);
                previous = Some(key);
            }
            if row.get::<_, Option<String>>(9)?.is_some() {
                let evidence = PortableGraphEvidence {
                    source_ref: row.get(10)?,
                    created_at: row.get(11)?,
                };
                validate_portable_evidence(&evidence)?;
                loaded_evidence = loaded_evidence.saturating_add(1);
                if loaded_evidence > MAX_GRAPH_EVIDENCE_REFS {
                    return Err(LkeError::Quota(
                        "scope exceeds portable evidence limits".into(),
                    ));
                }
                let encoded_size = serde_json::to_vec(&evidence)?.len();
                add_graph_export_budget(&mut estimated_bytes, encoded_size.saturating_add(1))?;
                let index = *node_indexes
                    .get(&node_id)
                    .ok_or_else(|| LkeError::Integrity("revision node is missing".into()))?;
                nodes[index]
                    .revisions
                    .last_mut()
                    .ok_or_else(|| LkeError::Integrity("revision row is missing".into()))?
                    .evidence
                    .push(evidence);
            }
        }
    }

    let mut edges = Vec::with_capacity(edge_count as usize);
    {
        let mut statement = transaction.prepare(
            "SELECT e.id,e.source_id,e.target_id,e.relation,e.created_at,
                    ev.id,ev.source_ref,ev.created_at
             FROM edges e
             LEFT JOIN edge_evidence ee ON ee.scope_id=e.scope_id AND ee.edge_id=e.id
             LEFT JOIN evidence ev ON ev.scope_id=ee.scope_id AND ev.id=ee.evidence_id
             WHERE e.scope_id=?1
             ORDER BY e.id,ev.id",
        )?;
        let mut rows = statement.query([scope_id])?;
        let mut previous: Option<String> = None;
        let mut loaded_edges = 0usize;
        let mut loaded_evidence = 0usize;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            if previous.as_deref() != Some(id.as_str()) {
                let edge = PortableGraphEdge {
                    id: id.clone(),
                    source_id: row.get(1)?,
                    target_id: row.get(2)?,
                    relation: row.get(3)?,
                    created_at: row.get(4)?,
                    evidence: Vec::new(),
                };
                loaded_edges = loaded_edges.saturating_add(1);
                if loaded_edges > MAX_GRAPH_EDGES {
                    return Err(LkeError::Quota("scope exceeds portable edge limits".into()));
                }
                let encoded_size = serde_json::to_vec(&edge)?.len();
                add_graph_export_budget(&mut estimated_bytes, encoded_size.saturating_add(1))?;
                edges.push(edge);
                previous = Some(id.clone());
            }
            if row.get::<_, Option<String>>(5)?.is_some() {
                let evidence = PortableGraphEvidence {
                    source_ref: row.get(6)?,
                    created_at: row.get(7)?,
                };
                validate_portable_evidence(&evidence)?;
                loaded_evidence = loaded_evidence.saturating_add(1);
                if loaded_evidence > MAX_GRAPH_EVIDENCE_REFS {
                    return Err(LkeError::Quota(
                        "scope exceeds portable evidence limits".into(),
                    ));
                }
                let encoded_size = serde_json::to_vec(&evidence)?.len();
                add_graph_export_budget(&mut estimated_bytes, encoded_size.saturating_add(1))?;
                edges
                    .last_mut()
                    .ok_or_else(|| LkeError::Integrity("edge row is missing".into()))?
                    .evidence
                    .push(evidence);
            }
        }
    }

    let mut conflicts = Vec::with_capacity(conflict_count as usize);
    if source_plane == "project" {
        let mut statement = transaction.prepare(
            "SELECT c.node_id,c.base_revision,c.candidate_title,c.candidate_content,
                    e.source_ref,e.created_at,c.reported_by,c.created_at
             FROM conflicts c JOIN evidence e
               ON e.scope_id=c.scope_id AND e.id=c.evidence_id
             WHERE c.scope_id=?1 AND c.state='open'
             ORDER BY c.created_at,c.conflict_id",
        )?;
        let mut rows = statement.query([scope_id])?;
        while let Some(row) = rows.next()? {
            let conflict = PortableGraphConflict {
                node_id: row.get(0)?,
                base_revision: row.get(1)?,
                candidate_title: row.get(2)?,
                candidate_content: row.get(3)?,
                evidence: PortableGraphEvidence {
                    source_ref: row.get(4)?,
                    created_at: row.get(5)?,
                },
                reported_by: row.get(6)?,
                created_at: row.get(7)?,
            };
            validate_portable_evidence(&conflict.evidence)?;
            let encoded_size = serde_json::to_vec(&conflict)?.len();
            add_graph_export_budget(&mut estimated_bytes, encoded_size.saturating_add(1))?;
            conflicts.push(conflict);
        }
    }
    transaction.commit()?;

    let bundle = PortableGraphBundle {
        format: GRAPH_BUNDLE_FORMAT.into(),
        schema_version: GRAPH_BUNDLE_SCHEMA_VERSION,
        exported_at: now()?,
        source_plane,
        nodes,
        edges,
        conflicts,
    };
    validate_portable_graph(&bundle)?;
    let contents = serde_json::to_string(&bundle)?;
    if contents.len() > MAX_GRAPH_BUNDLE_BYTES {
        return Err(LkeError::Quota(format!(
            "graph export exceeds the {} MiB portable bundle limit",
            MAX_GRAPH_BUNDLE_BYTES / (1024 * 1024)
        )));
    }
    Ok(contents)
}

pub(crate) fn graph_import_plan_in_transaction(
    transaction: &rusqlite::Transaction<'_>,
    target_scope: &str,
    source_plane: &str,
    schema_version: u8,
    byte_count: usize,
    bundle: &PortableGraphBundle,
) -> Result<GraphImportPlan, LkeError> {
    let (revisions, evidence_refs) = validate_portable_graph(bundle)?;
    let target_plane: Option<String> = transaction
        .query_row(
            "SELECT plane FROM scopes WHERE id=?1",
            [target_scope],
            |row| row.get(0),
        )
        .optional()?;
    let target_plane =
        target_plane.ok_or_else(|| LkeError::NotFound("target scope not found".into()))?;
    if target_plane == "master" {
        return Err(LkeError::Forbidden(
            "graph imports into the Master registry are not allowed".into(),
        ));
    }
    if !bundle.conflicts.is_empty() && target_plane != "project" {
        return Err(LkeError::Conflict(
            "open project conflicts can only be imported into a Project scope".into(),
        ));
    }
    let existing_node_count: i64 = transaction.query_row(
        "SELECT count(*) FROM nodes WHERE scope_id=?1",
        [target_scope],
        |row| row.get(0),
    )?;
    let existing_keys = {
        let mut statement =
            transaction.prepare("SELECT canonical_key FROM nodes WHERE scope_id=?1")?;
        let rows = statement.query_map([target_scope], |row| row.get::<_, String>(0))?;
        rows.collect::<Result<BTreeSet<_>, _>>()?
    };
    let mut conflicts = Vec::new();
    for node in &bundle.nodes {
        if existing_keys.contains(&node.canonical_key) && conflicts.len() < 100 {
            conflicts.push(format!(
                "canonical key already exists: {}",
                node.canonical_key
            ));
        }
    }
    if existing_node_count.saturating_add(bundle.nodes.len() as i64) > MAX_GRAPH_NODES as i64
        && conflicts.len() < 100
    {
        conflicts.push("target scope would exceed the 20,000 node limit".into());
    }
    if bundle.nodes.is_empty() && conflicts.len() < 100 {
        conflicts.push("empty graph bundles cannot be applied".into());
    }
    match check_quota(
        transaction,
        target_scope,
        byte_count.saturating_add(bundle.nodes.len().saturating_mul(512)),
        !bundle.nodes.is_empty(),
    ) {
        Ok(()) => {}
        Err(LkeError::Quota(message)) if conflicts.len() < 100 => {
            conflicts.push(message);
        }
        Err(error) => return Err(error),
    }
    Ok(GraphImportPlan {
        target_scope: target_scope.into(),
        target_plane,
        source_plane: source_plane.into(),
        schema_version,
        byte_count,
        nodes: bundle.nodes.len(),
        revisions,
        edges: bundle.edges.len(),
        evidence_refs,
        open_conflicts: bundle.conflicts.len(),
        requires_owner_review: true,
        can_apply: conflicts.is_empty(),
        conflicts,
    })
}

pub(crate) fn parse_graph_bundle(input: &[u8]) -> Result<PortableGraphBundle, LkeError> {
    if input.is_empty() || input.len() > MAX_GRAPH_BUNDLE_BYTES {
        return Err(LkeError::Input(format!(
            "graph bundle must be between 1 byte and {} MiB",
            MAX_GRAPH_BUNDLE_BYTES / (1024 * 1024)
        )));
    }
    let bundle: PortableGraphBundle = serde_json::from_slice(input)?;
    validate_portable_graph(&bundle)?;
    Ok(bundle)
}

pub fn graph_import_plan(
    p: &DataPaths,
    target_scope: &str,
    input: &[u8],
) -> Result<GraphImportPlan, LkeError> {
    if target_scope.trim().is_empty() || target_scope.len() > 128 {
        return Err(LkeError::Input("invalid target graph scope".into()));
    }
    let bundle = parse_graph_bundle(input)?;
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
    let plan = graph_import_plan_in_transaction(
        &transaction,
        target_scope,
        &bundle.source_plane,
        bundle.schema_version,
        input.len(),
        &bundle,
    )?;
    transaction.commit()?;
    Ok(plan)
}

pub fn graph_import_apply(
    p: &DataPaths,
    target_scope: &str,
    input: &[u8],
) -> Result<GraphImportResult, LkeError> {
    if target_scope.trim().is_empty() || target_scope.len() > 128 {
        return Err(LkeError::Input("invalid target graph scope".into()));
    }
    let bundle = parse_graph_bundle(input)?;
    let mut connection = open(&p.database())?;
    let preview = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
    let plan = graph_import_plan_in_transaction(
        &preview,
        target_scope,
        &bundle.source_plane,
        bundle.schema_version,
        input.len(),
        &bundle,
    )?;
    preview.commit()?;
    if !plan.can_apply {
        return Err(LkeError::Conflict(
            "graph import has conflicts; run graph import --dry-run and resolve them first".into(),
        ));
    }

    let backup_path = p.backups.join(format!(
        "lke-before-graph-import-{}.sqlite3",
        Uuid::new_v4()
    ));
    let backup_path_text = backup_path
        .to_str()
        .ok_or_else(|| LkeError::Input("backup path is not valid Unicode".into()))?;
    backup(p, Some(backup_path_text))?;
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current_plan = graph_import_plan_in_transaction(
        &transaction,
        target_scope,
        &bundle.source_plane,
        bundle.schema_version,
        input.len(),
        &bundle,
    )?;
    if !current_plan.can_apply {
        return Err(LkeError::Conflict(
            "target scope changed after preview or backup; run graph import --dry-run again".into(),
        ));
    }

    let mut node_ids = BTreeMap::new();
    for node in &bundle.nodes {
        node_ids.insert(node.id.clone(), Uuid::new_v4().to_string());
    }
    let at = now()?;
    for node in &bundle.nodes {
        let new_id = node_ids
            .get(&node.id)
            .ok_or_else(|| LkeError::Integrity("graph node ID map is incomplete".into()))?;
        transaction.execute(
            "INSERT INTO nodes(id,scope_id,canonical_key,node_type,created_at)
             VALUES(?1,?2,?3,?4,?5)",
            rusqlite::params![new_id, target_scope, node.canonical_key, node.node_type, at],
        )?;
        for revision in &node.revisions {
            let imported_state = if revision.is_current && revision.state == "active" {
                "draft"
            } else {
                revision.state.as_str()
            };
            transaction.execute(
                "INSERT INTO node_revisions(
                    scope_id,node_id,revision,title,content,content_sha256,
                    verification,state,created_at,is_current
                 ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                rusqlite::params![
                    target_scope,
                    new_id,
                    revision.revision,
                    revision.title,
                    revision.content,
                    revision.content_sha256,
                    "observed",
                    imported_state,
                    at,
                    if revision.is_current { 1_i64 } else { 0_i64 }
                ],
            )?;
            for evidence in &revision.evidence {
                let evidence_id = Uuid::new_v4().to_string();
                transaction.execute(
                    "INSERT INTO evidence(id,scope_id,source_ref,created_at)
                     VALUES(?1,?2,?3,?4)",
                    rusqlite::params![evidence_id, target_scope, evidence.source_ref, at],
                )?;
                transaction.execute(
                    "INSERT INTO revision_evidence(scope_id,node_id,revision,evidence_id)
                     VALUES(?1,?2,?3,?4)",
                    rusqlite::params![target_scope, new_id, revision.revision, evidence_id],
                )?;
            }
        }
    }
    for edge in &bundle.edges {
        let mut source_id = node_ids
            .get(&edge.source_id)
            .ok_or_else(|| LkeError::Integrity("graph edge source map is incomplete".into()))?
            .clone();
        let mut target_id = node_ids
            .get(&edge.target_id)
            .ok_or_else(|| LkeError::Integrity("graph edge target map is incomplete".into()))?
            .clone();
        if edge.relation == "relates_to" && source_id > target_id {
            std::mem::swap(&mut source_id, &mut target_id);
        }
        let edge_id = Uuid::new_v4().to_string();
        transaction.execute(
            "INSERT INTO edges(id,scope_id,source_id,target_id,relation,created_at)
             VALUES(?1,?2,?3,?4,?5,?6)",
            rusqlite::params![
                edge_id,
                target_scope,
                source_id,
                target_id,
                edge.relation,
                at
            ],
        )?;
        for evidence in &edge.evidence {
            let evidence_id = Uuid::new_v4().to_string();
            transaction.execute(
                "INSERT INTO evidence(id,scope_id,source_ref,created_at)
                 VALUES(?1,?2,?3,?4)",
                rusqlite::params![evidence_id, target_scope, evidence.source_ref, at],
            )?;
            transaction.execute(
                "INSERT INTO edge_evidence(scope_id,edge_id,evidence_id)
                 VALUES(?1,?2,?3)",
                rusqlite::params![target_scope, edge_id, evidence_id],
            )?;
        }
    }
    for conflict in &bundle.conflicts {
        let node_id = node_ids
            .get(&conflict.node_id)
            .ok_or_else(|| LkeError::Integrity("graph conflict node map is incomplete".into()))?;
        let evidence_id = Uuid::new_v4().to_string();
        transaction.execute(
            "INSERT INTO evidence(id,scope_id,source_ref,created_at)
             VALUES(?1,?2,?3,?4)",
            rusqlite::params![evidence_id, target_scope, conflict.evidence.source_ref, at],
        )?;
        let conflict_id = Uuid::new_v4().to_string();
        let candidate_hash = sha(&serde_json::to_vec(&(
            &conflict.candidate_title,
            &conflict.candidate_content,
        ))?);
        transaction.execute(
            "INSERT INTO conflicts(
                conflict_id,scope_id,node_id,base_revision,candidate_title,
                candidate_content,candidate_sha256,evidence_id,reported_by,state,
                resolution_revision,resolution_note,created_at,resolved_at
             ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'open',NULL,NULL,?10,NULL)",
            rusqlite::params![
                conflict_id,
                target_scope,
                node_id,
                conflict.base_revision,
                conflict.candidate_title,
                conflict.candidate_content,
                candidate_hash,
                evidence_id,
                conflict.reported_by,
                at
            ],
        )?;
    }
    audit(
        &transaction,
        target_scope,
        "graph.import",
        target_scope,
        at,
        &serde_json::json!({
            "nodes":bundle.nodes.len(),
            "edges":bundle.edges.len(),
            "open_conflicts":bundle.conflicts.len(),
            "source_plane":bundle.source_plane,
            "schema_version":bundle.schema_version
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(GraphImportResult {
        plan,
        backup_path: backup_path.to_string_lossy().to_string(),
    })
}

pub fn dashboard_graph_page(
    p: &DataPaths,
    scope_id: &str,
    offset: usize,
    limit: usize,
) -> Result<DashboardGraphPage, LkeError> {
    if scope_id.trim().is_empty() || offset > 1_000_000 || !(1..=200).contains(&limit) {
        return Err(LkeError::Input(
            "graph offset must be at most 1,000,000 and limit 1–200".into(),
        ));
    }
    let connection = open(&p.database())?;
    let total_nodes: i64 = connection.query_row(
        "SELECT count(*) FROM nodes n
         JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
         WHERE n.scope_id=?1 AND r.state IN('active','draft','disputed','archived')",
        [scope_id],
        |row| row.get(0),
    )?;
    let mut nodes = {
        let mut statement = connection.prepare(
            "SELECT n.id,n.canonical_key,r.revision,r.title,r.state
             FROM nodes n
             JOIN node_revisions r
               ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
             WHERE n.scope_id=?1 AND r.state IN('active','draft','disputed','archived')
             ORDER BY n.canonical_key COLLATE NOCASE,n.id
             LIMIT ?2 OFFSET ?3",
        )?;
        let rows = statement.query_map(
            rusqlite::params![scope_id, limit as i64 + 1, offset as i64],
            |row| {
                Ok(DashboardNode {
                    id: row.get(0)?,
                    key: row.get(1)?,
                    revision: row.get(2)?,
                    title: row.get(3)?,
                    status: row.get(4)?,
                })
            },
        )?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let node_overflow = nodes.len() > limit;
    if node_overflow {
        nodes.truncate(limit);
    }
    let edge_limit = limit.saturating_mul(2).min(400);
    let mut edges = {
        let mut statement = connection.prepare(
            "WITH page_ids AS (
                SELECT n.id
                FROM nodes n
                JOIN node_revisions r
                  ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
                WHERE n.scope_id=?1 AND r.state IN('active','draft','disputed','archived')
                ORDER BY n.canonical_key COLLATE NOCASE,n.id
                LIMIT ?2 OFFSET ?3
             )
             SELECT e.id,e.source_id,e.target_id,e.relation,
                    (SELECT count(*) FROM edge_evidence ee
                     WHERE ee.scope_id=e.scope_id AND ee.edge_id=e.id)
             FROM edges e
             WHERE e.scope_id=?1
               AND e.source_id IN(SELECT id FROM page_ids)
               AND e.target_id IN(SELECT id FROM page_ids)
             ORDER BY e.created_at DESC,e.id
             LIMIT ?4",
        )?;
        let rows = statement.query_map(
            rusqlite::params![scope_id, limit as i64, offset as i64, edge_limit as i64 + 1],
            |row| {
                Ok(DashboardEdge {
                    id: row.get(0)?,
                    source_id: row.get(1)?,
                    target_id: row.get(2)?,
                    relation: row.get(3)?,
                    evidence_count: row.get(4)?,
                })
            },
        )?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let edge_overflow = edges.len() > edge_limit;
    if edge_overflow {
        edges.truncate(edge_limit);
    }
    let next_offset = if (offset as i64).saturating_add(nodes.len() as i64) < total_nodes {
        Some(offset.saturating_add(nodes.len()))
    } else {
        None
    };
    Ok(DashboardGraphPage {
        scope_id: scope_id.into(),
        nodes,
        edges,
        total_nodes,
        offset,
        next_offset,
        truncated: node_overflow || edge_overflow,
    })
}

pub fn node_revisions(
    p: &DataPaths,
    scope_id: &str,
    node_id: &str,
    limit: usize,
) -> Result<Vec<RevisionEntry>, LkeError> {
    if scope_id.trim().is_empty() || node_id.trim().is_empty() || !(1..=20).contains(&limit) {
        return Err(LkeError::Input("revision limit must be 1–20".into()));
    }
    let connection = open(&p.database())?;
    let rows = {
        let mut statement = connection.prepare(
            "SELECT revision,title,content,state,verification,created_at
             FROM node_revisions
             WHERE scope_id=?1 AND node_id=?2
             ORDER BY revision DESC LIMIT ?3",
        )?;
        let rows =
            statement.query_map(rusqlite::params![scope_id, node_id, limit as i64], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let mut revisions = Vec::with_capacity(rows.len());
    for (revision, title, content, status, verification, created_at) in rows {
        let sources = memory_details(p, scope_id, node_id, revision)?.sources;
        revisions.push(RevisionEntry {
            revision,
            title,
            content,
            status,
            verification,
            created_at,
            sources,
        });
    }
    Ok(revisions)
}


pub fn neighbors(
    p: &DataPaths,
    scope_id: &str,
    root_id: &str,
    max_depth: usize,
    limit: usize,
) -> Result<Vec<GraphNeighbor>, LkeError> {
    if scope_id.trim().is_empty()
        || root_id.trim().is_empty()
        || !(1..=3).contains(&max_depth)
        || !(1..=50).contains(&limit)
    {
        return Err(LkeError::Input(
            "graph depth must be 1–3 and limit must be 1–50".into(),
        ));
    }
    let connection = open(&p.database())?;
    let root_id = resolve_node_redirect(&connection, scope_id, root_id)?;
    let root_exists: i64 = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM nodes WHERE scope_id=?1 AND id=?2)",
        rusqlite::params![scope_id, root_id],
        |row| row.get(0),
    )?;
    if root_exists != 1 {
        return Err(LkeError::NotFound("graph root not found".into()));
    }
    let mut queue = VecDeque::from([(root_id.clone(), 0_usize)]);
    let mut seen_nodes = HashSet::from([root_id.clone()]);
    let mut seen_edges = HashSet::new();
    let mut output = Vec::new();
    while let Some((current_id, current_depth)) = queue.pop_front() {
        if current_depth >= max_depth || output.len() >= limit {
            continue;
        }
        let edges = {
            let mut statement = connection.prepare(
                "SELECT id,source_id,target_id,relation
                 FROM edges
                 WHERE scope_id=?1 AND (source_id=?2 OR target_id=?2)
                 ORDER BY created_at DESC,id
                 LIMIT ?3",
            )?;
            let rows = statement.query_map(
                rusqlite::params![scope_id, current_id, limit as i64],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        for (edge_id, source_id, target_id, relation) in edges {
            if output.len() >= limit || !seen_edges.insert(edge_id.clone()) {
                continue;
            }
            let (neighbor_id, direction) = if source_id == current_id {
                (target_id, "outgoing")
            } else {
                (source_id, "incoming")
            };
            if neighbor_id == current_id {
                continue;
            }
            let node = connection
                .query_row(
                    "SELECT n.id,n.scope_id,n.canonical_key,r.revision,r.title,r.content,r.state
                     FROM nodes n
                     JOIN node_revisions r
                       ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
                     WHERE n.scope_id=?1 AND n.id=?2 AND r.state IN('active','disputed')",
                    rusqlite::params![scope_id, neighbor_id],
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
                .optional()?;
            let Some(node) = node else {
                continue;
            };
            let evidence_rows = {
                let mut statement = connection.prepare(
                    "SELECT evidence.source_ref
                     FROM edge_evidence
                     JOIN evidence
                       ON evidence.scope_id=edge_evidence.scope_id
                      AND evidence.id=edge_evidence.evidence_id
                     WHERE edge_evidence.scope_id=?1 AND edge_evidence.edge_id=?2
                     ORDER BY evidence.created_at,evidence.id LIMIT 20",
                )?;
                let rows = statement.query_map(rusqlite::params![scope_id, edge_id], |row| {
                    row.get::<_, String>(0)
                })?;
                rows.collect::<Result<Vec<_>, _>>()?
            };
            let evidence_refs = evidence_rows
                .into_iter()
                .filter(|reference| safe_evidence_ref(reference))
                .collect();
            output.push(GraphNeighbor {
                edge_id,
                relation,
                direction: direction.into(),
                depth: current_depth + 1,
                node: node.clone(),
                evidence_refs,
            });
            if current_depth + 1 < max_depth && seen_nodes.insert(neighbor_id.clone()) {
                queue.push_back((neighbor_id, current_depth + 1));
            }
        }
    }
    Ok(output)
}


pub(crate) fn graph_merge_snapshot(
    connection: &Connection,
    scope_id: &str,
    source_id: &str,
    target_id: &str,
) -> Result<GraphMergeSnapshot, LkeError> {
    let node_rows = {
        let mut statement = connection.prepare(
            "SELECT id,canonical_key,node_type FROM nodes
             WHERE scope_id=?1 AND id IN(?2,?3) ORDER BY id",
        )?;
        let rows =
            statement.query_map(rusqlite::params![scope_id, source_id, target_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    if node_rows.len() != 2 {
        return Err(LkeError::NotFound("merge node not found".into()));
    }
    let mut nodes = Vec::with_capacity(2);
    for (id, canonical_key, node_type) in node_rows {
        let revisions = {
            let mut statement = connection.prepare(
                "SELECT revision,title,content_sha256,verification,state,is_current
                 FROM node_revisions WHERE scope_id=?1 AND node_id=?2 ORDER BY revision",
            )?;
            let rows = statement.query_map(rusqlite::params![scope_id, id], |row| {
                Ok(GraphMergeRevisionSnapshot {
                    revision: row.get(0)?,
                    title: row.get(1)?,
                    content_sha256: row.get(2)?,
                    verification: row.get(3)?,
                    state: row.get(4)?,
                    is_current: row.get::<_, i64>(5)? != 0,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let revision_evidence = {
            let mut statement = connection.prepare(
                "SELECT revision,evidence_id FROM revision_evidence
                 WHERE scope_id=?1 AND node_id=?2 ORDER BY revision,evidence_id",
            )?;
            let rows = statement.query_map(rusqlite::params![scope_id, id], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let pin = connection
            .query_row(
                "SELECT pinned_at,reason,created_by FROM memory_pins
                 WHERE scope_id=?1 AND node_id=?2",
                rusqlite::params![scope_id, id],
                |row| {
                    Ok(GraphMergePinSnapshot {
                        pinned_at: row.get(0)?,
                        reason: row.get(1)?,
                        created_by: row.get(2)?,
                    })
                },
            )
            .optional()?;
        nodes.push(GraphMergeNodeSnapshot {
            id,
            canonical_key,
            node_type,
            revisions,
            revision_evidence,
            pin,
        });
    }
    let edge_rows = {
        let mut statement = connection.prepare(
            "SELECT id,source_id,target_id,relation,created_at FROM edges
             WHERE scope_id=?1 AND (source_id IN(?2,?3) OR target_id IN(?2,?3))
             ORDER BY id LIMIT 10001",
        )?;
        let rows =
            statement.query_map(rusqlite::params![scope_id, source_id, target_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    if edge_rows.len() > 10_000 {
        return Err(LkeError::Quota(
            "graph merge undo snapshot exceeds 10,000 connected edges".into(),
        ));
    }
    let edge_evidence_rows = {
        let mut statement = connection.prepare(
            "SELECT ee.edge_id,ee.evidence_id FROM edge_evidence ee
             JOIN edges e ON e.scope_id=ee.scope_id AND e.id=ee.edge_id
             WHERE e.scope_id=?1
               AND (e.source_id IN(?2,?3) OR e.target_id IN(?2,?3))
             ORDER BY ee.edge_id,ee.evidence_id LIMIT 100001",
        )?;
        let rows = statement
            .query_map(rusqlite::params![scope_id, source_id, target_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    if edge_evidence_rows.len() > 100_000 {
        return Err(LkeError::Quota(
            "graph merge undo snapshot exceeds 100,000 edge evidence links".into(),
        ));
    }
    let mut evidence_by_edge = BTreeMap::<String, Vec<String>>::new();
    for (edge_id, evidence_id) in edge_evidence_rows {
        evidence_by_edge
            .entry(edge_id)
            .or_default()
            .push(evidence_id);
    }
    let edges = edge_rows
        .into_iter()
        .map(
            |(id, source_id, target_id, relation, created_at)| GraphMergeEdgeSnapshot {
                evidence_ids: evidence_by_edge.remove(&id).unwrap_or_default(),
                id,
                source_id,
                target_id,
                relation,
                created_at,
            },
        )
        .collect();
    Ok(GraphMergeSnapshot { nodes, edges })
}
pub(crate) fn graph_merge_snapshot_hash(snapshot: &GraphMergeSnapshot) -> Result<String, LkeError> {
    Ok(sha(&serde_json::to_vec(snapshot)?))
}

pub(crate) fn exact_duplicate_hash(
    connection: &Connection,
    scope_id: &str,
    source_id: &str,
    target_id: &str,
) -> Result<String, LkeError> {
    if source_id.trim().is_empty() || target_id.trim().is_empty() || source_id == target_id {
        return Err(LkeError::Input("invalid exact-duplicate merge pair".into()));
    }
    let plane: Option<String> = connection
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    let plane = plane.ok_or_else(|| LkeError::NotFound("scope not found".into()))?;
    if plane == "master" {
        return Err(LkeError::Conflict(
            "memory graph merge is unavailable for Master".into(),
        ));
    }
    let nodes = {
        let mut statement = connection.prepare(
            "SELECT n.id,n.canonical_key,n.node_type,r.revision,r.title,r.content_sha256,r.state,r.verification
             FROM nodes n JOIN node_revisions r
               ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
             WHERE n.scope_id=?1 AND n.id IN(?2,?3) ORDER BY n.id",
        )?;
        let rows =
            statement.query_map(rusqlite::params![scope_id, source_id, target_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                ))
            })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    if nodes.len() != 2 {
        return Err(LkeError::NotFound("merge candidate not found".into()));
    }
    if nodes[0].2 != nodes[1].2
        || nodes[0].4 != nodes[1].4
        || nodes[0].5 != nodes[1].5
        || nodes[0].7 != nodes[1].7
        || nodes.iter().any(|node| node.6 != "active")
    {
        return Err(LkeError::Conflict(
            "nodes are no longer exact active duplicates".into(),
        ));
    }
    let blocked: i64 = connection.query_row(
        "SELECT
          EXISTS(SELECT 1 FROM node_redirects WHERE scope_id=?1 AND
                 (source_id IN(?2,?3) OR target_id IN(?2,?3)))
          OR EXISTS(SELECT 1 FROM conflicts WHERE scope_id=?1 AND node_id IN(?2,?3) AND state='open')
          OR EXISTS(SELECT 1 FROM compaction_plans WHERE scope_id=?1 AND node_id IN(?2,?3) AND state='proposed')",
        rusqlite::params![scope_id,source_id,target_id],
        |row| row.get(0),
    )?;
    if blocked != 0 {
        return Err(LkeError::Conflict(
            "merge candidate has an active redirect, open conflict, or pending compaction".into(),
        ));
    }
    let edges = {
        let mut statement = connection.prepare(
            "SELECT id,source_id,target_id,relation FROM edges
             WHERE scope_id=?1 AND (source_id IN(?2,?3) OR target_id IN(?2,?3))
             ORDER BY id",
        )?;
        let rows =
            statement.query_map(rusqlite::params![scope_id, source_id, target_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let edge_evidence = {
        let mut statement = connection.prepare(
            "SELECT edge_id,evidence_id FROM edge_evidence
             WHERE scope_id=?1 AND edge_id IN(
               SELECT id FROM edges WHERE scope_id=?1 AND
                 (source_id IN(?2,?3) OR target_id IN(?2,?3)))
             ORDER BY edge_id,evidence_id",
        )?;
        let rows = statement
            .query_map(rusqlite::params![scope_id, source_id, target_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let revision_evidence = {
        let mut statement = connection.prepare(
            "SELECT node_id,revision,evidence_id FROM revision_evidence
             WHERE scope_id=?1 AND node_id IN(?2,?3) ORDER BY node_id,revision,evidence_id",
        )?;
        let rows =
            statement.query_map(rusqlite::params![scope_id, source_id, target_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let pins = {
        let mut statement = connection.prepare(
            "SELECT node_id,pinned_at,reason,created_by FROM memory_pins
             WHERE scope_id=?1 AND node_id IN(?2,?3) ORDER BY node_id",
        )?;
        let rows =
            statement.query_map(rusqlite::params![scope_id, source_id, target_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let payload = serde_json::json!({
        "scope_id":scope_id,"nodes":nodes,"edges":edges,
        "edge_evidence":edge_evidence,"revision_evidence":revision_evidence,"pins":pins
    });
    Ok(sha(&serde_json::to_vec(&payload)?))
}

pub fn list_graph_merge_undos(
    p: &DataPaths,
    scope_id: &str,
    limit: usize,
) -> Result<Vec<serde_json::Value>, LkeError> {
    if scope_id.trim().is_empty() || !(1..=100).contains(&limit) {
        return Err(LkeError::Input("invalid graph merge undo query".into()));
    }
    let connection = open(&p.database())?;
    let plane: Option<String> = connection
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    if plane.as_deref() == Some("master") {
        return Err(LkeError::Conflict(
            "Master graph merge undo is unavailable".into(),
        ));
    }
    if plane.is_none() {
        return Err(LkeError::NotFound("scope not found".into()));
    }
    let mut statement = connection.prepare(
        "SELECT merge_id,source_id,target_id,post_hash,created_at
         FROM graph_merge_undo WHERE scope_id=?1 AND state='available'
         ORDER BY created_at DESC,merge_id DESC LIMIT ?2",
    )?;
    let rows = statement.query_map(rusqlite::params![scope_id, limit as i64], |row| {
        let merge_id: String = row.get(0)?;
        Ok(serde_json::json!({
            "merge_id":merge_id,
            "source_id":row.get::<_,String>(1)?,
            "target_id":row.get::<_,String>(2)?,
            "expected_hash":row.get::<_,String>(3)?,
            "created_at":row.get::<_,i64>(4)?,
            "confirmation_phrase":format!("UNDO MERGE {merge_id}")
        }))
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(LkeError::from)
}
pub fn undo_exact_duplicate_merge_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    merge_id: &str,
    expected_hash: &str,
    confirmation: &str,
) -> Result<serde_json::Value, LkeError> {
    if expected_hash.len() != 64 || !expected_hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(LkeError::Input("invalid graph merge undo hash".into()));
    }
    if confirmation != format!("UNDO MERGE {merge_id}") {
        return Err(LkeError::Input(
            "graph merge undo confirmation phrase does not match".into(),
        ));
    }
    let (source_id, target_id, initial_snapshot, stored_hash): (String, String, String, String) = {
        let connection = open(&p.database())?;
        connection
            .query_row(
                "SELECT source_id,target_id,snapshot_json,post_hash
             FROM graph_merge_undo WHERE scope_id=?1 AND merge_id=?2 AND state='available'",
                rusqlite::params![scope_id, merge_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?
            .ok_or_else(|| LkeError::NotFound("available graph merge undo was not found".into()))?
    };
    if stored_hash != expected_hash {
        return Err(LkeError::Conflict(
            "graph merge undo record changed; refresh the undo list".into(),
        ));
    }
    let pre_snapshot: GraphMergeSnapshot = serde_json::from_str(&initial_snapshot)?;
    let live_snapshot = {
        let connection = open(&p.database())?;
        graph_merge_snapshot(&connection, scope_id, &source_id, &target_id)?
    };
    if graph_merge_snapshot_hash(&live_snapshot)? != expected_hash {
        return Err(LkeError::Conflict(
            "graph changed after the merge; undo is no longer safe".into(),
        ));
    }
    let backup_path = p
        .backups
        .join(format!("lke-before-merge-undo-{}.sqlite3", Uuid::new_v4()));
    let backup_path_text = backup_path
        .to_str()
        .ok_or_else(|| LkeError::Input("backup path is not valid Unicode".into()))?;
    let backup_file = backup(p, Some(backup_path_text))?;
    let backup_name = backup_file
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current: (String, String, String, String) = transaction
        .query_row(
            "SELECT source_id,target_id,snapshot_json,post_hash
         FROM graph_merge_undo WHERE scope_id=?1 AND merge_id=?2 AND state='available'",
            rusqlite::params![scope_id, merge_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| LkeError::Conflict("graph merge undo was already used".into()))?;
    if current.0 != source_id
        || current.1 != target_id
        || current.2 != initial_snapshot
        || current.3 != expected_hash
    {
        return Err(LkeError::Conflict(
            "graph merge undo record changed during backup".into(),
        ));
    }
    let current_snapshot = graph_merge_snapshot(&transaction, scope_id, &source_id, &target_id)?;
    if graph_merge_snapshot_hash(&current_snapshot)? != expected_hash {
        return Err(LkeError::Conflict(
            "graph changed while creating the undo backup; undo is no longer safe".into(),
        ));
    }
    let redirect_target: Option<String> = transaction
        .query_row(
            "SELECT target_id FROM node_redirects WHERE scope_id=?1 AND source_id=?2",
            rusqlite::params![scope_id, source_id],
            |row| row.get(0),
        )
        .optional()?;
    if redirect_target.as_deref() != Some(target_id.as_str()) {
        return Err(LkeError::Conflict(
            "source redirect changed after the graph merge".into(),
        ));
    }
    transaction.execute(
        "DELETE FROM edge_evidence WHERE scope_id=?1 AND edge_id IN(
            SELECT id FROM edges WHERE scope_id=?1
            AND (source_id IN(?2,?3) OR target_id IN(?2,?3)))",
        rusqlite::params![scope_id, source_id, target_id],
    )?;
    transaction.execute(
        "DELETE FROM edges WHERE scope_id=?1
         AND (source_id IN(?2,?3) OR target_id IN(?2,?3))",
        rusqlite::params![scope_id, source_id, target_id],
    )?;
    for edge in &pre_snapshot.edges {
        transaction.execute(
            "INSERT INTO edges(id,scope_id,source_id,target_id,relation,created_at)
             VALUES(?1,?2,?3,?4,?5,?6)",
            rusqlite::params![
                edge.id,
                scope_id,
                edge.source_id,
                edge.target_id,
                edge.relation,
                edge.created_at
            ],
        )?;
        for evidence_id in &edge.evidence_ids {
            transaction.execute(
                "INSERT INTO edge_evidence(scope_id,edge_id,evidence_id) VALUES(?1,?2,?3)",
                rusqlite::params![scope_id, edge.id, evidence_id],
            )?;
        }
    }
    transaction.execute(
        "DELETE FROM revision_evidence WHERE scope_id=?1 AND node_id IN(?2,?3)",
        rusqlite::params![scope_id, source_id, target_id],
    )?;
    for node in &pre_snapshot.nodes {
        let live_revision_count: i64 = transaction.query_row(
            "SELECT count(*) FROM node_revisions WHERE scope_id=?1 AND node_id=?2",
            rusqlite::params![scope_id, node.id],
            |row| row.get(0),
        )?;
        if live_revision_count as usize != node.revisions.len() {
            return Err(LkeError::Conflict(
                "graph revisions changed after the merge; undo is no longer safe".into(),
            ));
        }
        for revision in &node.revisions {
            let changed = transaction.execute(
                "UPDATE node_revisions SET state=?7,is_current=?8
                 WHERE scope_id=?1 AND node_id=?2 AND revision=?3
                   AND title=?4 AND content_sha256=?5 AND verification=?6",
                rusqlite::params![
                    scope_id,
                    node.id,
                    revision.revision,
                    revision.title,
                    revision.content_sha256,
                    revision.verification,
                    revision.state,
                    if revision.is_current { 1_i64 } else { 0_i64 }
                ],
            )?;
            if changed != 1 {
                return Err(LkeError::Conflict(
                    "a graph revision needed for undo changed or no longer exists".into(),
                ));
            }
        }
        for (revision, evidence_id) in &node.revision_evidence {
            transaction.execute(
                "INSERT INTO revision_evidence(scope_id,node_id,revision,evidence_id)
                 VALUES(?1,?2,?3,?4)",
                rusqlite::params![scope_id, node.id, revision, evidence_id],
            )?;
        }
    }
    transaction.execute(
        "DELETE FROM memory_pins WHERE scope_id=?1 AND node_id IN(?2,?3)",
        rusqlite::params![scope_id, source_id, target_id],
    )?;
    for node in &pre_snapshot.nodes {
        if let Some(pin) = &node.pin {
            transaction.execute(
                "INSERT INTO memory_pins(scope_id,node_id,pinned_at,reason,created_by)
                 VALUES(?1,?2,?3,?4,?5)",
                rusqlite::params![scope_id, node.id, pin.pinned_at, pin.reason, pin.created_by],
            )?;
        }
    }
    let deleted_redirect = transaction.execute(
        "DELETE FROM node_redirects WHERE scope_id=?1 AND source_id=?2 AND target_id=?3",
        rusqlite::params![scope_id, source_id, target_id],
    )?;
    if deleted_redirect != 1 {
        return Err(LkeError::Conflict(
            "source redirect changed during undo".into(),
        ));
    }
    let at = now()?;
    let changed = transaction.execute(
        "UPDATE graph_merge_undo SET state='undone',undone_at=?3,snapshot_json='{}'
         WHERE scope_id=?1 AND merge_id=?2 AND state='available' AND post_hash=?4",
        rusqlite::params![scope_id, merge_id, at, expected_hash],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "graph merge undo compare-and-swap failed".into(),
        ));
    }
    audit(
        &transaction,
        scope_id,
        "graph.merge_exact.undo",
        merge_id,
        at,
        &serde_json::json!({
            "merge_id":merge_id,"source_id":source_id,"target_id":target_id,
            "backup":backup_name
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "scope_id":scope_id,"merge_id":merge_id,"source_id":source_id,
        "target_id":target_id,"state":"undone",
        "backup_file":backup_file.to_string_lossy(),
        "backup_contains_pre_undo_data":true,"undone_at":at
    }))
}

#[derive(Debug)]
struct SimilarityCandidateNode {
    id: String,
    key: String,
    node_type: String,
    title: String,
    content: String,
    revision: i64,
    content_sha256: String,
    verification: String,
    title_tokens: BTreeSet<String>,
    content_tokens: BTreeSet<String>,
}
pub(crate) fn similarity_tokens(text: &str) -> BTreeSet<String> {
    const STOP_WORDS: &[&str] = &[
        "and", "are", "for", "from", "into", "the", "this", "that", "with", "dan", "dari",
        "dengan", "untuk", "yang", "pada", "atau",
    ];
    text.split(|character: char| !character.is_alphanumeric())
        .map(|token| {
            token
                .chars()
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .filter(|token| token.chars().count() >= 3 && !STOP_WORDS.contains(&token.as_str()))
        .take(128)
        .collect()
}
pub(crate) fn token_jaccard(left: &BTreeSet<String>, right: &BTreeSet<String>) -> f64 {
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    let intersection = left.intersection(right).count() as f64;
    let union = left.union(right).count() as f64;
    intersection / union
}
pub(crate) fn text_excerpt(text: &str, maximum_chars: usize) -> String {
    text.chars().take(maximum_chars).collect()
}
pub fn text_similarity_candidates(
    p: &DataPaths,
    scope_id: &str,
    limit: usize,
) -> Result<serde_json::Value, LkeError> {
    if scope_id.trim().is_empty() || !(1..=50).contains(&limit) {
        return Err(LkeError::Input("invalid similarity candidate query".into()));
    }
    let connection = open(&p.database())?;
    let plane: Option<String> = connection
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    let plane = plane.ok_or_else(|| LkeError::NotFound("scope not found".into()))?;
    if plane == "master" {
        return Err(LkeError::Conflict(
            "project memory similarity review is unavailable for Master".into(),
        ));
    }
    let rows = {
        let mut statement = connection.prepare(
            "SELECT n.id,n.canonical_key,n.node_type,r.revision,r.title,r.content,r.content_sha256,r.verification
             FROM nodes n JOIN node_revisions r
               ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
             WHERE n.scope_id=?1 AND r.state='active'
               AND NOT EXISTS(SELECT 1 FROM node_redirects d
                 WHERE d.scope_id=n.scope_id AND (d.source_id=n.id OR d.target_id=n.id))
               AND NOT EXISTS(SELECT 1 FROM conflicts c
                 WHERE c.scope_id=n.scope_id AND c.node_id=n.id AND c.state='open')
               AND NOT EXISTS(SELECT 1 FROM compaction_plans cp
                 WHERE cp.scope_id=n.scope_id AND cp.node_id=n.id AND cp.state='proposed')
               AND NOT EXISTS(SELECT 1 FROM semantic_reviews sr
                 WHERE sr.scope_id=n.scope_id AND sr.state='open'
                   AND (sr.left_node_id=n.id OR sr.right_node_id=n.id))
             ORDER BY r.created_at DESC,n.id LIMIT 251",
        )?;
        let rows = statement.query_map([scope_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let truncated = rows.len() > 250;
    let nodes = rows
        .into_iter()
        .take(250)
        .map(
            |(id, key, node_type, revision, title, content, content_sha256, verification)| {
                SimilarityCandidateNode {
                    id,
                    key,
                    node_type,
                    revision,
                    title_tokens: similarity_tokens(&title),
                    content_tokens: similarity_tokens(&content),
                    title,
                    content,
                    content_sha256,
                    verification,
                }
            },
        )
        .collect::<Vec<_>>();
    let mut candidates = Vec::<(f64, serde_json::Value)>::new();
    for left in 0..nodes.len() {
        for right in left + 1..nodes.len() {
            let a = &nodes[left];
            let b = &nodes[right];
            if a.node_type != b.node_type
                || (a.title == b.title
                    && a.content_sha256 == b.content_sha256
                    && a.verification == b.verification)
            {
                continue;
            }
            let title_score = token_jaccard(&a.title_tokens, &b.title_tokens);
            let content_score = token_jaccard(&a.content_tokens, &b.content_tokens);
            let score = (title_score * 0.65) + (content_score * 0.35);
            if score < 0.35 {
                continue;
            }
            let shared = a
                .title_tokens
                .intersection(&b.title_tokens)
                .chain(a.content_tokens.intersection(&b.content_tokens))
                .cloned()
                .collect::<BTreeSet<_>>();
            let shared_tokens = shared.iter().take(12).cloned().collect::<Vec<_>>();
            let candidate = serde_json::json!({
                "source_id":&a.id,
                "source_key":&a.key,
                "source_title":&a.title,
                "source_revision":a.revision,
                "source_excerpt":text_excerpt(&a.content, 320),
                "target_id":&b.id,
                "target_key":&b.key,
                "target_title":&b.title,
                "target_revision":b.revision,
                "target_excerpt":text_excerpt(&b.content, 320),
                "node_type":&a.node_type,
                "score_percent":(score * 100.0).round() as u8,
                "shared_tokens":shared_tokens,
                "basis":format!(
                    "bounded local token overlap (title {:.0}% / content {:.0}%); heuristic only",
                    title_score * 100.0,
                    content_score * 100.0
                ),
                "read_only":true,
                "auto_merge":false,
                "review_required":true
            });
            candidates.push((score, candidate));
        }
    }
    candidates.sort_by(|(left_score, left), (right_score, right)| {
        right_score
            .total_cmp(left_score)
            .then_with(|| left["source_id"].as_str().cmp(&right["source_id"].as_str()))
            .then_with(|| left["target_id"].as_str().cmp(&right["target_id"].as_str()))
    });
    let candidates = candidates
        .into_iter()
        .take(limit)
        .map(|(_, candidate)| candidate)
        .collect::<Vec<_>>();
    Ok(serde_json::json!({
        "candidates":candidates,
        "scanned_nodes":nodes.len(),
        "truncated":truncated,
        "read_only":true,
        "auto_merge":false,
        "method":"local token overlap only; not an embedding, semantic verdict, or merge action"
    }))
}

pub fn exact_duplicate_merge_candidates(
    p: &DataPaths,
    scope_id: &str,
    limit: usize,
) -> Result<Vec<serde_json::Value>, LkeError> {
    if scope_id.trim().is_empty() || !(1..=50).contains(&limit) {
        return Err(LkeError::Input(
            "invalid exact-duplicate merge query".into(),
        ));
    }
    let connection = open(&p.database())?;
    let plane: Option<String> = connection
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    let plane = plane.ok_or_else(|| LkeError::NotFound("scope not found".into()))?;
    if plane == "master" {
        return Err(LkeError::Conflict(
            "memory graph merge is unavailable for Master".into(),
        ));
    }
    let candidates = {
        let mut statement = connection.prepare(
            "WITH current_nodes AS (
               SELECT n.id,n.canonical_key,n.node_type,r.title,r.content_sha256,r.verification,
                 min(n.id) OVER(PARTITION BY n.node_type,r.title,r.content_sha256,r.verification) AS target_id,
                 count(*) OVER(PARTITION BY n.node_type,r.title,r.content_sha256,r.verification) AS duplicate_count
               FROM nodes n JOIN node_revisions r
                 ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
               WHERE n.scope_id=?1 AND r.state='active'
                 AND NOT EXISTS(SELECT 1 FROM node_redirects d
                   WHERE d.scope_id=n.scope_id AND (d.source_id=n.id OR d.target_id=n.id))
                 AND NOT EXISTS(SELECT 1 FROM conflicts c
                   WHERE c.scope_id=n.scope_id AND c.node_id=n.id AND c.state='open')
                 AND NOT EXISTS(SELECT 1 FROM compaction_plans p
                   WHERE p.scope_id=n.scope_id AND p.node_id=n.id AND p.state='proposed')
             )
             SELECT source.id,source.canonical_key,target.id,target.canonical_key,
                    source.node_type,source.title,source.content_sha256,source.verification
             FROM current_nodes source
             JOIN current_nodes target ON target.id=source.target_id
             WHERE source.duplicate_count>1 AND source.id<>target.id
             ORDER BY source.title,source.id LIMIT ?2",
        )?;
        let rows = statement.query_map(rusqlite::params![scope_id, limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    candidates
        .into_iter()
        .map(
            |(source_id, source_key, target_id, target_key, node_type, title, content_sha256, verification)| {
                let expected_hash =
                    exact_duplicate_hash(&connection, scope_id, &source_id, &target_id)?;
                Ok(serde_json::json!({
                    "source_id":source_id,"source_key":source_key,
                    "target_id":target_id,"target_key":target_key,
                    "node_type":node_type,"title":title,"content_sha256":content_sha256,"verification":verification,
                    "expected_hash":expected_hash,
                    "confirmation_phrase":format!("MERGE {source_id} INTO {target_id}")
                }))
            },
        )
        .collect()
}

pub fn merge_exact_duplicate_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    source_id: &str,
    target_id: &str,
    expected_hash: &str,
    confirmation: &str,
) -> Result<serde_json::Value, LkeError> {
    if expected_hash.len() != 64 || !expected_hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(LkeError::Input("invalid graph merge hash".into()));
    }
    if confirmation != format!("MERGE {source_id} INTO {target_id}") {
        return Err(LkeError::Input(
            "graph merge confirmation phrase does not match".into(),
        ));
    }
    let connection = open(&p.database())?;
    let initial_hash = exact_duplicate_hash(&connection, scope_id, source_id, target_id)?;
    if initial_hash != expected_hash {
        return Err(LkeError::Conflict(
            "graph changed after the merge preview; refresh candidates".into(),
        ));
    }
    let initial_snapshot = graph_merge_snapshot(&connection, scope_id, source_id, target_id)?;
    if serde_json::to_vec(&initial_snapshot)?.len() > 4 * 1024 * 1024 {
        return Err(LkeError::Quota(
            "graph merge undo snapshot exceeds 4 MiB".into(),
        ));
    }
    drop(connection);
    let backup_path = p
        .backups
        .join(format!("lke-before-merge-{}.sqlite3", Uuid::new_v4()));
    let backup_path_text = backup_path
        .to_str()
        .ok_or_else(|| LkeError::Input("backup path is not valid Unicode".into()))?;
    let backup_file = backup(p, Some(backup_path_text))?;
    let backup_name = backup_file
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current_hash = exact_duplicate_hash(&transaction, scope_id, source_id, target_id)?;
    if current_hash != expected_hash {
        return Err(LkeError::Conflict(
            "graph changed while creating the backup; refresh candidates".into(),
        ));
    }
    let pre_merge_snapshot = graph_merge_snapshot(&transaction, scope_id, source_id, target_id)?;
    let snapshot_json = serde_json::to_string(&pre_merge_snapshot)?;
    if snapshot_json.len() > 4 * 1024 * 1024 {
        return Err(LkeError::Quota(
            "graph merge undo snapshot exceeds 4 MiB".into(),
        ));
    }
    let available_undos: i64 = transaction.query_row(
        "SELECT count(*) FROM graph_merge_undo WHERE scope_id=?1 AND state='available'",
        [scope_id],
        |row| row.get(0),
    )?;
    if available_undos >= 100 {
        return Err(LkeError::Quota(
            "100 graph merge undos are already available in this scope".into(),
        ));
    }
    let (source_revision, target_revision): (i64, i64) = transaction.query_row(
        "SELECT max(CASE WHEN node_id=?2 THEN revision END),
                max(CASE WHEN node_id=?3 THEN revision END)
         FROM node_revisions WHERE scope_id=?1 AND is_current=1 AND node_id IN(?2,?3)",
        rusqlite::params![scope_id, source_id, target_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    transaction.execute(
        "INSERT OR IGNORE INTO revision_evidence(scope_id,node_id,revision,evidence_id)
         SELECT scope_id,?3,?4,evidence_id FROM revision_evidence
         WHERE scope_id=?1 AND node_id=?2 AND revision=?5",
        rusqlite::params![
            scope_id,
            source_id,
            target_id,
            target_revision,
            source_revision
        ],
    )?;
    let edge_rows = {
        let mut statement = transaction.prepare(
            "SELECT id,source_id,target_id,relation FROM edges
             WHERE scope_id=?1 AND (source_id=?2 OR target_id=?2) ORDER BY id",
        )?;
        let rows = statement.query_map(rusqlite::params![scope_id, source_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let mut moved_edges = 0_i64;
    let mut removed_self_edges = 0_i64;
    for (edge_id, old_source, old_target, relation) in edge_rows {
        let new_source = if old_source == source_id {
            target_id
        } else {
            &old_source
        };
        let new_target = if old_target == source_id {
            target_id
        } else {
            &old_target
        };
        if new_source == new_target && relation != "relates_to" {
            transaction.execute(
                "INSERT OR IGNORE INTO revision_evidence(scope_id,node_id,revision,evidence_id)
                 SELECT scope_id,?3,?4,evidence_id FROM edge_evidence
                 WHERE scope_id=?1 AND edge_id=?2",
                rusqlite::params![scope_id, edge_id, target_id, target_revision],
            )?;
            transaction.execute(
                "DELETE FROM edge_evidence WHERE scope_id=?1 AND edge_id=?2",
                rusqlite::params![scope_id, edge_id],
            )?;
            transaction.execute(
                "DELETE FROM edges WHERE scope_id=?1 AND id=?2",
                rusqlite::params![scope_id, edge_id],
            )?;
            removed_self_edges += 1;
            continue;
        }
        let duplicate: Option<String> = transaction
            .query_row(
                "SELECT id FROM edges WHERE scope_id=?1 AND source_id=?2 AND target_id=?3
             AND relation=?4 AND id<>?5",
                rusqlite::params![scope_id, new_source, new_target, relation, edge_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(existing_edge) = duplicate {
            transaction.execute(
                "INSERT OR IGNORE INTO edge_evidence(scope_id,edge_id,evidence_id)
                 SELECT scope_id,?3,evidence_id FROM edge_evidence
                 WHERE scope_id=?1 AND edge_id=?2",
                rusqlite::params![scope_id, edge_id, existing_edge],
            )?;
            transaction.execute(
                "DELETE FROM edge_evidence WHERE scope_id=?1 AND edge_id=?2",
                rusqlite::params![scope_id, edge_id],
            )?;
            transaction.execute(
                "DELETE FROM edges WHERE scope_id=?1 AND id=?2",
                rusqlite::params![scope_id, edge_id],
            )?;
        } else {
            transaction.execute(
                "UPDATE edges SET source_id=?3,target_id=?4 WHERE scope_id=?1 AND id=?2",
                rusqlite::params![scope_id, edge_id, new_source, new_target],
            )?;
        }
        moved_edges += 1;
    }
    transaction.execute(
        "INSERT INTO memory_pins(scope_id,node_id,pinned_at,reason,created_by)
         SELECT scope_id,?3,pinned_at,reason,created_by FROM memory_pins
         WHERE scope_id=?1 AND node_id=?2
         ON CONFLICT(scope_id,node_id) DO UPDATE SET
           reason=substr(memory_pins.reason || '; merged pin: ' || excluded.reason,1,512)",
        rusqlite::params![scope_id, source_id, target_id],
    )?;
    transaction.execute(
        "DELETE FROM memory_pins WHERE scope_id=?1 AND node_id=?2",
        rusqlite::params![scope_id, source_id],
    )?;
    let archived = transaction.execute(
        "UPDATE node_revisions SET state='archived',is_current=0
         WHERE scope_id=?1 AND node_id=?2 AND is_current=1 AND state='active'",
        rusqlite::params![scope_id, source_id],
    )?;
    if archived != 1 {
        return Err(LkeError::Conflict(
            "source node changed during graph merge".into(),
        ));
    }
    let at = now()?;
    transaction.execute(
        "INSERT INTO node_redirects(scope_id,source_id,target_id,created_at)
         VALUES(?1,?2,?3,?4)",
        rusqlite::params![scope_id, source_id, target_id, at],
    )?;
    let post_merge_snapshot = graph_merge_snapshot(&transaction, scope_id, source_id, target_id)?;
    let post_hash = graph_merge_snapshot_hash(&post_merge_snapshot)?;
    let merge_id = Uuid::new_v4().to_string();
    transaction.execute(
        "INSERT INTO graph_merge_undo(
            merge_id,scope_id,source_id,target_id,snapshot_json,post_hash,state,created_at,undone_at
         ) VALUES(?1,?2,?3,?4,?5,?6,'available',?7,NULL)",
        rusqlite::params![
            merge_id,
            scope_id,
            source_id,
            target_id,
            snapshot_json,
            post_hash,
            at
        ],
    )?;
    audit(
        &transaction,
        scope_id,
        "graph.merge_exact",
        source_id,
        at,
        &serde_json::json!({
            "source_id":source_id,"target_id":target_id,"merge_id":merge_id,
            "moved_edges":moved_edges,"removed_self_edges":removed_self_edges,
            "backup":backup_name
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "scope_id":scope_id,"source_id":source_id,"target_id":target_id,"merge_id":merge_id,
        "moved_edges":moved_edges,"removed_self_edges":removed_self_edges,
        "backup_file":backup_file.to_string_lossy(),
        "backup_contains_pre_merge_data":true,"created_at":at
    }))
}

