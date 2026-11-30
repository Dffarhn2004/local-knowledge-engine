use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, backup::Backup};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet, VecDeque},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;
const MIGRATION_1: &str = include_str!("../migrations/0001_initial.sql");
const MIGRATION_2: &str = include_str!("../migrations/0002_agents_sessions.sql");
const MIGRATION_3: &str = include_str!("../migrations/0003_conflicts.sql");
const MIGRATION_4: &str = include_str!("../migrations/0004_feedback_pins.sql");
const MIGRATION_5: &str = include_str!("../migrations/0005_compaction.sql");
const MIGRATION_6: &str = include_str!("../migrations/0006_retention.sql");
const MIGRATION_7: &str = include_str!("../migrations/0007_skill_feedback.sql");
const MIGRATION_8: &str = include_str!("../migrations/0008_master_import_quarantine.sql");
const MIGRATION_9: &str = include_str!("../migrations/0009_master_pack_lifecycle.sql");
const MIGRATION_10: &str = include_str!("../migrations/0010_master_pack_activation_history.sql");
const MIGRATION_11: &str = include_str!("../migrations/0011_node_redirects.sql");
const MIGRATION_12: &str = include_str!("../migrations/0012_project_skill_links.sql");
const MIGRATION_13: &str = include_str!("../migrations/0013_skill_feedback_task_type.sql");
const MIGRATION_14: &str = include_str!("../migrations/0014_master_skill_resources.sql");
const MIGRATION_15: &str = include_str!("../migrations/0015_graph_merge_undo.sql");
const MIGRATIONS: [(i64, &str); 15] = [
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
];
const LATEST_SCHEMA_VERSION: i64 = 15;
#[derive(Debug)]
pub struct Init {
    pub db: PathBuf,
    pub token: Option<String>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub scope: String,
    pub name: String,
    pub root: String,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Memory {
    pub id: String,
    pub scope: String,
    pub key: String,
    pub revision: i64,
    pub title: String,
    pub content: String,
    pub state: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Write {
    pub scope: String,
    pub key: String,
    pub kind: String,
    pub title: String,
    pub content: String,
    pub source_ref: String,
    pub expected_revision: Option<i64>,
    pub idempotency_key: String,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ScopeGrant {
    pub scope_id: String,
    pub can_read: bool,
    pub can_write: bool,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AgentAuth {
    pub agent_id: String,
    pub name: String,
    pub grants: Vec<ScopeGrant>,
}
pub struct IssuedAgent {
    pub agent_id: String,
    pub token: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MemoryDetails {
    pub node_type: String,
    pub verification: String,
    pub sources: Vec<String>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GraphNeighbor {
    pub edge_id: String,
    pub relation: String,
    pub direction: String,
    pub depth: usize,
    pub node: Memory,
    pub evidence_refs: Vec<String>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DashboardNode {
    pub id: String,
    pub key: String,
    pub revision: i64,
    pub title: String,
    pub status: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DashboardEdge {
    pub id: String,
    pub source_id: String,
    pub target_id: String,
    pub relation: String,
    pub evidence_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableGraphBundle {
    format: String,
    schema_version: u8,
    exported_at: i64,
    source_plane: String,
    nodes: Vec<PortableGraphNode>,
    edges: Vec<PortableGraphEdge>,
    conflicts: Vec<PortableGraphConflict>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableGraphNode {
    id: String,
    canonical_key: String,
    node_type: String,
    created_at: i64,
    revisions: Vec<PortableGraphRevision>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableGraphRevision {
    revision: i64,
    title: String,
    content: String,
    content_sha256: String,
    verification: String,
    state: String,
    created_at: i64,
    is_current: bool,
    evidence: Vec<PortableGraphEvidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableGraphEdge {
    id: String,
    source_id: String,
    target_id: String,
    relation: String,
    created_at: i64,
    evidence: Vec<PortableGraphEvidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableGraphConflict {
    node_id: String,
    base_revision: i64,
    candidate_title: String,
    candidate_content: String,
    evidence: PortableGraphEvidence,
    reported_by: String,
    created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableGraphEvidence {
    source_ref: String,
    created_at: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GraphImportPlan {
    pub target_scope: String,
    pub target_plane: String,
    pub source_plane: String,
    pub schema_version: u8,
    pub byte_count: usize,
    pub nodes: usize,
    pub revisions: usize,
    pub edges: usize,
    pub evidence_refs: usize,
    pub open_conflicts: usize,
    pub requires_owner_review: bool,
    pub conflicts: Vec<String>,
    pub can_apply: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GraphImportResult {
    pub plan: GraphImportPlan,
    pub backup_path: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DashboardGraphPage {
    pub scope_id: String,
    pub nodes: Vec<DashboardNode>,
    pub edges: Vec<DashboardEdge>,
    pub total_nodes: i64,
    pub offset: usize,
    pub next_offset: Option<usize>,
    pub truncated: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RevisionEntry {
    pub revision: i64,
    pub title: String,
    pub content: String,
    pub status: String,
    pub verification: String,
    pub created_at: i64,
    pub sources: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DashboardStats {
    pub projects: i64,
    pub active_nodes: i64,
    pub draft_nodes: i64,
    pub disputed_nodes: i64,
    pub archived_nodes: i64,
    pub edges: i64,
    pub active_agents: i64,
    pub pinned_nodes: i64,
    pub pending_compactions: i64,
    pub database_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct FeedbackWrite {
    pub scope_id: String,
    pub node_id: String,
    pub revision: i64,
    pub useful: bool,
    pub reason: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct FeedbackRecord {
    pub id: String,
    pub scope_id: String,
    pub node_id: String,
    pub revision: i64,
    pub useful: bool,
    pub reason: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct MemoryStats {
    pub scope_id: String,
    pub total_nodes: i64,
    pub active_nodes: i64,
    pub draft_nodes: i64,
    pub disputed_nodes: i64,
    pub archived_nodes: i64,
    pub edges: i64,
    pub open_conflicts: i64,
    pub pending_compactions: i64,
    pub pinned_nodes: i64,
    pub feedback_entries: i64,
    pub active_sessions: i64,
    pub scope_bytes: i64,
    pub global_used_bytes: i64,
    pub quota_bytes: i64,
}

#[derive(Debug, Clone)]
pub struct CompactionWrite {
    pub scope_id: String,
    pub node_id: String,
    pub expected_revision: i64,
    pub input_revisions: Vec<i64>,
    pub proposed_title: String,
    pub proposed_content: String,
    pub idempotency_key: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct CompactionPlan {
    pub id: String,
    pub scope_id: String,
    pub node_id: String,
    pub expected_revision: i64,
    pub input_revisions: Vec<i64>,
    pub proposed_title: String,
    pub proposed_content: String,
    pub expected_hash: String,
    pub state: String,
    pub expires_at: i64,
    pub created_at: i64,
    pub created_by: String,
}

#[derive(Debug)]
struct CompactionPlanRow {
    scope_id: String,
    node_id: String,
    expected_revision: i64,
    input_revisions_json: String,
    proposed_title: String,
    proposed_content: String,
    expected_hash: String,
    state: String,
    expires_at: i64,
    created_by: String,
    created_at: i64,
    plan_id: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct RetentionCandidate {
    pub node_id: String,
    pub revision: i64,
    pub content_sha256: String,
    pub revision_bytes: i64,
    pub created_at: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct RetentionPlan {
    pub id: String,
    pub scope_id: String,
    pub older_than_days: i64,
    pub keep_revisions: i64,
    pub candidate_count: i64,
    pub estimated_bytes: i64,
    pub truncated: bool,
    pub expected_hash: String,
    pub state: String,
    pub expires_at: i64,
    pub created_at: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct RetentionApplyResult {
    pub plan_id: String,
    pub deleted_revisions: i64,
    pub deleted_evidence: i64,
    pub estimated_bytes: i64,
    pub backup_file: Option<String>,
}

#[derive(Debug)]
struct RetentionPlanRow {
    scope_id: String,
    older_than_days: i64,
    keep_revisions: i64,
    cutoff_at: i64,
    candidates_json: String,
    truncated: bool,
    expected_hash: String,
    state: String,
    expires_at: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct CompactionOperation {
    pub id: String,
    pub plan_id: String,
    pub scope_id: String,
    pub node_id: String,
    pub previous_revision: i64,
    pub previous_state: String,
    pub new_revision: i64,
    pub created_at: i64,
    pub undone_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct ConflictWrite {
    pub scope_id: String,
    pub node_id: String,
    pub expected_revision: i64,
    pub candidate_title: String,
    pub candidate_content: String,
    pub evidence_ref: String,
    pub idempotency_key: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct ConflictRecord {
    pub id: String,
    pub scope_id: String,
    pub node_id: String,
    pub base_revision: i64,
    pub candidate_title: String,
    pub candidate_content: String,
    pub evidence_ref: String,
    pub reported_by: String,
    pub state: String,
    pub created_at: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct SessionRecord {
    pub id: String,
    pub scope_id: String,
    pub agent_id: String,
    pub goal: String,
    pub branch: Option<String>,
    pub commit_sha: Option<String>,
    pub status: String,
    pub latest_sequence: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct SessionCheckpoint {
    pub id: String,
    pub session_id: String,
    pub sequence: i64,
    pub created_at: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct Handover {
    pub id: String,
    pub session_id: String,
    pub summary: serde_json::Value,
    pub branch: Option<String>,
    pub commit_sha: Option<String>,
    pub state: String,
    pub created_at: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct SessionEnd {
    pub session_id: String,
    pub checkpoint_id: String,
    pub handover_id: String,
    pub sequence: i64,
    pub state: String,
    pub closed_at: i64,
}
#[derive(Debug, Clone)]
pub struct RelationWrite {
    pub scope: String,
    pub source: String,
    pub target: String,
    pub relation: String,
    pub source_ref: String,
    pub idempotency_key: String,
}

#[derive(Debug, Clone)]
pub struct SessionEndRequest {
    pub scope_id: String,
    pub session_id: String,
    pub expected_sequence: i64,
    pub summary: serde_json::Value,
    pub state: String,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MasterImportInput {
    pub schema_version: u8,
    pub pack_id: String,
    pub version: String,
    pub source_url: String,
    pub upstream_revision: String,
    pub source_path: String,
    pub license_identifier: String,
    pub license_text_sha256: Option<String>,
    pub skills: Vec<MasterImportSkill>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resources: Vec<MasterImportResource>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MasterImportSkill {
    pub id: String,
    pub title: String,
    pub description: String,
    pub content_markdown: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MasterImportResource {
    pub skill_id: String,
    pub resource_id: String,
    pub path: String,
    pub media_type: String,
    pub content_text: String,
}

type HandoverRow = (String, String, Option<String>, Option<String>, String, i64);
type MasterImportRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    String,
    String,
    String,
    i64,
    Option<i64>,
);
type MasterImportActivationRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
);

fn now() -> Result<i64, LkeError> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| LkeError::Integrity(e.to_string()))?
        .as_secs() as i64)
}
fn sha(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn open(p: &Path) -> Result<Connection, LkeError> {
    let c = Connection::open(p)?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.pragma_update(None, "foreign_keys", "ON")?;
    c.pragma_update(None, "journal_mode", "WAL")?;
    c.pragma_update(None, "synchronous", "FULL")?;
    Ok(c)
}
fn migrate(c: &mut Connection) -> Result<(), LkeError> {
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

fn sensitive(value: &str) -> bool {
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
fn safe_evidence_ref(value: &str) -> bool {
    let value = value.trim();
    let bytes = value.as_bytes();
    !value.is_empty()
        && !value.starts_with('/')
        && !value.starts_with('\\')
        && !Path::new(value).is_absolute()
        && !(bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
}
fn canonical_root(path: &str, label: &str) -> Result<String, LkeError> {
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
fn check_quota(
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
           +(SELECT COALESCE(sum(COALESCE(length(CAST(reason AS BLOB)),0)+COALESCE(length(CAST(evidence_ref AS BLOB)),0)),0) FROM skill_feedback)+(SELECT COALESCE(sum(length(CAST(reason AS BLOB))),0) FROM project_skill_links)",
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
fn check_idempotency_quota(t: &rusqlite::Transaction<'_>, scope: &str) -> Result<(), LkeError> {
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
fn audit(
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

pub fn init(p: &DataPaths) -> Result<Init, LkeError> {
    p.create()?;
    let db = p.database();
    let mut c = open(&db)?;
    migrate(&mut c)?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let n = now()?;
    t.execute(
        "INSERT OR IGNORE INTO scopes VALUES('master','master',?1)",
        [n],
    )?;
    t.execute(
        "INSERT OR IGNORE INTO scopes VALUES('personal','personal',?1)",
        [n],
    )?;
    seed_master(&t)?;
    fn seed_master(t: &rusqlite::Transaction<'_>) -> Result<(), LkeError> {
        let (catalog, pack, sources) = crate::seed::embedded_values()?;
        let fingerprint = crate::seed::validate_embedded()?.manifest_sha256;
        let prior: Option<String> = t
            .query_row(
                "SELECT value FROM metadata WHERE key='seed_manifest_sha256'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if prior.as_deref().is_some_and(|old| old != fingerprint) {
            return Err(LkeError::Integrity(
                "bundled Master Brain seed changed without a versioned migration".into(),
            ));
        }
        let pack_id = pack["pack_id"]
            .as_str()
            .ok_or_else(|| LkeError::Integrity("seed pack ID missing".into()))?;
        let version = pack["version"]
            .as_str()
            .ok_or_else(|| LkeError::Integrity("seed pack version missing".into()))?;
        let at = now()?;
        t.execute(
            "INSERT OR IGNORE INTO master_packs VALUES(?1,?2,?3,?4,?5,0)",
            rusqlite::params![
                pack_id,
                version,
                pack["origin"].as_str().unwrap_or("original"),
                pack["review_state"].as_str().unwrap_or("review_required"),
                fingerprint
            ],
        )?;
        let catalog_rows = catalog["entries"]
            .as_array()
            .ok_or_else(|| LkeError::Integrity("catalog entries missing".into()))?;
        for item in catalog_rows {
            let id = item["id"]
                .as_str()
                .ok_or_else(|| LkeError::Integrity("catalog ID missing".into()))?;
            let category = item["category"].as_str().unwrap_or("");
            let domain = item["domain"].as_str().unwrap_or("");
            let title = item["title"].as_str().unwrap_or("");
            let priority = item["priority"].as_str().unwrap_or("");
            let status = item["status"].as_str().unwrap_or("planned");
            t.execute(
                "INSERT OR IGNORE INTO master_catalog VALUES(?1,?2,?3,?4,?5,?6,?7)",
                rusqlite::params![
                    id,
                    category,
                    domain,
                    title,
                    priority,
                    status,
                    serde_json::to_string(item)?
                ],
            )?;
        }
        let skills = pack["skills"]
            .as_array()
            .ok_or_else(|| LkeError::Integrity("starter skills missing".into()))?;
        for item in skills {
            let id = item["id"]
                .as_str()
                .ok_or_else(|| LkeError::Integrity("skill ID missing".into()))?;
            t.execute("INSERT OR IGNORE INTO master_skills VALUES(?1,?2,?3,?4,?5,?6,'review_required','bundled_candidate',1,0)",
            rusqlite::params![id,pack_id,version,item["title"].as_str().unwrap_or(""),
                item["description"].as_str().unwrap_or(""),serde_json::to_string(item)?])?;
        }
        let source_rows = sources["sources"]
            .as_array()
            .ok_or_else(|| LkeError::Integrity("source entries missing".into()))?;
        for item in source_rows {
            let id = item["id"]
                .as_str()
                .ok_or_else(|| LkeError::Integrity("source ID missing".into()))?;
            t.execute(
                "INSERT OR IGNORE INTO master_sources VALUES(?1,?2)",
                rusqlite::params![id, serde_json::to_string(item)?],
            )?;
        }
        let indexed: i64 = t.query_row("SELECT count(*) FROM master_fts", [], |r| r.get(0))?;
        if indexed == 0 {
            for item in catalog_rows {
                t.execute(
                    "INSERT INTO master_fts VALUES('catalog',?1,?2,'planned topic')",
                    rusqlite::params![
                        item["id"].as_str().unwrap_or(""),
                        item["title"].as_str().unwrap_or("")
                    ],
                )?;
            }
            for item in skills {
                t.execute(
                    "INSERT INTO master_fts VALUES('skill',?1,?2,?3)",
                    rusqlite::params![
                        item["id"].as_str().unwrap_or(""),
                        item["title"].as_str().unwrap_or(""),
                        item["description"].as_str().unwrap_or("")
                    ],
                )?;
            }
        }
        let counts: (i64, i64, i64) = (
            t.query_row("SELECT count(*) FROM master_catalog", [], |r| r.get(0))?,
            t.query_row("SELECT count(*) FROM master_skills", [], |r| r.get(0))?,
            t.query_row("SELECT count(*) FROM master_sources", [], |r| r.get(0))?,
        );
        if counts != (305, 15, 15) {
            return Err(LkeError::Integrity(format!(
                "unexpected embedded Master counts: {counts:?}"
            )));
        }
        t.execute(
            "INSERT OR IGNORE INTO metadata VALUES('seed_manifest_sha256',?1)",
            [fingerprint],
        )?;
        let _ = at;
        Ok(())
    }

    let old: Option<String> = t
        .query_row(
            "SELECT value FROM metadata WHERE key='owner_token_sha256'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let token = if old.is_some() {
        None
    } else {
        let mut b = [0u8; 32];
        getrandom::getrandom(&mut b).map_err(|e| LkeError::Entropy(e.to_string()))?;
        let s = b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        t.execute(
            "INSERT INTO metadata VALUES('owner_token_sha256',?1)",
            [sha(s.as_bytes())],
        )?;
        Some(s)
    };
    t.commit()?;
    Ok(Init { db, token })
}
fn validate_database(path: &Path) -> Result<(), LkeError> {
    let c = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.pragma_update(None, "foreign_keys", "ON")?;
    let integrity: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if integrity != "ok" {
        return Err(LkeError::Integrity(integrity));
    }
    let mut foreign_keys = c.prepare("PRAGMA foreign_key_check")?;
    if foreign_keys.query([])?.next()?.is_some() {
        return Err(LkeError::Integrity("foreign key violation".into()));
    }
    let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version != LATEST_SCHEMA_VERSION {
        return Err(LkeError::Integrity(format!(
            "unsupported database schema version {version}"
        )));
    }
    for (migration_version, migration) in MIGRATIONS {
        let checksum: Option<String> = c
            .query_row(
                "SELECT checksum FROM schema_migrations WHERE version=?1",
                [migration_version],
                |r| r.get(0),
            )
            .optional()?;
        if checksum.as_deref() != Some(sha(migration.as_bytes()).as_str()) {
            return Err(LkeError::Integrity(format!(
                "schema migration {migration_version} checksum mismatch"
            )));
        }
    }
    Ok(())
}

pub fn doctor(p: &DataPaths) -> Result<String, LkeError> {
    validate_database(&p.database())?;
    Ok("ok".into())
}

pub fn agent_issue(p: &DataPaths, scope: &str, name: &str) -> Result<IssuedAgent, LkeError> {
    if name.trim().is_empty() || name.len() > 100 || name.contains('\0') {
        return Err(LkeError::Input(
            "agent name must be 1–100 characters".into(),
        ));
    }
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let plane: Option<String> = t
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope], |r| {
            r.get(0)
        })
        .optional()?;
    let plane = plane.ok_or_else(|| LkeError::NotFound("scope not found".into()))?;
    let mut entropy = [0u8; 32];
    getrandom::getrandom(&mut entropy).map_err(|e| LkeError::Entropy(e.to_string()))?;
    let token = entropy
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let token_hash = sha(token.as_bytes());
    let id = Uuid::new_v4().to_string();
    let created_at = now()?;
    t.execute(
        "INSERT INTO agents(agent_id,name,token_sha256,created_at,revoked_at) VALUES(?1,?2,?3,?4,NULL)",
        rusqlite::params![id, name.trim(), token_hash, created_at],
    )?;
    let can_write = plane != "master";
    t.execute(
        "INSERT INTO agent_grants(agent_id,scope_id,can_read,can_write,created_at) VALUES(?1,?2,1,?3,?4)",
        rusqlite::params![id, scope, i64::from(can_write), created_at],
    )?;
    audit(
        &t,
        scope,
        "agent.issue",
        &id,
        created_at,
        &serde_json::json!({"name":name.trim(),"can_write":can_write}).to_string(),
    )?;
    t.commit()?;
    Ok(IssuedAgent {
        agent_id: id,
        token,
    })
}

pub fn agent_revoke(p: &DataPaths, agent_id: &str) -> Result<(), LkeError> {
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let scope: Option<String> = t
        .query_row(
            "SELECT scope_id FROM agent_grants WHERE agent_id=?1 ORDER BY scope_id LIMIT 1",
            [agent_id],
            |r| r.get(0),
        )
        .optional()?;
    let scope = scope.ok_or_else(|| LkeError::NotFound("agent not found".into()))?;
    let revoked_at = now()?;
    let changed = t.execute(
        "UPDATE agents SET revoked_at=?1 WHERE agent_id=?2 AND revoked_at IS NULL",
        rusqlite::params![revoked_at, agent_id],
    )?;
    if changed == 0 {
        return Err(LkeError::Conflict("agent is already revoked".into()));
    }
    audit(&t, &scope, "agent.revoke", agent_id, revoked_at, "{}")?;
    t.commit()?;
    Ok(())
}

pub fn authorize_agent(p: &DataPaths, token: &str) -> Result<AgentAuth, LkeError> {
    if token.len() != 64 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(LkeError::Input(
            "agent credential is invalid or revoked".into(),
        ));
    }
    let c = open(&p.database())?;
    let token_hash = sha(token.as_bytes());
    let identity: Option<(String, String)> = c
        .query_row(
            "SELECT agent_id,name FROM agents WHERE token_sha256=?1 AND revoked_at IS NULL",
            [token_hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (agent_id, name) =
        identity.ok_or_else(|| LkeError::Input("agent credential is invalid or revoked".into()))?;
    let mut statement = c.prepare(
        "SELECT scope_id,can_read,can_write FROM agent_grants WHERE agent_id=?1 ORDER BY scope_id",
    )?;
    let grants = statement
        .query_map([&agent_id], |r| {
            Ok(ScopeGrant {
                scope_id: r.get(0)?,
                can_read: r.get::<_, i64>(1)? == 1,
                can_write: r.get::<_, i64>(2)? == 1,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    if grants.is_empty() {
        return Err(LkeError::Input(
            "agent credential is invalid or revoked".into(),
        ));
    }
    Ok(AgentAuth {
        agent_id,
        name,
        grants,
    })
}

pub fn agent_has_scope(auth: &AgentAuth, scope: &str, write: bool) -> bool {
    auth.grants
        .iter()
        .any(|grant| grant.scope_id == scope && grant.can_read && (!write || grant.can_write))
}

pub fn project(p: &DataPaths, path: &str, name: Option<&str>) -> Result<Project, LkeError> {
    let root = canonical_root(path, "project root")?;
    let name = name.unwrap_or_else(|| {
        Path::new(&root)
            .file_name()
            .and_then(|x| x.to_str())
            .unwrap_or("project")
    });
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(x) = t
        .query_row(
            "SELECT project_uuid,scope_id,name,root_path FROM projects WHERE root_path=?1",
            [&root],
            |r| {
                Ok(Project {
                    id: r.get(0)?,
                    scope: r.get(1)?,
                    name: r.get(2)?,
                    root: r.get(3)?,
                })
            },
        )
        .optional()?
    {
        t.commit()?;
        return Ok(x);
    }
    let id = Uuid::new_v4().to_string();
    let n = now()?;
    t.execute(
        "INSERT INTO scopes VALUES(?1,'project',?2)",
        rusqlite::params![id, n],
    )?;
    t.execute("INSERT INTO projects(scope_id,project_uuid,name,root_path,created_at) VALUES(?1,?1,?2,?3,?4)",rusqlite::params![id,name,root,n])?;
    t.execute(
        "INSERT INTO project_aliases VALUES(?1,?2,?3)",
        rusqlite::params![root, id, n],
    )?;
    audit(
        &t,
        &id,
        "project.register",
        &id,
        n,
        &serde_json::json!({"name":name}).to_string(),
    )?;
    t.commit()?;
    Ok(Project {
        id: id.clone(),
        scope: id,
        name: name.into(),
        root,
    })
}

pub fn project_resolve(p: &DataPaths, path: &str) -> Result<Project, LkeError> {
    let root = canonical_root(path, "project root")?;
    let c = open(&p.database())?;
    c.query_row(
        "SELECT p.project_uuid,p.scope_id,p.name,p.root_path FROM project_aliases a JOIN projects p ON p.scope_id=a.scope_id WHERE a.path=?1",
        [&root],
        |r| {
            Ok(Project {
                id: r.get(0)?,
                scope: r.get(1)?,
                name: r.get(2)?,
                root: r.get(3)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| LkeError::NotFound("project not found".into()))
}

fn session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRecord> {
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

fn validate_idempotency_key(key: &str) -> Result<(), LkeError> {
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

fn validate_session_actor_scope(agent_id: &str, scope_id: &str) -> Result<(), LkeError> {
    if agent_id.trim().is_empty()
        || agent_id.len() > 128
        || scope_id.trim().is_empty()
        || scope_id.len() > 128
    {
        return Err(LkeError::Input("invalid session identity or scope".into()));
    }
    Ok(())
}

fn validate_session_metadata(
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

fn validate_session_summary(value: &serde_json::Value) -> Result<String, LkeError> {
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

fn ensure_agent_grant_tx(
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

fn idempotency_replay<T: DeserializeOwned>(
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

fn idempotency_store<T: Serialize>(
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

fn session_by_id(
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

fn insert_checkpoint(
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

const MAX_RETENTION_CANDIDATES: i64 = 200;

fn retention_candidates(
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

fn retention_hash(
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

fn compaction_hash(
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
           +(SELECT COALESCE(sum(COALESCE(length(CAST(reason AS BLOB)),0)+COALESCE(length(CAST(evidence_ref AS BLOB)),0)),0) FROM skill_feedback)+(SELECT COALESCE(sum(length(CAST(reason AS BLOB))),0) FROM project_skill_links)",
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

const GRAPH_BUNDLE_FORMAT: &str = "lke.portable-graph";
const GRAPH_BUNDLE_SCHEMA_VERSION: u8 = 1;
pub const MAX_GRAPH_BUNDLE_BYTES: usize = 64 * 1024 * 1024;
const MAX_GRAPH_NODES: usize = 20_000;
const MAX_GRAPH_EDGES: usize = 40_000;
const MAX_GRAPH_REVISIONS: usize = 100_000;
const MAX_GRAPH_EVIDENCE_REFS: usize = 200_000;
const MAX_GRAPH_CONFLICTS: usize = 100_000;
const GRAPH_RELATIONS: &[&str] = &[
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

fn validate_portable_graph(bundle: &PortableGraphBundle) -> Result<(usize, usize), LkeError> {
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

fn validate_portable_evidence(evidence: &PortableGraphEvidence) -> Result<(), LkeError> {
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

fn add_graph_export_budget(budget: &mut usize, amount: usize) -> Result<(), LkeError> {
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

fn graph_import_plan_in_transaction(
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

fn parse_graph_bundle(input: &[u8]) -> Result<PortableGraphBundle, LkeError> {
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

pub fn agent_scope_check(
    p: &DataPaths,
    agent_id: &str,
    scope: &str,
    write: bool,
) -> Result<bool, LkeError> {
    let c = open(&p.database())?;
    let allowed: i64 = c.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM agents a
            JOIN agent_grants g ON g.agent_id=a.agent_id
            WHERE a.agent_id=?1 AND a.revoked_at IS NULL AND g.scope_id=?2
              AND g.can_read=1 AND (?3=0 OR g.can_write=1)
        )",
        rusqlite::params![agent_id, scope, i64::from(write)],
        |r| r.get(0),
    )?;
    Ok(allowed == 1)
}

pub fn project_list(p: &DataPaths) -> Result<Vec<Project>, LkeError> {
    let c = open(&p.database())?;
    let mut s=c.prepare("SELECT project_uuid,scope_id,name,root_path FROM projects ORDER BY name COLLATE NOCASE,project_uuid")?;
    let rows = s.query_map([], |r| {
        Ok(Project {
            id: r.get(0)?,
            scope: r.get(1)?,
            name: r.get(2)?,
            root: r.get(3)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}
pub fn project_alias(p: &DataPaths, project_id: &str, path: &str) -> Result<Project, LkeError> {
    let root = canonical_root(path, "worktree path")?;
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let project: Project = t
        .query_row(
            "SELECT project_uuid,scope_id,name,root_path FROM projects WHERE project_uuid=?1",
            [project_id],
            |r| {
                Ok(Project {
                    id: r.get(0)?,
                    scope: r.get(1)?,
                    name: r.get(2)?,
                    root: r.get(3)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| LkeError::NotFound("project not found".into()))?;
    let old: Option<String> = t
        .query_row(
            "SELECT scope_id FROM project_aliases WHERE path=?1",
            [&root],
            |r| r.get(0),
        )
        .optional()?;
    if old.as_deref().is_some_and(|scope| scope != project.scope) {
        return Err(LkeError::Conflict(
            "worktree path belongs to another project".into(),
        ));
    }
    if old.is_none() {
        let n = now()?;
        t.execute(
            "INSERT INTO project_aliases VALUES(?1,?2,?3)",
            rusqlite::params![root, project.scope, n],
        )?;
        audit(
            &t,
            &project.scope,
            "project.alias",
            &project.id,
            n,
            &serde_json::json!({"path_sha256":sha(root.as_bytes())}).to_string(),
        )?;
    }
    t.commit()?;
    Ok(project)
}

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
    t.commit()?;
    Ok(m)
}
fn insert(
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
fn resolve_node_redirect(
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

pub fn search(
    p: &DataPaths,
    scope: &str,
    query: &str,
    include_drafts: bool,
    limit: usize,
) -> Result<Vec<Memory>, LkeError> {
    if query.trim().is_empty() || query.len() > 512 || !(1..=200).contains(&limit) {
        return Err(LkeError::Input(
            "search query must be 1–512 bytes and limit 1–200".into(),
        ));
    }
    let terms = query
        .split_whitespace()
        .take(16)
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ");
    if terms.is_empty() {
        return Err(LkeError::Input("search query has no terms".into()));
    }
    let states = if include_drafts {
        "('draft','active','disputed')"
    } else {
        "('active')"
    };
    let sql = format!("SELECT n.id,n.scope_id,n.canonical_key,r.revision,r.title,snippet(node_fts,2,'[',']','…',12),r.state
        FROM node_fts JOIN nodes n ON n.scope_id=node_fts.scope_id AND n.id=node_fts.node_id
        JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
        WHERE node_fts MATCH ?1 AND n.scope_id=?2 AND r.state IN {states}
        ORDER BY bm25(node_fts),n.canonical_key LIMIT ?3");
    let c = open(&p.database())?;
    let mut statement = c.prepare(&sql)?;
    let rows = statement.query_map(rusqlite::params![terms, scope, limit as i64], |r| {
        Ok(Memory {
            id: r.get(0)?,
            scope: r.get(1)?,
            key: r.get(2)?,
            revision: r.get(3)?,
            title: r.get(4)?,
            content: r.get(5)?,
            state: r.get(6)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn constant_time_equal(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0_u8, |diff, (a, b)| diff | (a ^ b))
            == 0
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

fn review_inner(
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

#[derive(Debug, Clone)]
struct ActiveSkill {
    stable_key: String,
    revision: String,
    title: String,
    description: String,
    trust_state: String,
    status: String,
    protected: bool,
    content: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct SkillFeedbackWrite {
    pub scope_id: String,
    pub skill_id: String,
    pub version: String,
    pub task_type: String,
    pub useful: bool,
    pub evidence_ref: String,
    pub reason: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct SkillFeedbackRecord {
    pub id: String,
    pub scope_id: String,
    pub skill_id: String,
    pub version: String,
    #[serde(default = "unknown_skill_task_type")]
    pub task_type: String,
    pub useful: bool,
    pub evidence_ref: Option<String>,
    pub reason: Option<String>,
    pub created_at: i64,
}

fn unknown_skill_task_type() -> String {
    "unknown".into()
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MasterHit {
    pub kind: String,
    pub id: String,
    pub title: String,
    pub description: String,
    pub review_state: String,
    pub active: bool,
}
pub fn master_counts(p: &DataPaths) -> Result<(i64, i64, i64, i64), LkeError> {
    let c = open(&p.database())?;
    Ok((
        c.query_row("SELECT count(*) FROM master_catalog", [], |r| r.get(0))?,
        c.query_row("SELECT count(*) FROM master_skills", [], |r| r.get(0))?,
        c.query_row("SELECT count(*) FROM master_sources", [], |r| r.get(0))?,
        c.query_row(
            "SELECT count(*) FROM master_skills WHERE active=1",
            [],
            |r| r.get(0),
        )?,
    ))
}
fn skill_fts_query(text: &str) -> Option<String> {
    let terms: BTreeSet<String> = text
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|term| term.len() >= 2)
        .map(str::to_ascii_lowercase)
        .take(16)
        .collect();
    if terms.is_empty() {
        return None;
    }
    Some(
        terms
            .into_iter()
            .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" OR "),
    )
}

fn active_skill_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ActiveSkill> {
    let content_json: String = row.get(7)?;
    let content: serde_json::Value = serde_json::from_str(&content_json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(7, rusqlite::types::Type::Text, Box::new(error))
    })?;
    Ok(ActiveSkill {
        stable_key: row.get(0)?,
        revision: row.get(1)?,
        title: row.get(2)?,
        description: row.get(3)?,
        trust_state: row.get(4)?,
        status: row.get(5)?,
        protected: row.get::<_, i64>(6)? == 1,
        content,
    })
}

fn active_skills_query(
    connection: &Connection,
    domain: Option<&str>,
    fts_query: Option<&str>,
    limit: usize,
    offset: usize,
) -> Result<Vec<ActiveSkill>, LkeError> {
    let mut statement = connection.prepare(
        "SELECT s.skill_id,s.version,s.title,s.description,s.trust_state,s.status,
                s.protected,s.content_json
         FROM master_skills s
         JOIN master_packs p ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE s.active=1 AND p.active=1 AND s.trust_state='owner_approved'
           AND (?1 IS NULL OR instr(s.skill_id,?1||'.')=1)
           AND (?2='__LKE_ALL_SKILLS__' OR s.skill_id IN(
                SELECT item_id FROM master_fts
                WHERE master_fts MATCH ?2 AND kind='skill'
           ))
         ORDER BY s.skill_id LIMIT ?3 OFFSET ?4",
    )?;
    let fts_query = fts_query.unwrap_or("__LKE_ALL_SKILLS__");
    let rows = statement.query_map(
        rusqlite::params![domain, fts_query, limit as i64, offset as i64],
        active_skill_from_row,
    )?;
    rows.collect::<Result<Vec<_>, _>>().map_err(LkeError::from)
}

fn active_skill_by_id(
    connection: &Connection,
    stable_key: &str,
) -> Result<Option<ActiveSkill>, LkeError> {
    connection
        .query_row(
            "SELECT s.skill_id,s.version,s.title,s.description,s.trust_state,s.status,
                    s.protected,s.content_json
             FROM master_skills s
             JOIN master_packs p ON p.pack_id=s.pack_id AND p.version=s.version
             WHERE s.skill_id=?1 AND s.active=1 AND p.active=1
               AND s.trust_state='owner_approved'",
            [stable_key],
            active_skill_from_row,
        )
        .optional()
        .map_err(LkeError::from)
}

fn skill_value(skill: &ActiveSkill, include_content: bool) -> serde_json::Value {
    let source = skill
        .content
        .get("source")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let mut content = skill.content.clone();
    content["trust"] = serde_json::json!(skill.trust_state.as_str());
    content["status"] = serde_json::json!(skill.status.as_str());
    content["protected"] = serde_json::json!(skill.protected);
    let base = serde_json::json!({
        "stable_key": skill.stable_key,
        "revision": skill.revision,
        "title": skill.title,
        "description": skill.description,
        "origin": skill.content.get("origin").and_then(|value| value.as_str()).unwrap_or("original"),
        "trust_state": skill.trust_state,
        "status": skill.status,
        "protected": skill.protected,
        "license_state": skill.content.get("license_state").and_then(|value| value.as_str()).unwrap_or("repository_license_undecided"),
        "license_identifier": skill.content.get("license_identifier").and_then(|value| value.as_str()),
        "source": source,
        "execution": skill.content.get("execution").and_then(|value| value.as_str()).unwrap_or("text_only")
    });
    if include_content {
        serde_json::json!({"metadata":base,"skill":content})
    } else {
        base
    }
}

const MAX_MASTER_IMPORT_BYTES: usize = 256 * 1024;
const MAX_SKILL_RESOURCE_BYTES: usize = 12 * 1024;

fn import_slug(value: &str, max_len: usize) -> bool {
    (1..=max_len).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-+".contains(&byte))
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
}

fn safe_import_path(value: &str) -> bool {
    value.len() <= 256
        && !value.is_empty()
        && !value.starts_with('/')
        && !value.contains('\\')
        && !value.contains(':')
        && !value.chars().any(char::is_control)
        && value.to_ascii_lowercase().ends_with(".md")
        && value
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn safe_import_resource_path(value: &str) -> bool {
    value.len() <= 256
        && ["resources/", "references/", "assets/"]
            .iter()
            .any(|prefix| value.starts_with(prefix))
        && !value.contains('\\')
        && !value.contains(':')
        && !value.chars().any(char::is_control)
        && value.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.starts_with(' ')
                && !part.ends_with(' ')
                && !part.ends_with('.')
        })
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-/".contains(&byte))
        && matches!(
            value
                .rsplit('.')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "md" | "txt" | "json" | "csv" | "yaml" | "yml" | "toml"
        )
}

fn expected_resource_media_type(path: &str) -> &'static str {
    match path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "md" => "text/markdown",
        "txt" => "text/plain",
        "json" => "application/json",
        "csv" => "text/csv",
        "yaml" | "yml" | "toml" => "text/plain",
        _ => "",
    }
}

fn valid_import_license(identifier: &str, text_sha256: Option<&str>) -> bool {
    let normalized = identifier.trim().to_ascii_uppercase();
    let known = !normalized.is_empty()
        && !matches!(normalized.as_str(), "UNKNOWN" | "NOASSERTION" | "NONE");
    let syntax = identifier.len() <= 128
        && identifier
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-+".contains(&byte));
    let text_hash_ok = text_sha256
        .is_none_or(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    known
        && syntax
        && text_hash_ok
        && (!identifier.starts_with("LicenseRef-") || text_sha256.is_some())
}

fn validate_master_import(input: &MasterImportInput) -> Result<String, LkeError> {
    if input.schema_version != 1
        || !import_slug(&input.pack_id, 128)
        || !import_slug(&input.version, 64)
        || input.source_url.len() > 2048
        || !input.source_url.starts_with("https://")
        || input.source_url.chars().any(char::is_whitespace)
        || input.source_url.contains('@')
        || input.upstream_revision.trim().is_empty()
        || input.upstream_revision.len() > 128
        || input.upstream_revision.chars().any(char::is_control)
        || !safe_import_path(&input.source_path)
        || input.license_identifier.trim().is_empty()
        || input.license_identifier.len() > 128
        || input.license_identifier.chars().any(char::is_control)
        || input.license_text_sha256.as_deref().is_some_and(|hash| {
            hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        || input.skills.is_empty()
        || input.skills.len() > 20
        || input.resources.len() > 100
    {
        return Err(LkeError::Input(
            "invalid or unsafe text-only skill import manifest".into(),
        ));
    }
    let host = input
        .source_url
        .strip_prefix("https://")
        .and_then(|tail| tail.split('/').next())
        .unwrap_or("");
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') {
        return Err(LkeError::Input(
            "skill source must be an HTTPS URL with a host".into(),
        ));
    }
    let mut ids = BTreeSet::new();
    let mut content_bytes = 0usize;
    for skill in &input.skills {
        if !import_slug(&skill.id, 128)
            || skill.title.trim().is_empty()
            || skill.title.len() > 200
            || skill.description.trim().is_empty()
            || skill.description.len() > 2000
            || skill.content_markdown.trim().is_empty()
            || skill.content_markdown.len() > 32 * 1024
            || !ids.insert(skill.id.clone())
            || [
                skill.title.as_str(),
                skill.description.as_str(),
                skill.content_markdown.as_str(),
            ]
            .iter()
            .any(|value| sensitive(value))
            || ["<script", "<iframe", "<object", "<embed", "javascript:"]
                .iter()
                .any(|marker| skill.content_markdown.to_ascii_lowercase().contains(marker))
        {
            return Err(LkeError::Input("skill entries must be unique, bounded, text-only, and free of secret or active HTML payloads".into()));
        }
        content_bytes = content_bytes
            .saturating_add(skill.title.len())
            .saturating_add(skill.description.len())
            .saturating_add(skill.content_markdown.len());
        if content_bytes > 220 * 1024 {
            return Err(LkeError::Quota(
                "skill import content exceeds 220 KiB".into(),
            ));
        }
    }
    let mut resource_ids = BTreeSet::new();
    let mut resource_paths = BTreeSet::new();
    for resource in &input.resources {
        let path_key = (
            resource.skill_id.clone(),
            resource.path.to_ascii_lowercase(),
        );
        let identity = (resource.skill_id.clone(), resource.resource_id.clone());
        let unsafe_control = resource
            .content_text
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'));
        let active_markup = ["<script", "<iframe", "<object", "<embed", "javascript:"]
            .iter()
            .any(|marker| resource.content_text.to_ascii_lowercase().contains(marker));
        if !ids.contains(&resource.skill_id)
            || !import_slug(&resource.resource_id, 128)
            || !safe_import_resource_path(&resource.path)
            || resource.media_type != expected_resource_media_type(&resource.path)
            || resource.content_text.trim().is_empty()
            || resource.content_text.len() > MAX_SKILL_RESOURCE_BYTES
            || unsafe_control
            || sensitive(&resource.content_text)
            || active_markup
            || !resource_ids.insert(identity)
            || !resource_paths.insert(path_key)
        {
            return Err(LkeError::Input(
                "skill resources must be unique, bounded, inline text with a safe relative path and supported media type".into(),
            ));
        }
        if resource.media_type == "application/json"
            && serde_json::from_str::<serde_json::Value>(&resource.content_text).is_err()
        {
            return Err(LkeError::Input("JSON skill resource is invalid".into()));
        }
        content_bytes = content_bytes.saturating_add(resource.content_text.len());
        if content_bytes > 220 * 1024 {
            return Err(LkeError::Quota(
                "skill import content exceeds 220 KiB".into(),
            ));
        }
    }
    let mut normalized = input.clone();
    normalized
        .skills
        .sort_by(|left, right| left.id.cmp(&right.id));
    normalized.resources.sort_by(|left, right| {
        left.skill_id
            .cmp(&right.skill_id)
            .then_with(|| left.path.cmp(&right.path))
            .then_with(|| left.resource_id.cmp(&right.resource_id))
    });
    let manifest = serde_json::to_string(&normalized)?;
    if manifest.len() > MAX_MASTER_IMPORT_BYTES {
        return Err(LkeError::Quota(
            "skill import manifest exceeds 256 KiB".into(),
        ));
    }
    Ok(manifest)
}

pub fn validate_master_import_input(input: &MasterImportInput) -> Result<(), LkeError> {
    validate_master_import(input).map(|_| ())
}

pub fn preview_master_import(
    p: &DataPaths,
    input: &MasterImportInput,
) -> Result<serde_json::Value, LkeError> {
    let manifest_json = validate_master_import(input)?;
    let manifest_sha256 = sha(manifest_json.as_bytes());
    let connection = open(&p.database())?;
    let duplicate: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_imports WHERE pack_id=?1 AND version=?2)
           OR EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND version=?2)",
        rusqlite::params![input.pack_id, input.version],
        |row| row.get(0),
    )?;
    if duplicate {
        return Err(LkeError::Conflict(
            "this pack version is already staged or installed".into(),
        ));
    }
    let reserved_pack_id: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND origin<>'external')",
        [&input.pack_id],
        |row| row.get(0),
    )?;
    if reserved_pack_id {
        return Err(LkeError::Conflict(
            "external imports cannot replace bundled or local Master packs".into(),
        ));
    }
    let (count, bytes): (i64, i64) = connection.query_row(
        "SELECT count(*),COALESCE(sum(length(CAST(manifest_json AS BLOB))),0)
         FROM master_imports",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if count >= 100 || bytes.saturating_add(manifest_json.len() as i64) > 25 * 1024 * 1024 {
        return Err(LkeError::Quota(
            "Master import quarantine is at its bounded capacity".into(),
        ));
    }
    let license_eligible = valid_import_license(
        &input.license_identifier,
        input.license_text_sha256.as_deref(),
    );
    Ok(serde_json::json!({
        "manifest_sha256":manifest_sha256,
        "pack_id":input.pack_id,
        "version":input.version,
        "source_url":input.source_url,
        "upstream_revision":input.upstream_revision,
        "source_path":input.source_path,
        "license_identifier":input.license_identifier,
        "license_candidate_eligible":license_eligible,
        "skill_count":input.skills.len(),
        "skills":input.skills.iter().map(|skill|serde_json::json!({
            "id":skill.id,"title":skill.title,"description":skill.description
        })).collect::<Vec<_>>(),
        "resource_count":input.resources.len(),
        "resources":input.resources.iter().map(|resource|serde_json::json!({
            "skill_id":resource.skill_id,"resource_id":resource.resource_id,"path":resource.path,
            "media_type":resource.media_type,"sha256":sha(resource.content_text.as_bytes()),
            "byte_len":resource.content_text.len()
        })).collect::<Vec<_>>(),
        "status":"would_be_quarantined",
        "writes_database":false,
        "executes_content":false,
        "security_notes":[
            "Manifest content is untrusted text and is never executed.",
            "The source SKILL.md path is metadata only; optional resources are supplied inline and never read from disk.",
            "Archives, binary resources, executable files, and external fetches are rejected.",
            "A separate owner review of the source, content, and license is required before activation."
        ]
    }))
}

pub fn master_import_diff_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
) -> Result<serde_json::Value, LkeError> {
    let detail = get_master_import_after_dashboard_auth(p, import_id)?;
    let manifest_value = detail
        .get("manifest")
        .cloned()
        .ok_or_else(|| LkeError::Integrity("staged import is missing its manifest".into()))?;
    let manifest: MasterImportInput = serde_json::from_value(manifest_value)?;
    let manifest_sha256 = detail
        .get("manifest_sha256")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| LkeError::Integrity("staged import is missing its manifest hash".into()))?;
    let canonical = validate_master_import(&manifest)?;
    if sha(canonical.as_bytes()) != manifest_sha256 {
        return Err(LkeError::Integrity(
            "staged import manifest does not match its stored hash".into(),
        ));
    }
    preview_master_import_diff(p, &manifest)
}

pub fn preview_master_import_diff(
    p: &DataPaths,
    input: &MasterImportInput,
) -> Result<serde_json::Value, LkeError> {
    let canonical_manifest = validate_master_import(input)?;
    let manifest_sha256 = sha(canonical_manifest.as_bytes());
    let connection = open(&p.database())?;
    let active_version: Option<String> = connection
        .query_row(
            "SELECT version FROM master_packs
             WHERE pack_id=?1 AND active=1 AND origin='external'
             LIMIT 1",
            [&input.pack_id],
            |row| row.get(0),
        )
        .optional()?;
    let current_metadata: Option<(String, String, String, String, Option<String>)> = if let Some(
        version,
    ) =
        active_version.as_deref()
    {
        connection
                .query_row(
                    "SELECT source_url,upstream_revision,source_path,license_identifier,license_text_sha256
                     FROM master_imports
                     WHERE pack_id=?1 AND version=?2 AND status='activated'",
                    rusqlite::params![input.pack_id, version],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    },
                )
                .optional()?
    } else {
        None
    };
    let metadata_diff_available = current_metadata.is_some();
    let mut metadata_changes = Vec::new();
    if let Some((source_url, revision, source_path, license, license_hash)) =
        current_metadata.as_ref()
    {
        if source_url != &input.source_url {
            metadata_changes.push("source_url");
        }
        if revision != &input.upstream_revision {
            metadata_changes.push("upstream_revision");
        }
        if source_path != &input.source_path {
            metadata_changes.push("source_path");
        }
        if license != &input.license_identifier {
            metadata_changes.push("license_identifier");
        }
        if license_hash != &input.license_text_sha256 {
            metadata_changes.push("license_text_sha256");
        }
    }

    let mut active_statement = connection.prepare(
        "SELECT s.skill_id,s.version
         FROM master_skills s
         JOIN master_packs p ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE s.pack_id=?1 AND s.active=1 AND p.active=1
           AND s.trust_state='owner_approved'
         ORDER BY s.skill_id",
    )?;
    let active_rows = active_statement
        .query_map([&input.pack_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let incoming_ids: BTreeSet<String> = input
        .skills
        .iter()
        .map(|skill| format!("{}::{}", input.pack_id, skill.id))
        .collect();
    let mut added = Vec::new();
    let mut changed = Vec::new();
    let mut unchanged = Vec::new();

    for skill in &input.skills {
        let stable_key = format!("{}::{}", input.pack_id, skill.id);
        let Some(current) = active_skill_by_id(&connection, &stable_key)? else {
            added.push(serde_json::json!({
                "id": skill.id,
                "title": skill.title,
                "status": "added"
            }));
            continue;
        };

        let mut changes = Vec::new();
        if current.title != skill.title {
            changes.push("title");
        }
        if current.description != skill.description {
            changes.push("description");
        }
        let current_instructions = current
            .content
            .get("steps")
            .and_then(serde_json::Value::as_array)
            .and_then(|steps| steps.first())
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if current_instructions != skill.content_markdown {
            changes.push("instructions");
        }

        let mut old_resources = BTreeMap::new();
        {
            let mut resource_statement = connection.prepare(
                "SELECT normalized_rel_path,content_sha256
                 FROM master_skill_resources
                 WHERE skill_id=?1 AND version=?2
                 ORDER BY normalized_rel_path",
            )?;
            let rows = resource_statement
                .query_map(rusqlite::params![stable_key, current.revision], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
            for row in rows {
                let (path, content_hash) = row?;
                old_resources.insert(path, content_hash);
            }
        }
        let mut new_resources = BTreeMap::new();
        for resource in input
            .resources
            .iter()
            .filter(|resource| resource.skill_id == skill.id)
        {
            new_resources.insert(resource.path.clone(), sha(resource.content_text.as_bytes()));
        }

        let mut resource_added = Vec::new();
        let mut resource_changed = Vec::new();
        let mut resource_removed = Vec::new();
        for (path, hash) in &new_resources {
            match old_resources.get(path) {
                None => resource_added.push(path.clone()),
                Some(old_hash) if old_hash != hash => resource_changed.push(path.clone()),
                Some(_) => {}
            }
        }
        for path in old_resources.keys() {
            if !new_resources.contains_key(path) {
                resource_removed.push(path.clone());
            }
        }
        let has_resource_changes = !resource_added.is_empty()
            || !resource_changed.is_empty()
            || !resource_removed.is_empty();
        if has_resource_changes {
            changes.push("resources");
        }

        if changes.is_empty() {
            unchanged.push(serde_json::json!({
                "id": skill.id,
                "title": skill.title,
                "status": "unchanged"
            }));
        } else {
            changed.push(serde_json::json!({
                "id": skill.id,
                "title": skill.title,
                "status": "changed",
                "changes": changes,
                "resources": {
                    "added": resource_added,
                    "changed": resource_changed,
                    "removed": resource_removed
                }
            }));
        }
    }

    let skill_prefix = format!("{}::", input.pack_id);
    let removed: Vec<serde_json::Value> = active_rows
        .into_iter()
        .filter(|(stable_key, _)| !incoming_ids.contains(stable_key))
        .map(|(stable_key, _)| {
            let skill_id = stable_key
                .strip_prefix(skill_prefix.as_str())
                .unwrap_or(stable_key.as_str());
            serde_json::json!({
                "id": skill_id,
                "stable_key": stable_key,
                "status": "removed"
            })
        })
        .collect();
    let summary = serde_json::json!({
        "added": added.len(),
        "changed": changed.len(),
        "unchanged": unchanged.len(),
        "removed": removed.len()
    });

    Ok(serde_json::json!({
        "pack_id": input.pack_id,
        "incoming_version": input.version,
        "active_version": active_version,
        "manifest_sha256": manifest_sha256,
        "metadata_diff_available": metadata_diff_available,
        "metadata_changes": metadata_changes,
        "skills": {
            "added": added,
            "changed": changed,
            "unchanged": unchanged,
            "removed": removed
        },
        "summary": summary,
        "writes_database": false,
        "executes_content": false
    }))
}

pub fn preview_master_import_batch(
    p: &DataPaths,
    inputs: &[MasterImportInput],
) -> Result<serde_json::Value, LkeError> {
    if inputs.is_empty() || inputs.len() > 20 {
        return Err(LkeError::Input(
            "skill import preview batch must contain 1–20 manifests".into(),
        ));
    }

    let mut batch_versions = BTreeSet::new();
    let mut total_bytes = 0usize;
    let mut manifests = Vec::with_capacity(inputs.len());
    for input in inputs {
        let manifest_json = validate_master_import(input)?;
        if !batch_versions.insert((input.pack_id.clone(), input.version.clone())) {
            return Err(LkeError::Conflict(
                "batch contains the same pack version more than once".into(),
            ));
        }
        total_bytes = total_bytes.saturating_add(manifest_json.len());
        if total_bytes > 25 * 1024 * 1024 {
            return Err(LkeError::Quota(
                "skill import preview batch exceeds 25 MiB".into(),
            ));
        }
        manifests.push(serde_json::json!({
            "manifest_sha256": sha(manifest_json.as_bytes()),
            "pack_id": input.pack_id,
            "version": input.version,
            "source_url": input.source_url,
            "upstream_revision": input.upstream_revision,
            "source_path": input.source_path,
            "license_identifier": input.license_identifier,
            "license_candidate_eligible": valid_import_license(
                &input.license_identifier,
                input.license_text_sha256.as_deref(),
            ),
            "skill_count": input.skills.len(),
            "resource_count": input.resources.len()
        }));
    }

    let connection = open(&p.database())?;
    let (current_count, current_bytes): (i64, i64) = connection.query_row(
        "SELECT count(*),COALESCE(sum(length(CAST(manifest_json AS BLOB))),0)
         FROM master_imports",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let batch_count = inputs.len() as i64;
    let projected_count = current_count.saturating_add(batch_count);
    let projected_bytes = current_bytes.saturating_add(total_bytes as i64);
    if projected_count > 100 || projected_bytes > 25 * 1024 * 1024 {
        return Err(LkeError::Quota(
            "the complete preview batch exceeds remaining Master quarantine capacity".into(),
        ));
    }

    for input in inputs {
        let duplicate: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM master_imports WHERE pack_id=?1 AND version=?2)
               OR EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND version=?2)",
            rusqlite::params![input.pack_id, input.version],
            |row| row.get(0),
        )?;
        if duplicate {
            return Err(LkeError::Conflict(format!(
                "pack version {}@{} is already staged or installed",
                input.pack_id, input.version
            )));
        }
        let reserved_pack_id: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND origin<>'external')",
            [&input.pack_id],
            |row| row.get(0),
        )?;
        if reserved_pack_id {
            return Err(LkeError::Conflict(format!(
                "external imports cannot replace protected Master pack {}",
                input.pack_id
            )));
        }
    }

    Ok(serde_json::json!({
        "status": "would_be_quarantined",
        "manifest_count": inputs.len(),
        "manifests": manifests,
        "quarantine_capacity": {
            "current_imports": current_count,
            "projected_imports": projected_count,
            "current_bytes": current_bytes,
            "batch_bytes": total_bytes,
            "projected_bytes": projected_bytes
        },
        "writes_database": false,
        "executes_content": false,
        "note": "Each manifest must still be staged and reviewed separately. Re-run this preview if quarantine contents change."
    }))
}

pub fn stage_master_import_after_dashboard_auth(
    p: &DataPaths,
    input: &MasterImportInput,
) -> Result<serde_json::Value, LkeError> {
    let manifest_json = validate_master_import(input)?;
    let manifest_sha256 = sha(manifest_json.as_bytes());
    let import_id = Uuid::new_v4().to_string();
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (count, bytes): (i64, i64) = transaction.query_row(
        "SELECT count(*),COALESCE(sum(length(CAST(manifest_json AS BLOB))),0)
         FROM master_imports",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if count >= 100 || bytes.saturating_add(manifest_json.len() as i64) > 25 * 1024 * 1024 {
        return Err(LkeError::Quota(
            "Master import quarantine is at its bounded capacity".into(),
        ));
    }
    let exists: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_imports WHERE pack_id=?1 AND version=?2)
           OR EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND version=?2)",
        rusqlite::params![input.pack_id, input.version],
        |row| row.get(0),
    )?;
    if exists {
        return Err(LkeError::Conflict(
            "this pack version is already staged or installed".into(),
        ));
    }
    let reserved_pack_id: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND origin<>'external')",
        [&input.pack_id],
        |row| row.get(0),
    )?;
    if reserved_pack_id {
        return Err(LkeError::Conflict(
            "external imports cannot replace bundled or local Master packs".into(),
        ));
    }
    let created_at = now()?;
    transaction.execute(
        "INSERT INTO master_imports(
            import_id,pack_id,version,source_url,upstream_revision,source_path,
            license_identifier,license_text_sha256,manifest_json,manifest_sha256,
            status,review_notes,created_at,reviewed_at
         ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'quarantined',NULL,?11,NULL)",
        rusqlite::params![
            import_id,
            input.pack_id,
            input.version,
            input.source_url,
            input.upstream_revision,
            input.source_path,
            input.license_identifier,
            input.license_text_sha256,
            manifest_json,
            manifest_sha256,
            created_at,
        ],
    )?;
    audit(
        &transaction,
        "master",
        "master_import_quarantined",
        &import_id,
        created_at,
        &serde_json::json!({
            "manifest_sha256":manifest_sha256,
            "pack_id":input.pack_id,
            "version":input.version,
            "skill_count":input.skills.len(),
            "license_identifier":input.license_identifier
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "import_id":import_id,
        "pack_id":input.pack_id,
        "version":input.version,
        "manifest_sha256":manifest_sha256,
        "skill_count":input.skills.len(),
        "license_identifier":input.license_identifier,
        "status":"quarantined",
        "execution":"disabled"
    }))
}

pub fn list_master_imports(p: &DataPaths, limit: usize) -> Result<serde_json::Value, LkeError> {
    if !(1..=50).contains(&limit) {
        return Err(LkeError::Input("import list limit must be 1–50".into()));
    }
    let connection = open(&p.database())?;
    let total: i64 =
        connection.query_row("SELECT count(*) FROM master_imports", [], |row| row.get(0))?;
    let mut statement = connection.prepare(
        "SELECT import_id,pack_id,version,source_url,upstream_revision,source_path,
                license_identifier,license_text_sha256,manifest_sha256,status,
                review_notes,created_at,reviewed_at
         FROM master_imports ORDER BY created_at DESC,import_id LIMIT ?1",
    )?;
    let rows = statement.query_map([limit as i64], |row| {
        Ok(serde_json::json!({
            "import_id":row.get::<_,String>(0)?,
            "pack_id":row.get::<_,String>(1)?,
            "version":row.get::<_,String>(2)?,
            "source_url":row.get::<_,String>(3)?,
            "upstream_revision":row.get::<_,String>(4)?,
            "source_path":row.get::<_,String>(5)?,
            "license_identifier":row.get::<_,String>(6)?,
            "license_text_sha256":row.get::<_,Option<String>>(7)?,
            "manifest_sha256":row.get::<_,String>(8)?,
            "status":row.get::<_,String>(9)?,
            "review_notes":row.get::<_,Option<String>>(10)?,
            "created_at":row.get::<_,i64>(11)?,
            "reviewed_at":row.get::<_,Option<i64>>(12)?,
        }))
    })?;
    let imports = rows.collect::<Result<Vec<_>, _>>()?;
    Ok(serde_json::json!({
        "imports":imports,
        "total":total,
        "truncated":total as usize > limit
    }))
}

pub fn get_master_import_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
) -> Result<serde_json::Value, LkeError> {
    if import_id.len() > 128 || import_id.chars().any(char::is_control) {
        return Err(LkeError::Input("invalid import ID".into()));
    }
    let connection = open(&p.database())?;
    let row: Option<MasterImportRow> = connection
        .query_row(
            "SELECT import_id,pack_id,version,source_url,upstream_revision,source_path,
                    license_identifier,license_text_sha256,manifest_json,manifest_sha256,
                    status,created_at,reviewed_at
             FROM master_imports WHERE import_id=?1",
            [import_id],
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
                    row.get(9)?,
                    row.get(10)?,
                    row.get(11)?,
                    row.get(12)?,
                ))
            },
        )
        .optional()?;
    let (
        id,
        pack_id,
        version,
        source_url,
        upstream_revision,
        source_path,
        license_identifier,
        license_text_sha256,
        manifest_json,
        manifest_sha256,
        status,
        created_at,
        reviewed_at,
    ) = row.ok_or_else(|| LkeError::NotFound("skill import not found".into()))?;
    let manifest: serde_json::Value = serde_json::from_str(&manifest_json)?;
    Ok(serde_json::json!({
        "import_id":id,
        "pack_id":pack_id,
        "version":version,
        "source_url":source_url,
        "upstream_revision":upstream_revision,
        "source_path":source_path,
        "license_identifier":license_identifier,
        "license_text_sha256":license_text_sha256,
        "manifest_sha256":manifest_sha256,
        "status":status,
        "created_at":created_at,
        "reviewed_at":reviewed_at,
        "manifest":manifest,
        "execution":"disabled"
    }))
}

pub fn revise_master_import_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
    expected_manifest_sha256: &str,
    input: &MasterImportInput,
) -> Result<serde_json::Value, LkeError> {
    if import_id.len() > 128
        || expected_manifest_sha256.len() != 64
        || !expected_manifest_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(LkeError::Input(
            "invalid quarantined import revision request".into(),
        ));
    }
    let manifest_json = validate_master_import(input)?;
    let new_hash = sha(manifest_json.as_bytes());
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current: Option<(String, String, String, String, i64)> = transaction
        .query_row(
            "SELECT pack_id,version,manifest_sha256,status,length(CAST(manifest_json AS BLOB))
         FROM master_imports WHERE import_id=?1",
            [import_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let (pack_id, version, current_hash, status, current_bytes) =
        current.ok_or_else(|| LkeError::NotFound("skill import not found".into()))?;
    if current_hash != expected_manifest_sha256 || status != "quarantined" {
        return Err(LkeError::Conflict(
            "only the exact quarantined manifest can be revised".into(),
        ));
    }
    if input.pack_id != pack_id || input.version != version {
        return Err(LkeError::Input(
            "a quarantined correction must retain its pack ID and version".into(),
        ));
    }
    let reserved_pack_id: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND origin<>'external')",
        [&pack_id],
        |row| row.get(0),
    )?;
    if reserved_pack_id {
        return Err(LkeError::Conflict(
            "external imports cannot replace bundled or local Master packs".into(),
        ));
    }
    let total_bytes: i64 = transaction.query_row(
        "SELECT COALESCE(sum(length(CAST(manifest_json AS BLOB))),0) FROM master_imports",
        [],
        |row| row.get(0),
    )?;
    if total_bytes
        .saturating_sub(current_bytes)
        .saturating_add(manifest_json.len() as i64)
        > 25 * 1024 * 1024
    {
        return Err(LkeError::Quota(
            "Master import quarantine is at its bounded capacity".into(),
        ));
    }
    let at = now()?;
    let changed = transaction.execute(
        "UPDATE master_imports SET
             source_url=?1,upstream_revision=?2,source_path=?3,license_identifier=?4,
             license_text_sha256=?5,manifest_json=?6,manifest_sha256=?7,
             review_notes=NULL,reviewed_at=NULL
         WHERE import_id=?8 AND manifest_sha256=?9 AND status='quarantined'",
        rusqlite::params![
            input.source_url,
            input.upstream_revision,
            input.source_path,
            input.license_identifier,
            input.license_text_sha256,
            manifest_json,
            new_hash,
            import_id,
            expected_manifest_sha256
        ],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "quarantined import changed during correction".into(),
        ));
    }
    audit(
        &transaction,
        "master",
        "master_import_manifest_revised",
        import_id,
        at,
        &serde_json::json!({
            "previous_manifest_sha256":current_hash,
            "manifest_sha256":new_hash,
            "pack_id":pack_id,
            "version":version
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "import_id":import_id,
        "pack_id":pack_id,
        "version":version,
        "manifest_sha256":new_hash,
        "status":"quarantined",
        "license_candidate_eligible":valid_import_license(
            &input.license_identifier,
            input.license_text_sha256.as_deref()
        ),
        "requires_new_review":true,
        "active":false
    }))
}

pub fn review_master_import_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
    expected_manifest_sha256: &str,
    decision: &str,
    license_reviewed: bool,
    notes: Option<&str>,
) -> Result<serde_json::Value, LkeError> {
    if import_id.len() > 128
        || expected_manifest_sha256.len() != 64
        || !expected_manifest_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
        || !["approve", "reject"].contains(&decision)
        || notes.is_some_and(|value| value.len() > 1000 || sensitive(value))
    {
        return Err(LkeError::Input("invalid skill import review".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, String, Option<String>, String)> = transaction
        .query_row(
            "SELECT manifest_sha256,license_identifier,license_text_sha256,status
           FROM master_imports WHERE import_id=?1",
            [import_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let (manifest_sha256, license_identifier, license_text_sha256, status) =
        row.ok_or_else(|| LkeError::NotFound("skill import not found".into()))?;
    if manifest_sha256 != expected_manifest_sha256 || status != "quarantined" {
        return Err(LkeError::Conflict(
            "import changed or is no longer awaiting review".into(),
        ));
    }
    if decision == "approve"
        && (!license_reviewed
            || !valid_import_license(&license_identifier, license_text_sha256.as_deref()))
    {
        return Err(LkeError::Input("approval requires an owner-confirmed recognized license and any required license text hash".into()));
    }
    let next_status = if decision == "approve" {
        "approved_pending_activation"
    } else {
        "rejected"
    };
    let at = now()?;
    let notes_json = notes.map(str::to_owned);
    let changed = transaction.execute(
        "UPDATE master_imports SET status=?1,review_notes=?2,reviewed_at=?3
         WHERE import_id=?4 AND manifest_sha256=?5 AND status='quarantined'",
        rusqlite::params![
            next_status,
            notes_json,
            at,
            import_id,
            expected_manifest_sha256
        ],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "import review lost a concurrent update".into(),
        ));
    }
    audit(
        &transaction,
        "master",
        if decision == "approve" {
            "master_import_license_approved"
        } else {
            "master_import_rejected"
        },
        import_id,
        at,
        &serde_json::json!({
            "manifest_sha256":manifest_sha256,
            "license_reviewed":license_reviewed,
            "notes_present":notes.is_some(),
            "result":next_status
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "import_id":import_id,
        "manifest_sha256":manifest_sha256,
        "status":next_status,
        "active":false,
        "execution":"disabled"
    }))
}

fn activate_master_import_in_transaction(
    transaction: &rusqlite::Transaction<'_>,
    import_id: &str,
    expected_manifest_sha256: &str,
    at: i64,
) -> Result<serde_json::Value, LkeError> {
    let row: Option<MasterImportActivationRow> = transaction
        .query_row(
            "SELECT pack_id,version,manifest_json,manifest_sha256,status,
                        license_identifier,license_text_sha256
                 FROM master_imports WHERE import_id=?1",
            [import_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            },
        )
        .optional()?;
    let (
        pack_id,
        version,
        manifest_json,
        manifest_sha256,
        status,
        license_identifier,
        license_text_sha256,
    ) = row.ok_or_else(|| LkeError::NotFound("skill import not found".into()))?;
    if manifest_sha256 != expected_manifest_sha256
        || !["approved_pending_activation", "activated"].contains(&status.as_str())
    {
        return Err(LkeError::Conflict(
            "import is not owner-approved for this exact manifest".into(),
        ));
    }
    if !valid_import_license(&license_identifier, license_text_sha256.as_deref()) {
        return Err(LkeError::Input(
            "import license is not eligible for activation".into(),
        ));
    }
    let manifest: MasterImportInput = serde_json::from_str(&manifest_json)?;
    let canonical = validate_master_import(&manifest)?;
    if sha(canonical.as_bytes()) != manifest_sha256
        || manifest.pack_id != pack_id
        || manifest.version != version
    {
        return Err(LkeError::Integrity(
            "staged import manifest no longer matches its owner-reviewed hash".into(),
        ));
    }
    let reserved_pack_id: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND origin<>'external')",
        [&pack_id],
        |row| row.get(0),
    )?;
    if reserved_pack_id {
        return Err(LkeError::Conflict(
            "external imports cannot replace bundled or local Master packs".into(),
        ));
    }
    let existing: Option<(String, String, String, i64)> = transaction
        .query_row(
            "SELECT manifest_sha256,origin,review_state,active
             FROM master_packs WHERE pack_id=?1 AND version=?2",
            rusqlite::params![pack_id, version],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    if let Some((installed_hash, origin, review_state, active)) = &existing {
        if installed_hash != &manifest_sha256
            || origin != "external"
            || review_state != "owner_approved"
        {
            return Err(LkeError::Conflict(
                "installed pack version does not match the reviewed import".into(),
            ));
        }
        if *active == 1 && status == "activated" {
            return Ok(serde_json::json!({
                "import_id":import_id,
                "pack_id":pack_id,
                "version":version,
                "manifest_sha256":manifest_sha256,
                "status":"activated",
                "active":true,
                "execution":"disabled"
            }));
        }
    }
    transaction.execute(
        "UPDATE master_skills SET active=0,status='superseded'
         WHERE pack_id=?1 AND active=1 AND version<>?2",
        rusqlite::params![pack_id, version],
    )?;
    transaction.execute(
        "UPDATE master_packs SET active=0 WHERE pack_id=?1 AND active=1 AND version<>?2",
        rusqlite::params![pack_id, version],
    )?;
    transaction.execute(
        "UPDATE master_imports SET status='approved_pending_activation'
         WHERE pack_id=?1 AND status='activated' AND version<>?2",
        rusqlite::params![pack_id, version],
    )?;
    if existing.is_none() {
        transaction.execute(
            "INSERT INTO master_packs(pack_id,version,origin,review_state,manifest_sha256,active)
             VALUES(?1,?2,'external','owner_approved',?3,0)",
            rusqlite::params![pack_id, version, manifest_sha256],
        )?;
        for skill in &manifest.skills {
            let stable_key = format!("{}::{}", pack_id, skill.id);
            let content = serde_json::json!({
                "id":stable_key,
                "title":skill.title,
                "description":skill.description,
                "version":version,
                "origin":"external",
                "trust":"owner_approved",
                "status":"active",
                "protected":false,
                "triggers":[],
                "steps":[skill.content_markdown],
                "anti_patterns":[],
                "verification":[],
                "related":[],
                "requires":[],
                "source":{
                    "kind":"external",
                    "path":manifest.source_path,
                    "url":manifest.source_url,
                    "revision":manifest.upstream_revision
                },
                "execution":"text_only",
                "license_state":"owner_reviewed",
                "license_identifier":manifest.license_identifier,
                "content_markdown":skill.content_markdown
            });
            transaction.execute(
                "INSERT INTO master_skills(skill_id,pack_id,version,title,description,
                    content_json,trust_state,status,protected,active)
                 VALUES(?1,?2,?3,?4,?5,?6,'owner_approved','inactive',0,0)",
                rusqlite::params![
                    stable_key,
                    pack_id,
                    version,
                    skill.title,
                    skill.description,
                    serde_json::to_string(&content)?,
                ],
            )?;
            transaction.execute(
                "INSERT INTO master_fts(kind,item_id,title,description) VALUES('skill',?1,?2,?3)",
                rusqlite::params![stable_key, skill.title, skill.description],
            )?;
        }
    }
    for skill in &manifest.skills {
        let stable_key = format!("{}::{}", pack_id, skill.id);
        transaction.execute(
            "DELETE FROM master_skill_resources WHERE skill_id=?1 AND version=?2",
            rusqlite::params![stable_key, version],
        )?;
    }
    for resource in &manifest.resources {
        let stable_key = format!("{}::{}", pack_id, resource.skill_id);
        let content_sha256 = sha(resource.content_text.as_bytes());
        transaction.execute(
            "INSERT INTO master_skill_resources(
                skill_id,version,resource_id,normalized_rel_path,media_type,content_sha256,
                content_text,byte_len,execution_policy
             ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'text_only')",
            rusqlite::params![
                stable_key,
                version,
                resource.resource_id,
                resource.path,
                resource.media_type,
                content_sha256,
                resource.content_text,
                resource.content_text.len() as i64
            ],
        )?;
    }
    transaction.execute(
        "UPDATE master_packs SET active=1 WHERE pack_id=?1 AND version=?2",
        rusqlite::params![pack_id, version],
    )?;
    let active_skills = transaction.execute(
        "UPDATE master_skills SET active=1,status='active',trust_state='owner_approved'
         WHERE pack_id=?1 AND version=?2",
        rusqlite::params![pack_id, version],
    )?;
    if active_skills != manifest.skills.len() {
        return Err(LkeError::Integrity(
            "installed pack skill count does not match its reviewed manifest".into(),
        ));
    }
    let changed = transaction.execute(
        "UPDATE master_imports SET status='activated',reviewed_at=?1
         WHERE import_id=?2 AND manifest_sha256=?3
           AND status IN('approved_pending_activation','activated')",
        rusqlite::params![at, import_id, manifest_sha256],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "skill import changed during activation".into(),
        ));
    }
    transaction.execute(
        "INSERT INTO master_pack_activation_history(
            import_id,pack_id,version,manifest_sha256,event_type,created_at
         ) VALUES(?1,?2,?3,?4,'activated',?5)",
        rusqlite::params![import_id, pack_id, version, manifest_sha256, at],
    )?;
    audit(
        transaction,
        "master",
        "master_import_activated",
        import_id,
        at,
        &serde_json::json!({
            "manifest_sha256":manifest_sha256,
            "pack_id":pack_id,
            "version":version,
            "skill_count":manifest.skills.len(),
            "license_identifier":license_identifier
        })
        .to_string(),
    )?;
    Ok(serde_json::json!({
        "import_id":import_id,
        "pack_id":pack_id,
        "version":version,
        "manifest_sha256":manifest_sha256,
        "status":"activated",
        "active":true,
        "skill_count":active_skills,
        "execution":"disabled"
    }))
}

pub fn activate_master_import_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
    expected_manifest_sha256: &str,
) -> Result<serde_json::Value, LkeError> {
    if expected_manifest_sha256.len() != 64
        || !expected_manifest_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(LkeError::Input("invalid skill import manifest hash".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let result = activate_master_import_in_transaction(
        &transaction,
        import_id,
        expected_manifest_sha256,
        now()?,
    )?;
    transaction.commit()?;
    Ok(result)
}

pub fn rollback_master_import_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
    expected_manifest_sha256: &str,
) -> Result<serde_json::Value, LkeError> {
    if expected_manifest_sha256.len() != 64
        || !expected_manifest_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(LkeError::Input("invalid skill import manifest hash".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, String, String)> = transaction
        .query_row(
            "SELECT pack_id,version,status FROM master_imports
             WHERE import_id=?1 AND manifest_sha256=?2",
            rusqlite::params![import_id, expected_manifest_sha256],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let (pack_id, version, status) =
        row.ok_or_else(|| LkeError::NotFound("skill import not found".into()))?;
    if status != "activated" {
        return Err(LkeError::Conflict(
            "only the active approved pack version can be rolled back".into(),
        ));
    }
    let active: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND version=?2 AND active=1)",
        rusqlite::params![pack_id, version],
        |row| row.get(0),
    )?;
    if !active {
        return Err(LkeError::Conflict(
            "approved import is not the active pack version".into(),
        ));
    }
    let previous: Option<(String, String)> = transaction
        .query_row(
            "SELECT i.import_id,i.manifest_sha256
             FROM master_pack_activation_history h
             JOIN master_imports i ON i.import_id=h.import_id
             JOIN master_packs p ON p.pack_id=i.pack_id AND p.version=i.version
             WHERE h.pack_id=?1 AND h.import_id<>?2 AND h.event_type='activated'
               AND h.event_id=(
                   SELECT max(latest.event_id)
                   FROM master_pack_activation_history latest
                   WHERE latest.import_id=h.import_id
               )
               AND i.status='approved_pending_activation'
               AND p.origin='external' AND p.active=0
             ORDER BY h.event_id DESC LIMIT 1",
            rusqlite::params![pack_id, import_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let at = now()?;
    let result = if let Some((previous_id, previous_hash)) = previous {
        let activated =
            activate_master_import_in_transaction(&transaction, &previous_id, &previous_hash, at)?;
        transaction.execute(
            "INSERT INTO master_pack_activation_history(
                import_id,pack_id,version,manifest_sha256,event_type,created_at
             ) VALUES(?1,?2,?3,?4,'rolled_back',?5)",
            rusqlite::params![import_id, pack_id, version, expected_manifest_sha256, at],
        )?;
        audit(
            &transaction,
            "master",
            "master_import_rolled_back",
            import_id,
            at,
            &serde_json::json!({
                "from_version":version,
                "to_version":activated["version"],
                "restored_import_id":previous_id,
                "manifest_sha256":expected_manifest_sha256
            })
            .to_string(),
        )?;
        serde_json::json!({
            "import_id":import_id,
            "status":"rolled_back",
            "active_version":activated["version"],
            "restored_import_id":previous_id,
            "active":true
        })
    } else {
        transaction.execute(
            "UPDATE master_skills SET active=0,status='revoked'
             WHERE pack_id=?1 AND version=?2 AND active=1",
            rusqlite::params![pack_id, version],
        )?;
        transaction.execute(
            "UPDATE master_packs SET active=0 WHERE pack_id=?1 AND version=?2 AND active=1",
            rusqlite::params![pack_id, version],
        )?;
        transaction.execute(
            "UPDATE master_imports SET status='approved_pending_activation'
             WHERE import_id=?1 AND manifest_sha256=?2 AND status='activated'",
            rusqlite::params![import_id, expected_manifest_sha256],
        )?;
        transaction.execute(
            "INSERT INTO master_pack_activation_history(
                import_id,pack_id,version,manifest_sha256,event_type,created_at
             ) VALUES(?1,?2,?3,?4,'disabled',?5)",
            rusqlite::params![import_id, pack_id, version, expected_manifest_sha256, at],
        )?;
        audit(
            &transaction,
            "master",
            "master_import_rolled_back",
            import_id,
            at,
            &serde_json::json!({
                "from_version":version,
                "to_version":null,
                "manifest_sha256":expected_manifest_sha256
            })
            .to_string(),
        )?;
        serde_json::json!({
            "import_id":import_id,
            "status":"rolled_back",
            "active_version":null,
            "active":false
        })
    };
    transaction.commit()?;
    Ok(result)
}

pub fn revoke_master_import_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
    expected_manifest_sha256: &str,
) -> Result<serde_json::Value, LkeError> {
    if expected_manifest_sha256.len() != 64
        || !expected_manifest_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(LkeError::Input("invalid skill import manifest hash".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, String, String, String, i64)> = transaction
        .query_row(
            "SELECT i.pack_id,i.version,i.status,p.origin,p.active
             FROM master_imports i JOIN master_packs p
               ON p.pack_id=i.pack_id AND p.version=i.version
             WHERE i.import_id=?1 AND i.manifest_sha256=?2",
            rusqlite::params![import_id, expected_manifest_sha256],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let (pack_id, version, status, origin, active) =
        row.ok_or_else(|| LkeError::NotFound("installed skill import not found".into()))?;
    if origin != "external" {
        return Err(LkeError::Conflict(
            "bundled or local Master packs cannot be revoked through external import controls"
                .into(),
        ));
    }
    if !["activated", "approved_pending_activation"].contains(&status.as_str()) {
        return Err(LkeError::Conflict(
            "only an installed, owner-reviewed external version can be revoked".into(),
        ));
    }
    let at = now()?;
    transaction.execute(
        "UPDATE master_skills SET active=0,status='revoked'
         WHERE pack_id=?1 AND version=?2",
        rusqlite::params![pack_id, version],
    )?;
    transaction.execute(
        "UPDATE master_packs SET active=0,review_state='revoked'
         WHERE pack_id=?1 AND version=?2 AND origin='external'",
        rusqlite::params![pack_id, version],
    )?;
    let changed = transaction.execute(
        "UPDATE master_imports SET status='rejected',review_notes='revoked by owner',reviewed_at=?1
         WHERE import_id=?2 AND manifest_sha256=?3
           AND status IN('activated','approved_pending_activation')",
        rusqlite::params![at, import_id, expected_manifest_sha256],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "skill import changed during revocation".into(),
        ));
    }
    transaction.execute(
        "INSERT INTO master_pack_activation_history(
            import_id,pack_id,version,manifest_sha256,event_type,created_at
         ) VALUES(?1,?2,?3,?4,'disabled',?5)",
        rusqlite::params![import_id, pack_id, version, expected_manifest_sha256, at],
    )?;
    audit(
        &transaction,
        "master",
        "master_import_revoked",
        import_id,
        at,
        &serde_json::json!({
            "pack_id":pack_id,
            "version":version,
            "manifest_sha256":expected_manifest_sha256,
            "was_active":active==1
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "import_id":import_id,
        "pack_id":pack_id,
        "version":version,
        "status":"revoked",
        "active":false,
        "execution":"disabled"
    }))
}

pub fn master_skill_inventory(p: &DataPaths, limit: usize) -> Result<serde_json::Value, LkeError> {
    master_skill_inventory_page(p, 0, limit, None)
}

pub fn master_skill_inventory_page(
    p: &DataPaths,
    offset: usize,
    limit: usize,
    query: Option<&str>,
) -> Result<serde_json::Value, LkeError> {
    if !(1..=50).contains(&limit) || offset > 100_000 {
        return Err(LkeError::Input(
            "skill inventory page is out of range".into(),
        ));
    }
    if query.is_some_and(|value| value.len() > 256 || value.chars().any(char::is_control)) {
        return Err(LkeError::Input("skill inventory query is invalid".into()));
    }
    let query = query.map(str::trim).filter(|value| !value.is_empty());
    let connection = open(&p.database())?;
    let pack_count: i64 =
        connection.query_row("SELECT count(*) FROM master_packs", [], |row| row.get(0))?;
    let active_pack_count: i64 = connection.query_row(
        "SELECT count(*) FROM master_packs WHERE active=1",
        [],
        |row| row.get(0),
    )?;
    let mut pack_statement = connection.prepare(
        "SELECT p.pack_id,p.version,p.origin,p.review_state,p.manifest_sha256,p.active,
                count(s.skill_id),coalesce(sum(CASE WHEN s.active=1 THEN 1 ELSE 0 END),0)
         FROM master_packs p LEFT JOIN master_skills s
           ON s.pack_id=p.pack_id AND s.version=p.version
         GROUP BY p.pack_id,p.version
         ORDER BY p.active DESC,p.origin,p.pack_id,p.version DESC LIMIT ?1",
    )?;
    let packs = pack_statement
        .query_map([limit as i64], |row| {
            Ok(serde_json::json!({
                "pack_id":row.get::<_,String>(0)?,
                "version":row.get::<_,String>(1)?,
                "origin":row.get::<_,String>(2)?,
                "review_state":row.get::<_,String>(3)?,
                "manifest_sha256":row.get::<_,String>(4)?,
                "active":row.get::<_,i64>(5)?==1,
                "skill_count":row.get::<_,i64>(6)?,
                "active_skills":row.get::<_,i64>(7)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let pack = packs.first().cloned();

    let skill_count: i64 = connection.query_row(
        "SELECT count(*) FROM master_skills s JOIN master_packs p
           ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE (p.active=1 OR p.origin='original')
           AND (?1 IS NULL OR instr(lower(s.title||' '||s.description),lower(?1))>0)",
        [query],
        |row| row.get(0),
    )?;
    let mut skill_statement = connection.prepare(
        "SELECT s.skill_id,s.version,s.title,s.description,s.trust_state,s.status,
                s.protected,s.active,s.content_json,s.pack_id
         FROM master_skills s JOIN master_packs p
           ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE (p.active=1 OR p.origin='original')
           AND (?1 IS NULL OR instr(lower(s.title||' '||s.description),lower(?1))>0)
         ORDER BY p.active DESC,p.origin,p.pack_id,s.version DESC,s.skill_id LIMIT ?2 OFFSET ?3",
    )?;
    let skills = skill_statement
        .query_map(rusqlite::params![query, limit as i64, offset as i64], |row| {
            let content_json: String = row.get(8)?;
            let mut content: serde_json::Value =
                serde_json::from_str(&content_json).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        8,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?;
            let trust_state: String = row.get(4)?;
            let status: String = row.get(5)?;
            let protected = row.get::<_, i64>(6)? == 1;
            content["trust"] = serde_json::json!(trust_state.as_str());
            content["status"] = serde_json::json!(status.as_str());
            content["protected"] = serde_json::json!(protected);
            Ok(serde_json::json!({
                "stable_key":row.get::<_,String>(0)?,
                "revision":row.get::<_,String>(1)?,
                "title":row.get::<_,String>(2)?,
                "description":row.get::<_,String>(3)?,
                "trust_state":trust_state,
                "status":status,
                "protected":protected,
                "license_state":content.get("license_state").and_then(|value|value.as_str()).unwrap_or("repository_license_undecided"),
                "license_identifier":content.get("license_identifier").and_then(|value|value.as_str()),
                "active":row.get::<_,i64>(7)?==1,
                "pack_id":row.get::<_,String>(9)?,
                "pack_version":row.get::<_,String>(1)?,
                "skill":content
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let planned_topics: i64 =
        connection.query_row("SELECT count(*) FROM master_catalog", [], |row| row.get(0))?;
    let next_offset = if offset.saturating_add(skills.len()) < skill_count as usize {
        Some(offset.saturating_add(skills.len()))
    } else {
        None
    };
    let truncated = next_offset.is_some();
    Ok(serde_json::json!({
        "pack":pack,
        "packs":packs,
        "packs_total":pack_count,
        "active_packs":active_pack_count,
        "packs_truncated":pack_count>limit as i64,
        "skills":skills,
        "skill_count":skill_count,
        "offset":offset,
        "query":query.unwrap_or(""),
        "next_offset":next_offset,
        "truncated":truncated,
        "planned_topics":planned_topics
    }))
}

pub fn dashboard_audit_events(
    p: &DataPaths,
    scope_id: Option<&str>,
    limit: usize,
) -> Result<serde_json::Value, LkeError> {
    if !(1..=100).contains(&limit) {
        return Err(LkeError::Input("audit limit must be 1–100".into()));
    }
    let connection = open(&p.database())?;
    if let Some(scope_id) = scope_id {
        let exists: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM scopes WHERE id=?1)",
            [scope_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(LkeError::NotFound("scope not found".into()));
        }
    }
    let mut statement = connection.prepare(
        "SELECT e.id,e.scope_id,s.plane,e.action,e.object_id,e.created_at
         FROM audit_events e JOIN scopes s ON s.id=e.scope_id
         WHERE (?1 IS NULL OR e.scope_id=?1)
         ORDER BY e.created_at DESC,e.id DESC LIMIT ?2",
    )?;
    let events = statement
        .query_map(rusqlite::params![scope_id, limit as i64], |row| {
            Ok(serde_json::json!({
                "event_id":row.get::<_,String>(0)?,
                "scope_id":row.get::<_,String>(1)?,
                "plane":row.get::<_,String>(2)?,
                "action":row.get::<_,String>(3)?,
                "object_id":row.get::<_,Option<String>>(4)?,
                "created_at":row.get::<_,i64>(5)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(serde_json::json!({
        "events":events,
        "truncated":events.len()==limit,
        "metadata_redacted":true
    }))
}

fn scope_purge_snapshot(
    connection: &Connection,
    scope_id: &str,
) -> Result<serde_json::Value, LkeError> {
    let mut hasher = Sha256::new();
    hasher.update(scope_id.as_bytes());
    let mut counts = BTreeMap::<String, i64>::new();
    let mut total_bytes = 0usize;
    let mut statement = connection.prepare(
        "SELECT kind,payload FROM (
            SELECT 'nodes' AS kind,json_array(id,canonical_key,node_type,created_at) AS payload
                FROM nodes WHERE scope_id=?1
            UNION ALL SELECT 'revisions',json_array(node_id,revision,title,content_sha256,verification,state,created_at,is_current)
                FROM node_revisions WHERE scope_id=?1
            UNION ALL SELECT 'node_redirects',json_array(source_id,target_id,created_at)
                FROM node_redirects WHERE scope_id=?1
            UNION ALL SELECT 'evidence',json_array(id,source_ref,created_at)
                FROM evidence WHERE scope_id=?1
            UNION ALL SELECT 'revision_evidence',json_array(node_id,revision,evidence_id)
                FROM revision_evidence WHERE scope_id=?1
            UNION ALL SELECT 'edges',json_array(id,source_id,target_id,relation,created_at)
                FROM edges WHERE scope_id=?1
            UNION ALL SELECT 'edge_evidence',json_array(edge_id,evidence_id)
                FROM edge_evidence WHERE scope_id=?1
            UNION ALL SELECT 'idempotency',json_array(actor,key,hash,result_json,created_at)
                FROM idempotency WHERE scope_id=?1
            UNION ALL SELECT 'audit_events',json_array(id,action,object_id,created_at,metadata_json)
                FROM audit_events WHERE scope_id=?1
            UNION ALL SELECT 'conflicts',json_array(conflict_id,node_id,base_revision,candidate_title,candidate_content,candidate_sha256,evidence_id,reported_by,state,resolution_revision,resolution_note,created_at,resolved_at)
                FROM conflicts WHERE scope_id=?1
            UNION ALL SELECT 'memory_pins',json_array(node_id,pinned_at,reason,created_by)
                FROM memory_pins WHERE scope_id=?1
            UNION ALL SELECT 'memory_feedback',json_array(feedback_id,node_id,revision,agent_id,useful,reason,created_at)
                FROM memory_feedback WHERE scope_id=?1
            UNION ALL SELECT 'compaction_plans',json_array(plan_id,node_id,expected_revision,input_revisions_json,proposed_title,proposed_content,expected_hash,state,expires_at,created_at,created_by)
                FROM compaction_plans WHERE scope_id=?1
            UNION ALL SELECT 'compaction_operations',json_array(operation_id,plan_id,node_id,previous_revision,previous_state,new_revision,created_at,undone_at)
                FROM compaction_operations WHERE scope_id=?1
            UNION ALL SELECT 'retention_plans',json_array(plan_id,older_than_days,keep_revisions,cutoff_at,candidates_json,candidate_count,estimated_bytes,truncated,expected_hash,state,created_at,expires_at)
                FROM retention_plans WHERE scope_id=?1
            UNION ALL SELECT 'sessions',json_array(id,agent_id,goal,branch,commit_sha,status,latest_sequence,created_at,updated_at)
                FROM sessions WHERE scope_id=?1
            UNION ALL SELECT 'checkpoints',json_array(id,session_id,sequence,summary_json,created_at)
                FROM checkpoints WHERE scope_id=?1
            UNION ALL SELECT 'handovers',json_array(id,session_id,summary_json,branch,commit_sha,state,created_at)
                FROM handovers WHERE scope_id=?1
            UNION ALL SELECT 'skill_feedback',json_array(feedback_id,skill_id,version,agent_id,useful,evidence_ref,reason,created_at)
                FROM skill_feedback WHERE scope_id=?1
            UNION ALL SELECT 'graph_merge_undo',json_array(merge_id,source_id,target_id,snapshot_json,post_hash,state,created_at,undone_at)
                FROM graph_merge_undo WHERE scope_id=?1
            UNION ALL SELECT 'project_skill_links',json_array(link_id,skill_id,version,relation,evidence_id,reason,state,created_at,updated_at)
                FROM project_skill_links WHERE scope_id=?1
        ) ORDER BY kind,payload LIMIT 100001",
    )?;
    let mut rows = statement.query([scope_id])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let payload: String = row.get(1)?;
        total_bytes = total_bytes
            .saturating_add(kind.len())
            .saturating_add(payload.len());
        if counts.values().sum::<i64>() >= 100_000 || total_bytes > 64 * 1024 * 1024 {
            return Err(LkeError::Quota(
                "scope purge preview exceeds its 100,000-record or 64 MiB safety bound".into(),
            ));
        }
        hasher.update(kind.as_bytes());
        hasher.update([0]);
        hasher.update(payload.as_bytes());
        hasher.update([0]);
        *counts.entry(kind).or_default() += 1;
    }
    Ok(serde_json::json!({
        "counts":counts,
        "total_records":counts.values().sum::<i64>(),
        "expected_hash":format!("{:x}",hasher.finalize()),
        "hashed_bytes":total_bytes
    }))
}

pub fn scope_purge_preview(p: &DataPaths, scope_id: &str) -> Result<serde_json::Value, LkeError> {
    let connection = open(&p.database())?;
    let plane: Option<String> = connection
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    let plane = plane.ok_or_else(|| LkeError::NotFound("scope not found".into()))?;
    if plane == "master" {
        return Err(LkeError::Conflict(
            "the protected Master Brain scope cannot be purged".into(),
        ));
    }
    let snapshot = scope_purge_snapshot(&connection, scope_id)?;
    Ok(serde_json::json!({
        "scope_id":scope_id,
        "plane":plane,
        "counts":snapshot["counts"],
        "total_records":snapshot["total_records"],
        "expected_hash":snapshot["expected_hash"],
        "backup_notice":"Apply creates a verified full-database backup. That backup still contains the data being purged and must be removed separately when its retention period ends."
    }))
}

pub fn purge_scope_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    expected_hash: &str,
    confirmation: &str,
) -> Result<serde_json::Value, LkeError> {
    if expected_hash.len() != 64 || !expected_hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(LkeError::Input("invalid scope purge hash".into()));
    }
    if confirmation != format!("PURGE SCOPE {scope_id}") {
        return Err(LkeError::Input(
            "scope purge confirmation phrase does not match".into(),
        ));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let plane: Option<String> = transaction
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    let plane = plane.ok_or_else(|| LkeError::NotFound("scope not found".into()))?;
    if plane == "master" {
        return Err(LkeError::Conflict(
            "the protected Master Brain scope cannot be purged".into(),
        ));
    }
    let snapshot = scope_purge_snapshot(&transaction, scope_id)?;
    if snapshot["expected_hash"].as_str() != Some(expected_hash) {
        return Err(LkeError::Conflict(
            "scope data changed after the purge preview; create a new preview".into(),
        ));
    }
    let backup_path = p
        .backups
        .join(format!("lke-before-purge-{}.sqlite3", Uuid::new_v4()));
    let backup_path_text = backup_path
        .to_str()
        .ok_or_else(|| LkeError::Input("backup path is not valid Unicode".into()))?;
    let backup_file = backup(p, Some(backup_path_text))?;

    for table in [
        "conflicts",
        "graph_merge_undo",
        "compaction_operations",
        "compaction_plans",
        "retention_plans",
        "project_skill_links",
        "skill_feedback",
        "memory_feedback",
        "memory_pins",
        "revision_evidence",
        "edge_evidence",
        "edges",
        "node_redirects",
        "node_revisions",
        "evidence",
        "nodes",
        "idempotency",
        "handovers",
        "checkpoints",
        "sessions",
    ] {
        let sql = format!("DELETE FROM {table} WHERE scope_id=?1");
        transaction.execute(&sql, [scope_id])?;
    }
    transaction.execute("DELETE FROM node_fts WHERE scope_id=?1", [scope_id])?;
    transaction.execute("DELETE FROM audit_events WHERE scope_id=?1", [scope_id])?;
    let at = now()?;
    audit(
        &transaction,
        "master",
        "scope_data_purged",
        scope_id,
        at,
        &serde_json::json!({
            "scope_id":scope_id,
            "plane":plane,
            "expected_hash":expected_hash,
            "deleted_counts":snapshot["counts"]
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "scope_id":scope_id,
        "plane":plane,
        "state":"purged",
        "deleted_counts":snapshot["counts"],
        "backup_file":backup_file.to_string_lossy(),
        "backup_contains_pre_purge_data":true,
        "backup_notice":"The verified backup still contains the purged data. Remove it separately when its retention period ends."
    }))
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct GraphMergeSnapshot {
    nodes: Vec<GraphMergeNodeSnapshot>,
    edges: Vec<GraphMergeEdgeSnapshot>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct GraphMergeNodeSnapshot {
    id: String,
    canonical_key: String,
    node_type: String,
    revisions: Vec<GraphMergeRevisionSnapshot>,
    revision_evidence: Vec<(i64, String)>,
    pin: Option<GraphMergePinSnapshot>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct GraphMergeRevisionSnapshot {
    revision: i64,
    title: String,
    content_sha256: String,
    verification: String,
    state: String,
    is_current: bool,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct GraphMergePinSnapshot {
    pinned_at: i64,
    reason: String,
    created_by: String,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
struct GraphMergeEdgeSnapshot {
    id: String,
    source_id: String,
    target_id: String,
    relation: String,
    created_at: i64,
    evidence_ids: Vec<String>,
}
fn graph_merge_snapshot(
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
fn graph_merge_snapshot_hash(snapshot: &GraphMergeSnapshot) -> Result<String, LkeError> {
    Ok(sha(&serde_json::to_vec(snapshot)?))
}

fn exact_duplicate_hash(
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
        for revision in &node.revisions {
            let changed = transaction.execute(
                "UPDATE node_revisions SET state=?4,is_current=?5
                 WHERE scope_id=?1 AND node_id=?2 AND revision=?3",
                rusqlite::params![
                    scope_id,
                    node.id,
                    revision.revision,
                    revision.state,
                    if revision.is_current { 1_i64 } else { 0_i64 }
                ],
            )?;
            if changed != 1 {
                return Err(LkeError::Conflict(
                    "a graph revision needed for undo no longer exists".into(),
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
    content_sha256: String,
    verification: String,
    title_tokens: BTreeSet<String>,
    content_tokens: BTreeSet<String>,
}
fn similarity_tokens(text: &str) -> BTreeSet<String> {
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
fn token_jaccard(left: &BTreeSet<String>, right: &BTreeSet<String>) -> f64 {
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    let intersection = left.intersection(right).count() as f64;
    let union = left.union(right).count() as f64;
    intersection / union
}
fn text_excerpt(text: &str, maximum_chars: usize) -> String {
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
            "SELECT n.id,n.canonical_key,n.node_type,r.title,r.content,r.content_sha256,r.verification
             FROM nodes n JOIN node_revisions r
               ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
             WHERE n.scope_id=?1 AND r.state='active'
               AND NOT EXISTS(SELECT 1 FROM node_redirects d
                 WHERE d.scope_id=n.scope_id AND (d.source_id=n.id OR d.target_id=n.id))
               AND NOT EXISTS(SELECT 1 FROM conflicts c
                 WHERE c.scope_id=n.scope_id AND c.node_id=n.id AND c.state='open')
               AND NOT EXISTS(SELECT 1 FROM compaction_plans cp
                 WHERE cp.scope_id=n.scope_id AND cp.node_id=n.id AND cp.state='proposed')
             ORDER BY r.created_at DESC,n.id LIMIT 251",
        )?;
        let rows = statement.query_map([scope_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let truncated = rows.len() > 250;
    let nodes = rows
        .into_iter()
        .take(250)
        .map(
            |(id, key, node_type, title, content, content_sha256, verification)| {
                SimilarityCandidateNode {
                    id,
                    key,
                    node_type,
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
            let candidate = serde_json::json!({
                "source_id":&a.id,
                "source_key":&a.key,
                "source_title":&a.title,
                "source_excerpt":text_excerpt(&a.content, 320),
                "target_id":&b.id,
                "target_key":&b.key,
                "target_title":&b.title,
                "target_excerpt":text_excerpt(&b.content, 320),
                "node_type":&a.node_type,
                "score_percent":(score * 100.0).round() as u8,
                "basis":"bounded local token overlap; owner review required"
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
        "method":"local token overlap only; not an embedding or semantic verdict"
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

fn validate_skill_dependencies(skills: &[serde_json::Value]) -> Result<(), LkeError> {
    let mut graph = BTreeMap::<String, Vec<String>>::new();
    for skill in skills {
        let key = skill
            .get("id")
            .and_then(|value| value.as_str())
            .ok_or_else(|| LkeError::Integrity("skill ID is missing".into()))?
            .to_string();
        let dependencies = skill
            .get("requires")
            .and_then(|value| value.as_array())
            .ok_or_else(|| LkeError::Integrity("skill dependencies are missing".into()))?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_string)
                    .ok_or_else(|| LkeError::Integrity("skill dependency ID is invalid".into()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        graph.insert(key, dependencies);
    }
    let mut indegree: BTreeMap<String, usize> = graph.keys().map(|key| (key.clone(), 0)).collect();
    let mut dependents = BTreeMap::<String, Vec<String>>::new();
    for (key, dependencies) in &graph {
        for dependency in dependencies {
            if !graph.contains_key(dependency) {
                return Err(LkeError::Integrity(format!(
                    "skill {key} requires missing skill {dependency}"
                )));
            }
            *indegree
                .get_mut(key)
                .ok_or_else(|| LkeError::Integrity("skill graph is incomplete".into()))? += 1;
            dependents
                .entry(dependency.clone())
                .or_default()
                .push(key.clone());
        }
    }
    let mut ready: VecDeque<String> = indegree
        .iter()
        .filter(|(_, degree)| **degree == 0)
        .map(|(key, _)| key.clone())
        .collect();
    let mut visited = 0usize;
    while let Some(key) = ready.pop_front() {
        visited += 1;
        if let Some(items) = dependents.get(&key) {
            for item in items {
                let degree = indegree
                    .get_mut(item)
                    .ok_or_else(|| LkeError::Integrity("skill graph is incomplete".into()))?;
                *degree -= 1;
                if *degree == 0 {
                    ready.push_back(item.clone());
                }
            }
        }
    }
    if visited != graph.len() {
        return Err(LkeError::Integrity(
            "skill requires graph contains a cycle".into(),
        ));
    }
    Ok(())
}

pub fn approve_bundled_skills_after_dashboard_auth(
    p: &DataPaths,
    expected_manifest_sha256: &str,
) -> Result<serde_json::Value, LkeError> {
    if expected_manifest_sha256.len() != 64 {
        return Err(LkeError::Input("invalid starter pack manifest hash".into()));
    }
    let embedded = crate::seed::validate_embedded()?.manifest_sha256;
    if embedded != expected_manifest_sha256 {
        return Err(LkeError::Conflict(
            "starter pack changed; refresh the review before activation".into(),
        ));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let pack: Option<(String, String, String, String, i64)> = transaction
        .query_row(
            "SELECT pack_id,version,origin,review_state,active FROM master_packs
             WHERE manifest_sha256=?1 ORDER BY version DESC LIMIT 1",
            [expected_manifest_sha256],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let (pack_id, version, origin, review_state, active) =
        pack.ok_or_else(|| LkeError::NotFound("starter pack not found".into()))?;
    if origin != "original" || review_state != "review_required" || active != 0 {
        return Err(LkeError::Conflict(
            "starter pack is not awaiting first owner review".into(),
        ));
    }
    let (_, embedded_pack, _) = crate::seed::embedded_values()?;
    let embedded_skills = embedded_pack["skills"]
        .as_array()
        .ok_or_else(|| LkeError::Integrity("embedded starter skills missing".into()))?;
    let expected: BTreeMap<String, serde_json::Value> = embedded_skills
        .iter()
        .map(|skill| {
            let key = skill
                .get("id")
                .and_then(|value| value.as_str())
                .ok_or_else(|| LkeError::Integrity("embedded skill ID missing".into()))?;
            Ok((key.to_string(), skill.clone()))
        })
        .collect::<Result<_, LkeError>>()?;
    let mut statement = transaction.prepare(
        "SELECT skill_id,title,description,content_json FROM master_skills
         WHERE pack_id=?1 AND version=?2 ORDER BY skill_id",
    )?;
    let rows = statement.query_map(rusqlite::params![pack_id, version], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;
    let stored_rows = rows.collect::<Result<Vec<_>, _>>()?;
    drop(statement);
    if stored_rows.is_empty() || stored_rows.len() > 1000 || stored_rows.len() != expected.len() {
        return Err(LkeError::Integrity(
            "starter skill pack count is outside bounds".into(),
        ));
    }
    let mut skills = Vec::with_capacity(stored_rows.len());
    for (key, title, description, raw) in stored_rows {
        let content: serde_json::Value = serde_json::from_str(&raw)?;
        let expected_content = expected.get(&key).ok_or_else(|| {
            LkeError::Integrity("stored starter skill is not in the manifest".into())
        })?;
        if &content != expected_content
            || content.get("id").and_then(|value| value.as_str()) != Some(key.as_str())
            || content.get("title").and_then(|value| value.as_str()) != Some(title.as_str())
            || content.get("description").and_then(|value| value.as_str())
                != Some(description.as_str())
        {
            return Err(LkeError::Integrity(
                "stored starter skill differs from its reviewed manifest".into(),
            ));
        }
        skills.push(content);
    }
    for skill in &skills {
        if skill.get("origin").and_then(|value| value.as_str()) != Some("original")
            || skill.get("execution").and_then(|value| value.as_str()) != Some("text_only")
            || skill
                .get("source")
                .and_then(|value| value.get("kind"))
                .and_then(|value| value.as_str())
                != Some("local_authored")
        {
            return Err(LkeError::Integrity(
                "starter pack contains non-original or executable guidance".into(),
            ));
        }
    }
    validate_skill_dependencies(&skills)?;
    let other_active: i64 = transaction.query_row(
        "SELECT count(*) FROM master_packs WHERE active=1 AND NOT(pack_id=?1 AND version=?2)",
        rusqlite::params![pack_id, version],
        |row| row.get(0),
    )?;
    if other_active != 0 {
        return Err(LkeError::Conflict(
            "disable the currently active pack before activating a new baseline".into(),
        ));
    }
    let at = now()?;
    let changed = transaction.execute(
        "UPDATE master_skills SET trust_state='owner_approved',status='active',active=1
         WHERE pack_id=?1 AND version=?2 AND active=0 AND trust_state='review_required'",
        rusqlite::params![pack_id, version],
    )?;
    if changed != skills.len() {
        return Err(LkeError::Conflict(
            "starter skill set changed; reload the review".into(),
        ));
    }
    transaction.execute(
        "UPDATE master_packs SET review_state='owner_approved',active=1
         WHERE pack_id=?1 AND version=?2 AND active=0",
        rusqlite::params![pack_id, version],
    )?;
    audit(
        &transaction,
        "master",
        "skill.pack.activate",
        &pack_id,
        at,
        &serde_json::json!({"version":version,"manifest_sha256":expected_manifest_sha256,"skills":changed}).to_string()
    )?;
    transaction.commit()?;
    master_skill_inventory(p, 50)
}

pub fn list_active_skills(
    p: &DataPaths,
    domain: Option<&str>,
    query: Option<&str>,
    offset: usize,
    limit: usize,
) -> Result<Vec<serde_json::Value>, LkeError> {
    if !(1..=50).contains(&limit)
        || offset > 10_000
        || domain.is_some_and(|value| {
            value.is_empty()
                || value.len() > 64
                || !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
        || query.is_some_and(|value| value.trim().is_empty() || value.len() > 512)
    {
        return Err(LkeError::Input("invalid skill list/search bounds".into()));
    }
    let fts = query.and_then(skill_fts_query);
    if query.is_some() && fts.is_none() {
        return Ok(Vec::new());
    }
    let connection = open(&p.database())?;
    let skills = active_skills_query(&connection, domain, fts.as_deref(), limit, offset)?;
    Ok(skills
        .iter()
        .map(|skill| skill_value(skill, false))
        .collect())
}

#[derive(Debug, Clone)]
pub struct AgentSkillExport {
    pub directory_name: String,
    pub skill_md: String,
    pub resources: Vec<AgentSkillExportResource>,
}

#[derive(Debug, Clone)]
pub struct AgentSkillExportResource {
    pub path: String,
    pub content_text: String,
}

pub fn export_agent_skill(p: &DataPaths, stable_key: &str) -> Result<AgentSkillExport, LkeError> {
    if stable_key.trim().is_empty() || stable_key.len() > 128 {
        return Err(LkeError::Input("invalid skill key".into()));
    }
    let connection = open(&p.database())?;
    let skill = active_skill_by_id(&connection, stable_key)?
        .ok_or_else(|| LkeError::NotFound("active skill not found or not owner-approved".into()))?;
    let directory_name = agent_skill_directory_name(&skill.stable_key);
    if skill.description.trim().is_empty() || skill.description.chars().count() > 1024 {
        return Err(LkeError::Input(
            "Agent Skills export requires a non-empty description of at most 1024 characters"
                .into(),
        ));
    }
    let body = agent_skill_body(&skill)?;
    if body.trim().is_empty() {
        return Err(LkeError::Integrity(
            "active skill has no exportable instructions".into(),
        ));
    }
    let license = skill
        .content
        .get("license_identifier")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty());
    let mut skill_md = format!(
        "---\nname: {}\ndescription: {}\n",
        directory_name,
        yaml_double_quoted(&skill.description)
    );
    if let Some(license) = license {
        if license.chars().count() > 500 {
            return Err(LkeError::Integrity(
                "stored skill license metadata exceeds export limits".into(),
            ));
        }
        skill_md.push_str(&format!("license: {}\n", yaml_double_quoted(license)));
    }
    skill_md.push_str("metadata:\n");
    for (key, value) in [
        ("lke-stable-key", skill.stable_key.as_str()),
        ("lke-version", skill.revision.as_str()),
        (
            "lke-origin",
            skill
                .content
                .get("origin")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("original"),
        ),
    ] {
        skill_md.push_str(&format!("  {key}: {}\n", yaml_double_quoted(value)));
    }
    skill_md.push_str("---\n\n");
    skill_md.push_str(&body);
    if !skill_md.ends_with('\n') {
        skill_md.push('\n');
    }
    if skill_md.len() > 40 * 1024 {
        return Err(LkeError::Quota(
            "Agent Skills SKILL.md export exceeds 40 KiB".into(),
        ));
    }

    let mut statement = connection.prepare(
        "SELECT normalized_rel_path,media_type,content_sha256,content_text,byte_len
         FROM master_skill_resources
         WHERE skill_id=?1 AND version=?2
         ORDER BY normalized_rel_path",
    )?;
    let mut rows = statement.query(rusqlite::params![skill.stable_key, skill.revision])?;
    let mut resources = Vec::new();
    let mut resource_bytes = 0usize;
    while let Some(row) = rows.next()? {
        if resources.len() >= 100 {
            return Err(LkeError::Quota(
                "Agent Skills export exceeds 100 text resources".into(),
            ));
        }
        let path: String = row.get(0)?;
        let media_type: String = row.get(1)?;
        let expected_hash: String = row.get(2)?;
        let content_text: String = row.get(3)?;
        let byte_len: i64 = row.get(4)?;
        if !safe_import_resource_path(&path)
            || expected_resource_media_type(&path) != media_type
            || byte_len < 0
            || content_text.len() as i64 != byte_len
            || content_text.len() > MAX_SKILL_RESOURCE_BYTES
            || sha(content_text.as_bytes()) != expected_hash
            || content_text
                .chars()
                .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
        {
            return Err(LkeError::Integrity(
                "stored skill resource failed export validation".into(),
            ));
        }
        resource_bytes = resource_bytes.saturating_add(content_text.len());
        if resource_bytes > 220 * 1024 {
            return Err(LkeError::Quota(
                "Agent Skills resources exceed the export size limit".into(),
            ));
        }
        resources.push(AgentSkillExportResource { path, content_text });
    }
    Ok(AgentSkillExport {
        directory_name,
        skill_md,
        resources,
    })
}

fn agent_skill_directory_name(stable_key: &str) -> String {
    let mut slug = String::new();
    for character in stable_key.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= 47 {
            break;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        slug.push_str("skill");
    }
    format!("{slug}-{}", &sha(stable_key.as_bytes())[..16])
}

fn yaml_double_quoted(value: &str) -> String {
    let mut output = String::from("\"");
    for character in value.chars() {
        match character {
            '\\' => output.push_str("\\\\"),
            '"' => output.push_str("\\\""),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character.is_control() && (character as u32) <= 0xffff => {
                output.push_str(&format!("\\u{:04X}", character as u32));
            }
            character if character.is_control() => {
                output.push_str(&format!("\\U{:08X}", character as u32));
            }
            character => output.push(character),
        }
    }
    output.push('"');
    output
}

fn agent_skill_body(skill: &ActiveSkill) -> Result<String, LkeError> {
    if let Some(markdown) = skill
        .content
        .get("content_markdown")
        .and_then(serde_json::Value::as_str)
        .filter(|markdown| !markdown.trim().is_empty())
    {
        return Ok(markdown.to_string());
    }
    let mut body = format!("# {}\n\n{}\n", skill.title, skill.description);
    for (key, heading) in [
        ("triggers", "When to use"),
        ("steps", "Instructions"),
        ("anti_patterns", "Avoid"),
        ("verification", "Verification"),
        ("related", "Related skills"),
    ] {
        let Some(values) = skill.content.get(key).and_then(serde_json::Value::as_array) else {
            continue;
        };
        if values.is_empty() {
            continue;
        }
        body.push_str(&format!("\n## {heading}\n\n"));
        for value in values {
            let item = value.as_str().ok_or_else(|| {
                LkeError::Integrity("stored skill contains a non-text list item".into())
            })?;
            body.push_str("- ");
            body.push_str(item);
            body.push('\n');
        }
    }
    Ok(body)
}

pub fn get_active_skill(p: &DataPaths, stable_key: &str) -> Result<serde_json::Value, LkeError> {
    if stable_key.trim().is_empty() || stable_key.len() > 128 {
        return Err(LkeError::Input("invalid skill key".into()));
    }
    let connection = open(&p.database())?;
    let skill = active_skill_by_id(&connection, stable_key)?
        .ok_or_else(|| LkeError::NotFound("active skill not found".into()))?;
    Ok(skill_value(&skill, true))
}

pub fn get_active_skill_resource(
    p: &DataPaths,
    stable_key: &str,
    version: &str,
    resource_id: &str,
) -> Result<serde_json::Value, LkeError> {
    if stable_key.trim().is_empty()
        || stable_key.len() > 128
        || version.trim().is_empty()
        || version.len() > 64
        || !import_slug(resource_id, 128)
    {
        return Err(LkeError::Input("invalid skill resource request".into()));
    }
    let connection = open(&p.database())?;
    let resource: Option<(String, String, String, String, i64)> = connection
        .query_row(
            "SELECT r.normalized_rel_path,r.media_type,r.content_sha256,r.content_text,r.byte_len
             FROM master_skill_resources r
             JOIN master_skills s ON s.skill_id=r.skill_id AND s.version=r.version
             JOIN master_packs p ON p.pack_id=s.pack_id AND p.version=s.version
             WHERE r.skill_id=?1 AND r.version=?2 AND r.resource_id=?3
               AND s.active=1 AND p.active=1 AND s.trust_state='owner_approved'",
            rusqlite::params![stable_key, version, resource_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let (path, media_type, expected_hash, content, byte_len) =
        resource.ok_or_else(|| LkeError::NotFound("active skill resource not found".into()))?;
    if content.len() as i64 != byte_len || sha(content.as_bytes()) != expected_hash {
        return Err(LkeError::Integrity(
            "skill resource hash or length check failed".into(),
        ));
    }
    if content.len() > MAX_SKILL_RESOURCE_BYTES {
        return Err(LkeError::Integrity(
            "stored skill resource exceeds the read limit".into(),
        ));
    }
    Ok(serde_json::json!({
        "stable_key":stable_key,
        "revision":version,
        "resource_id":resource_id,
        "path":path,
        "media_type":media_type,
        "sha256":expected_hash,
        "byte_len":byte_len,
        "execution":"text_only",
        "content":content
    }))
}

fn skill_tokens(text: &str) -> BTreeSet<String> {
    text.split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|term| term.len() >= 2)
        .map(str::to_ascii_lowercase)
        .collect()
}

fn append_required_skill(
    connection: &Connection,
    skill: &ActiveSkill,
    depth: usize,
    visiting: &mut BTreeSet<String>,
    visited: &mut BTreeSet<String>,
    output: &mut Vec<(ActiveSkill, String)>,
) -> Result<(), LkeError> {
    if depth > 3 {
        return Err(LkeError::Integrity(
            "skill dependency depth exceeds 3".into(),
        ));
    }
    if visited.contains(&skill.stable_key) {
        return Ok(());
    }
    if !visiting.insert(skill.stable_key.clone()) {
        return Err(LkeError::Integrity("active skill dependency cycle".into()));
    }
    let requirements = skill
        .content
        .get("requires")
        .and_then(|value| value.as_array())
        .ok_or_else(|| LkeError::Integrity("skill dependency list missing".into()))?;
    for item in requirements {
        let dependency = item
            .as_str()
            .ok_or_else(|| LkeError::Integrity("skill dependency key invalid".into()))?;
        let found = active_skill_by_id(connection, dependency)?.ok_or_else(|| {
            LkeError::Integrity(format!("active skill dependency missing: {dependency}"))
        })?;
        append_required_skill(connection, &found, depth + 1, visiting, visited, output)?;
    }
    visiting.remove(&skill.stable_key);
    visited.insert(skill.stable_key.clone());
    if output.len() >= 12 {
        return Err(LkeError::Quota(
            "skill dependency output exceeds 12 entries".into(),
        ));
    }
    output.push((
        skill.clone(),
        if depth == 0 {
            String::new()
        } else {
            "required dependency".into()
        },
    ));
    Ok(())
}

pub fn route_skills(
    p: &DataPaths,
    scope_id: &str,
    task: &str,
    stack: Option<&str>,
    task_type: Option<&str>,
    max_skills: usize,
    max_bytes: usize,
) -> Result<serde_json::Value, LkeError> {
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || task.trim().is_empty()
        || task.len() > 4000
        || stack.is_some_and(|value| value.len() > 256)
        || !(1..=8).contains(&max_skills)
        || !(1024..=8192).contains(&max_bytes)
        || task_type.is_some_and(|value| {
            !["implement", "review", "debug", "design", "test", "plan"].contains(&value)
        })
    {
        return Err(LkeError::Input("invalid skill routing request".into()));
    }
    let task_text = task_type.map_or_else(|| task.to_string(), |kind| format!("{kind} {task}"));
    let stack_text = stack.unwrap_or("");
    let query_text = format!("{task_text} {stack_text}");
    let fts = skill_fts_query(&query_text);
    let connection = open(&p.database())?;
    let candidates = active_skills_query(&connection, None, fts.as_deref(), 200, 0)?;
    let project_exceptions = {
        let mut statement = connection.prepare(
            "SELECT skill_id,version,reason FROM project_skill_links
             WHERE scope_id=?1 AND state='active' ORDER BY skill_id,version LIMIT 16",
        )?;
        let rows = statement.query_map([scope_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let exception_keys = project_exceptions
        .iter()
        .map(|(skill_id, version, _)| (skill_id.clone(), version.clone()))
        .collect::<BTreeSet<_>>();
    let exception_values = project_exceptions
        .iter()
        .map(|(skill_id, version, reason)| {
            serde_json::json!({"skill_id":skill_id,"version":version,"reason":reason})
        })
        .collect::<Vec<_>>();
    let task_terms = skill_tokens(&task_text);
    let stack_terms = skill_tokens(stack_text);
    let mut ranked = Vec::<(f64, ActiveSkill, String)>::new();
    for skill in candidates {
        if exception_keys.contains(&(skill.stable_key.clone(), skill.revision.clone())) {
            continue;
        }
        let searchable = serde_json::to_string(&skill.content)?;
        let skill_terms = skill_tokens(&format!(
            "{} {} {} {}",
            skill.stable_key, skill.title, skill.description, searchable
        ));
        let matched = task_terms
            .intersection(&skill_terms)
            .cloned()
            .collect::<Vec<_>>();
        let task_score = if task_terms.is_empty() {
            0.0
        } else {
            matched.len() as f64 / task_terms.len() as f64
        };
        let stack_matches = stack_terms.intersection(&skill_terms).count();
        let stack_score =
            if stack_terms.is_empty() || skill.content.get("applicable_stacks").is_none() {
                0.5
            } else {
                stack_matches as f64 / stack_terms.len() as f64
            };
        if task_score == 0.0 && (stack_terms.is_empty() || stack_matches == 0) {
            continue;
        }
        let useful:Option<f64>=connection.query_row(
            "SELECT avg(useful) FROM skill_feedback WHERE scope_id=?1 AND skill_id=?2 AND version=?3",
            rusqlite::params![scope_id,skill.stable_key,skill.revision],|row|row.get(0)
        )?;
        let usefulness = useful.unwrap_or(0.5);
        let trust = if skill.trust_state == "owner_approved" {
            1.0
        } else {
            0.0
        };
        let graph_relevance = 0.5;
        let score = 0.45 * task_score
            + 0.25 * stack_score
            + 0.15 * trust
            + 0.10 * graph_relevance
            + 0.05 * usefulness;
        let reason = format!(
            "task terms {}/{}; stack {}",
            matched.len(),
            task_terms.len(),
            if stack_terms.is_empty() || skill.content.get("applicable_stacks").is_none() {
                "neutral".to_string()
            } else {
                format!("{stack_matches}/{}", stack_terms.len())
            }
        );
        ranked.push((score, skill, reason));
    }
    ranked.sort_by(|left, right| {
        right
            .0
            .total_cmp(&left.0)
            .then_with(|| left.1.stable_key.cmp(&right.1.stable_key))
    });
    let mut selected = Vec::<serde_json::Value>::new();
    let mut selected_ids = BTreeSet::new();
    let mut deferred = Vec::<String>::new();
    let mut conflicts = Vec::<String>::new();
    let mut truncated = false;
    for (score, skill, reason) in ranked.iter().take(max_skills.saturating_mul(4)) {
        if selected_ids.contains(&skill.stable_key) {
            continue;
        }
        let mut group = Vec::new();
        if let Err(error) = append_required_skill(
            &connection,
            skill,
            0,
            &mut BTreeSet::new(),
            &mut BTreeSet::new(),
            &mut group,
        ) {
            conflicts.push(format!("{}: {}", skill.stable_key, error));
            continue;
        }
        if group.iter().any(|(item, _)| {
            exception_keys.contains(&(item.stable_key.clone(), item.revision.clone()))
        }) {
            conflicts.push(format!(
                "{} skipped because a required skill has a project-specific exception",
                skill.stable_key
            ));
            continue;
        }
        let group_ids = group
            .iter()
            .map(|(item, _)| item.stable_key.clone())
            .collect::<Vec<_>>();
        if selected.len() + group.len() > max_skills {
            deferred.push(skill.stable_key.clone());
            continue;
        }
        let mut group_values = Vec::new();
        for (item, dependency_reason) in &group {
            let item_reason = if dependency_reason.is_empty() {
                format!("{reason}; score={score:.3}")
            } else {
                dependency_reason.clone()
            };
            group_values.push(serde_json::json!({
                "key":item.stable_key,
                "revision":item.revision,
                "origin":item.content.get("origin").and_then(|value|value.as_str()).unwrap_or("original"),
                "reason":item_reason,
                "steps":item.content.get("steps").cloned().unwrap_or(serde_json::json!([])),
                "anti_patterns":item.content.get("anti_patterns").cloned().unwrap_or(serde_json::json!([])),
                "verification":item.content.get("verification").cloned().unwrap_or(serde_json::json!([])),
                "source_ref":item.content.get("source").and_then(|value|value.get("path")).and_then(|value|value.as_str()).unwrap_or(""),
                "license_state":item.content.get("license_state").and_then(|value|value.as_str()).unwrap_or("repository_license_undecided"),
                "license_identifier":item.content.get("license_identifier").and_then(|value|value.as_str()).unwrap_or(""),
                "execution":item.content.get("execution").and_then(|value|value.as_str()).unwrap_or("text_only")
            }));
        }
        let next_count = selected.len() + group_values.len();
        let mut probe = selected.clone();
        probe.extend(group_values.clone());
        let serialized = serde_json::to_vec(&serde_json::json!({
            "schema_version":1,"project_id":scope_id,"master_plane":"master",
            "selected":probe,"deferred":deferred,"conflicts":conflicts,
            "exceptions":exception_values,"truncated":false
        }))?;
        if serialized.len() > max_bytes {
            deferred.push(skill.stable_key.clone());
            truncated = true;
            continue;
        }
        selected = probe;
        for key in group_ids {
            selected_ids.insert(key);
        }
        if next_count >= max_skills {
            break;
        }
    }
    for (_, skill, _) in ranked.iter().skip(max_skills.saturating_mul(4)) {
        if !selected_ids.contains(&skill.stable_key) && deferred.len() < 32 {
            deferred.push(skill.stable_key.clone());
        } else if !selected_ids.contains(&skill.stable_key) {
            truncated = true;
        }
    }
    let mut response = serde_json::json!({
        "schema_version":1,
        "project_id":scope_id,
        "master_plane":"master",
        "advisory_only":true,
        "selected":selected,
        "deferred":deferred,
        "conflicts":conflicts,
        "exceptions":exception_values,
        "exceptions_truncated":project_exceptions.len()==16,
        "truncated":truncated
    });
    response["estimated_tokens"] = serde_json::json!(0);
    loop {
        let bytes = serde_json::to_vec(&response)?.len();
        response["estimated_tokens"] = serde_json::json!(bytes.div_ceil(4));
        if serde_json::to_vec(&response)?.len() <= max_bytes {
            break;
        }
        response["truncated"] = serde_json::json!(true);
        if response["selected"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            response["selected"]
                .as_array_mut()
                .expect("selected array")
                .pop();
        } else if response["deferred"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            response["deferred"]
                .as_array_mut()
                .expect("deferred array")
                .pop();
        } else if response["conflicts"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            response["conflicts"]
                .as_array_mut()
                .expect("conflicts array")
                .pop();
        } else if response["exceptions"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            response["exceptions"]
                .as_array_mut()
                .expect("exceptions array")
                .pop();
        } else {
            return Err(LkeError::Quota(
                "skill route envelope exceeds byte budget".into(),
            ));
        }
    }
    Ok(response)
}

pub fn project_skill_evaluation(
    p: &DataPaths,
    scope_id: &str,
    limit: usize,
) -> Result<serde_json::Value, LkeError> {
    if scope_id.trim().is_empty() || scope_id.len() > 128 || !(1..=100).contains(&limit) {
        return Err(LkeError::Input(
            "invalid project skill evaluation query".into(),
        ));
    }
    let connection = open(&p.database())?;
    let project_exists: i64 = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE scope_id=?1)",
        [scope_id],
        |row| row.get(0),
    )?;
    if project_exists != 1 {
        return Err(LkeError::Conflict(
            "skill evaluation is available only for a registered project".into(),
        ));
    }
    let feedback = {
        let mut statement = connection.prepare(
            "SELECT skill_id,version,task_type,count(*),
                    sum(CASE WHEN useful=1 THEN 1 ELSE 0 END),
                    sum(CASE WHEN useful=0 THEN 1 ELSE 0 END),max(created_at)
             FROM skill_feedback WHERE scope_id=?1
             GROUP BY skill_id,version,task_type
             ORDER BY max(created_at) DESC,skill_id,version,task_type LIMIT ?2",
        )?;
        let rows = statement.query_map(rusqlite::params![scope_id, limit as i64], |row| {
            Ok(serde_json::json!({
                "skill_id":row.get::<_,String>(0)?,
                "version":row.get::<_,String>(1)?,
                "task_type":row.get::<_,String>(2)?,
                "total":row.get::<_,i64>(3)?,
                "useful":row.get::<_,i64>(4)?,
                "not_useful":row.get::<_,i64>(5)?,
                "latest_at":row.get::<_,i64>(6)?
            }))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let exceptions = {
        let mut statement = connection.prepare(
            "SELECT l.link_id,l.skill_id,l.version,e.source_ref,l.reason,l.state,l.created_at,l.updated_at
             FROM project_skill_links l JOIN evidence e
               ON e.scope_id=l.scope_id AND e.id=l.evidence_id
             WHERE l.scope_id=?1
             ORDER BY CASE WHEN l.state='active' THEN 0 ELSE 1 END,l.updated_at DESC,l.link_id LIMIT ?2",
        )?;
        let rows = statement.query_map(rusqlite::params![scope_id, limit as i64], |row| {
            Ok(serde_json::json!({
                "id":row.get::<_,String>(0)?,
                "skill_id":row.get::<_,String>(1)?,
                "version":row.get::<_,String>(2)?,
                "evidence_ref":row.get::<_,String>(3)?,
                "reason":row.get::<_,String>(4)?,
                "state":row.get::<_,String>(5)?,
                "created_at":row.get::<_,i64>(6)?,
                "updated_at":row.get::<_,i64>(7)?
            }))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let available_skills = {
        let mut statement = connection.prepare(
            "SELECT s.skill_id,s.version,s.title FROM master_skills s
             JOIN master_packs p ON p.pack_id=s.pack_id AND p.version=s.version
             WHERE s.active=1 AND p.active=1 AND s.trust_state='owner_approved'
             ORDER BY s.title,s.skill_id LIMIT 200",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(serde_json::json!({
                "skill_id":row.get::<_,String>(0)?,
                "version":row.get::<_,String>(1)?,
                "title":row.get::<_,String>(2)?
            }))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    Ok(serde_json::json!({
        "scope_id":scope_id,
        "feedback":feedback,
        "feedback_truncated":feedback.len()==limit,
        "exceptions":exceptions,
        "exceptions_truncated":exceptions.len()==limit,
        "available_skills":available_skills,
        "available_skills_truncated":available_skills.len()==200,
        "metadata_is_project_scoped":true,
        "feedback_is_not_truth_or_approval":true
    }))
}

pub fn create_project_skill_exception_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    skill_id: &str,
    version: &str,
    evidence_ref: &str,
    reason: &str,
) -> Result<serde_json::Value, LkeError> {
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || skill_id.trim().is_empty()
        || skill_id.len() > 128
        || version.trim().is_empty()
        || version.len() > 64
        || !safe_evidence_ref(evidence_ref)
        || evidence_ref.len() > 512
        || sensitive(evidence_ref)
        || reason.trim().is_empty()
        || reason.len() > 1000
        || sensitive(reason)
        || reason.chars().any(char::is_control)
        || evidence_ref.chars().any(char::is_control)
        || reason.as_bytes().contains(&0)
    {
        return Err(LkeError::Input("invalid project skill exception".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let project_exists: i64 = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE scope_id=?1)",
        [scope_id],
        |row| row.get(0),
    )?;
    if project_exists != 1 {
        return Err(LkeError::Conflict(
            "skill exceptions require a registered project scope".into(),
        ));
    }
    let active_skill: i64 = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_skills s JOIN master_packs p
           ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE s.skill_id=?1 AND s.version=?2 AND s.active=1 AND p.active=1
           AND s.trust_state='owner_approved')",
        rusqlite::params![skill_id, version],
        |row| row.get(0),
    )?;
    if active_skill != 1 {
        return Err(LkeError::NotFound(
            "active reviewed skill revision not found".into(),
        ));
    }
    let existing: i64 = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_skill_links
          WHERE scope_id=?1 AND skill_id=?2 AND version=?3 AND relation='exception' AND state='active')",
        rusqlite::params![scope_id, skill_id, version],
        |row| row.get(0),
    )?;
    if existing == 1 {
        return Err(LkeError::Conflict(
            "an active project exception already exists for this skill revision".into(),
        ));
    }
    let evidence_id: Option<String> = transaction
        .query_row(
            "SELECT id FROM evidence
             WHERE scope_id=?1 AND source_ref=?2
             ORDER BY created_at DESC,id LIMIT 1",
            rusqlite::params![scope_id, evidence_ref],
            |row| row.get(0),
        )
        .optional()?;
    let evidence_id = evidence_id.ok_or_else(|| {
        LkeError::NotFound(
            "evidence reference must match a source already recorded in this project".into(),
        )
    })?;
    check_quota(
        &transaction,
        scope_id,
        evidence_ref
            .len()
            .saturating_add(reason.len())
            .saturating_add(128),
        false,
    )?;
    let at = now()?;
    let link_id = Uuid::new_v4().to_string();
    transaction.execute(
        "INSERT INTO project_skill_links(
            link_id,scope_id,skill_id,version,relation,evidence_id,reason,state,created_at,updated_at
         ) VALUES(?1,?2,?3,?4,'exception',?5,?6,'active',?7,?7)",
        rusqlite::params![link_id, scope_id, skill_id, version, evidence_id, reason, at],
    )?;
    audit(
        &transaction,
        scope_id,
        "project_skill.exception_added",
        &link_id,
        at,
        &serde_json::json!({
            "skill_id":skill_id,
            "version":version,
            "evidence_ref_sha256":sha(evidence_ref.as_bytes())
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "id":link_id,
        "scope_id":scope_id,
        "skill_id":skill_id,
        "version":version,
        "relation":"exception",
        "state":"active",
        "created_at":at
    }))
}

pub fn retract_project_skill_exception_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    link_id: &str,
) -> Result<bool, LkeError> {
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || link_id.trim().is_empty()
        || link_id.len() > 128
    {
        return Err(LkeError::Input("invalid project skill exception ID".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let project_exists: i64 = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE scope_id=?1)",
        [scope_id],
        |row| row.get(0),
    )?;
    if project_exists != 1 {
        return Err(LkeError::Conflict(
            "skill exceptions require a registered project scope".into(),
        ));
    }
    let at = now()?;
    let changed = transaction.execute(
        "UPDATE project_skill_links SET state='retracted',updated_at=?3
         WHERE scope_id=?1 AND link_id=?2 AND relation='exception' AND state='active'",
        rusqlite::params![scope_id, link_id, at],
    )?;
    if changed > 0 {
        audit(
            &transaction,
            scope_id,
            "project_skill.exception_retracted",
            link_id,
            at,
            "{}",
        )?;
    }
    transaction.commit()?;
    Ok(changed > 0)
}

pub fn record_skill_feedback(
    p: &DataPaths,
    agent_id: &str,
    input: SkillFeedbackWrite,
) -> Result<SkillFeedbackRecord, LkeError> {
    let SkillFeedbackWrite {
        scope_id,
        skill_id,
        version,
        task_type,
        useful,
        evidence_ref,
        reason,
        idempotency_key,
    } = input;
    validate_session_actor_scope(agent_id, &scope_id)?;
    validate_idempotency_key(&idempotency_key)?;
    if scope_id == "master"
        || skill_id.trim().is_empty()
        || skill_id.len() > 128
        || version.trim().is_empty()
        || version.len() > 64
        || ![
            "implement",
            "review",
            "debug",
            "design",
            "test",
            "plan",
            "unknown",
        ]
        .contains(&task_type.as_str())
        || evidence_ref.trim().is_empty()
        || evidence_ref.len() > 512
        || sensitive(&evidence_ref)
        || reason
            .as_deref()
            .is_some_and(|value| value.len() > 1000 || sensitive(value))
    {
        return Err(LkeError::Input("invalid skill feedback request".into()));
    }
    let payload = serde_json::json!({
        "operation":"record_skill_feedback","scope_id":scope_id,"skill_id":skill_id,
        "version":version,"task_type":task_type,"useful":useful,
        "evidence_ref":evidence_ref,"reason":reason
    });
    let payload_hash = sha(&serde_json::to_vec(&payload)?);
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_agent_grant_tx(&transaction, agent_id, &scope_id, true)?;
    if let Some(existing) = idempotency_replay::<SkillFeedbackRecord>(
        &transaction,
        &scope_id,
        agent_id,
        &idempotency_key,
        &payload_hash,
    )? {
        return Ok(existing);
    }
    let active: i64 = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_skills s JOIN master_packs p
          ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE s.skill_id=?1 AND s.version=?2 AND s.active=1 AND p.active=1
           AND s.trust_state='owner_approved')",
        rusqlite::params![skill_id, version],
        |row| row.get(0),
    )?;
    if active != 1 {
        return Err(LkeError::NotFound("active skill revision not found".into()));
    }
    check_quota(
        &transaction,
        &scope_id,
        evidence_ref.len() + reason.as_deref().map_or(0, str::len) + 256,
        false,
    )?;
    check_idempotency_quota(&transaction, &scope_id)?;
    let at = now()?;
    let record = SkillFeedbackRecord {
        id: Uuid::new_v4().to_string(),
        scope_id: scope_id.clone(),
        skill_id: skill_id.clone(),
        version: version.clone(),
        task_type: task_type.clone(),
        useful,
        evidence_ref: Some(evidence_ref.clone()),
        reason: reason.clone(),
        created_at: at,
    };
    transaction.execute(
        "INSERT INTO skill_feedback(feedback_id,scope_id,skill_id,version,agent_id,task_type,useful,evidence_ref,reason,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        rusqlite::params![record.id,scope_id,skill_id,version,agent_id,task_type,useful,evidence_ref,reason,at]
    )?;
    idempotency_store(
        &transaction,
        &scope_id,
        agent_id,
        &idempotency_key,
        &payload_hash,
        &record,
        at,
    )?;
    audit(
        &transaction,
        &scope_id,
        "skill.feedback",
        &skill_id,
        at,
        &serde_json::json!({
            "version":version,"task_type":task_type,"useful":useful
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(record)
}

pub fn master_search(p: &DataPaths, query: &str) -> Result<Vec<MasterHit>, LkeError> {
    if query.trim().is_empty() || query.len() > 512 {
        return Err(LkeError::Input(
            "Master search query must be 1–512 bytes".into(),
        ));
    }
    let terms = query
        .split_whitespace()
        .take(16)
        .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ");
    let c = open(&p.database())?;
    let mut s=c.prepare("SELECT f.kind,f.item_id,f.title,f.description,COALESCE(sk.trust_state,ca.status,''),COALESCE(sk.active,0) FROM master_fts f LEFT JOIN master_skills sk ON f.kind='skill' AND sk.skill_id=f.item_id LEFT JOIN master_catalog ca ON f.kind='catalog' AND ca.id=f.item_id WHERE master_fts MATCH ?1 ORDER BY bm25(master_fts),f.item_id LIMIT 20")?;
    let rows = s.query_map([terms], |r| {
        Ok(MasterHit {
            kind: r.get(0)?,
            id: r.get(1)?,
            title: r.get(2)?,
            description: r.get(3)?,
            review_state: r.get(4)?,
            active: r.get::<_, i64>(5)? == 1,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn remove_sqlite_files(path: &Path) {
    let _ = std::fs::remove_file(path);
    let path = path.as_os_str().to_string_lossy();
    let _ = std::fs::remove_file(PathBuf::from(format!("{path}-wal")));
    let _ = std::fs::remove_file(PathBuf::from(format!("{path}-shm")));
}

pub fn backup(p: &DataPaths, d: Option<&str>) -> Result<PathBuf, LkeError> {
    if !p.database().is_file() {
        return Err(LkeError::Input("run lke init first".into()));
    }
    let src = open(&p.database())?;
    let target = match d {
        Some(path) => PathBuf::from(path),
        None => p.backups.join(format!("lke-{}.sqlite3", now()?)),
    };
    if target.exists() {
        return Err(LkeError::Input("backup destination exists".into()));
    }
    let parent = target
        .parent()
        .filter(|v| !v.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if !parent.is_dir() {
        return Err(LkeError::Input(
            "backup parent directory does not exist".into(),
        ));
    }
    let mut dst = Connection::open(&target)?;
    let result = match Backup::new(&src, &mut dst) {
        Ok(backup) => backup.run_to_completion(64, Duration::from_millis(10), None),
        Err(error) => Err(error),
    };
    drop(dst);
    if let Err(error) = result {
        remove_sqlite_files(&target);
        return Err(error.into());
    }
    if let Err(error) = validate_database(&target) {
        remove_sqlite_files(&target);
        return Err(error);
    }
    Ok(target)
}

pub fn restore_to_scratch(
    p: &DataPaths,
    source: &str,
    destination: Option<&str>,
) -> Result<PathBuf, LkeError> {
    let source = std::fs::canonicalize(source).map_err(|e| LkeError::Input(e.to_string()))?;
    if !source.is_file() {
        return Err(LkeError::Input(
            "restore source must be a database file".into(),
        ));
    }
    validate_database(&source)?;
    let scratch = p.root.join("scratch");
    std::fs::create_dir_all(&scratch)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&scratch, std::fs::Permissions::from_mode(0o700))?;
    }
    let root = std::fs::canonicalize(&p.root).map_err(|e| LkeError::Input(e.to_string()))?;
    let scratch = std::fs::canonicalize(&scratch).map_err(|e| LkeError::Input(e.to_string()))?;
    if !scratch.starts_with(&root) {
        return Err(LkeError::Input(
            "scratch directory resolves outside the data root".into(),
        ));
    }
    let requested = match destination {
        Some(path) => {
            let path = PathBuf::from(path);
            if path.is_absolute() {
                path
            } else {
                scratch.join(path)
            }
        }
        None => scratch.join(format!("restore-preview-{}.sqlite3", now()?)),
    };
    let parent = requested
        .parent()
        .filter(|v| !v.as_os_str().is_empty())
        .ok_or_else(|| LkeError::Input("restore destination needs a parent directory".into()))?;
    if !parent.is_dir() {
        return Err(LkeError::Input(
            "restore destination parent must already exist inside scratch".into(),
        ));
    }
    let parent = std::fs::canonicalize(parent).map_err(|e| LkeError::Input(e.to_string()))?;
    if !parent.starts_with(&scratch) {
        return Err(LkeError::Input(
            "restore destination must stay inside scratch".into(),
        ));
    }
    let filename = requested
        .file_name()
        .ok_or_else(|| LkeError::Input("restore destination needs a filename".into()))?;
    let target = parent.join(filename);
    if target.exists() {
        return Err(LkeError::Input("restore destination already exists".into()));
    }
    let source_connection =
        Connection::open_with_flags(&source, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut destination_connection = Connection::open(&target)?;
    let copy_result = match Backup::new(&source_connection, &mut destination_connection) {
        Ok(backup) => backup.run_to_completion(64, Duration::from_millis(10), None),
        Err(error) => Err(error),
    };
    drop(destination_connection);
    if let Err(error) = copy_result {
        remove_sqlite_files(&target);
        return Err(error.into());
    }
    if let Err(error) = validate_database(&target) {
        remove_sqlite_files(&target);
        return Err(error);
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(label: &str) -> DataPaths {
        let root = std::env::temp_dir().join(format!(
            "lke-{label}-{}-{}",
            std::process::id(),
            now().unwrap_or(0)
        ));
        DataPaths::from_root(root)
    }

    fn write_input(
        scope: &str,
        key: &str,
        title: &str,
        content: &str,
        idempotency_key: &str,
    ) -> Write {
        Write {
            scope: scope.into(),
            key: key.into(),
            kind: "fact".into(),
            title: title.into(),
            content: content.into(),
            source_ref: "src/config.rs:10".into(),
            expected_revision: None,
            idempotency_key: idempotency_key.into(),
        }
    }

    #[test]
    fn retries_are_idempotent_and_updates_use_compare_and_swap() {
        let p = fixture("cas");
        init(&p).expect("init");
        let input = write_input(
            "personal",
            "service.name",
            "Service",
            "API name is LKE",
            "cas-1",
        );
        let first = write(&p, input).expect("first write");
        let replay = write(
            &p,
            write_input(
                "personal",
                "service.name",
                "Service",
                "API name is LKE",
                "cas-1",
            ),
        )
        .expect("idempotent replay");
        assert_eq!(first.id, replay.id);
        assert_eq!(first.revision, replay.revision);

        let collision = write(
            &p,
            write_input("personal", "service.name", "Service", "different", "cas-1"),
        );
        assert!(matches!(collision, Err(LkeError::Conflict(_))));

        let mut update = write_input(
            "personal",
            "service.name",
            "Service",
            "API name is Local Knowledge Engine",
            "cas-2",
        );
        update.expected_revision = Some(first.revision);
        let second = write(&p, update).expect("revision update");
        assert_eq!(second.revision, first.revision + 1);

        let mut stale = write_input(
            "personal",
            "service.name",
            "Service",
            "stale writer",
            "cas-3",
        );
        stale.expected_revision = Some(first.revision);
        assert!(matches!(write(&p, stale), Err(LkeError::Conflict(_))));
        let _ = std::fs::remove_dir_all(p.root);
    }

    #[test]
    fn edges_are_scoped_deduplicated_and_allow_only_documented_self_links() {
        let p = fixture("edges");
        init(&p).expect("init");
        let a = write(
            &p,
            write_input("personal", "node.a", "A", "First node", "edge-1"),
        )
        .expect("node A");
        let b = write(
            &p,
            write_input("personal", "node.b", "B", "Second node", "edge-2"),
        )
        .expect("node B");
        let edge =
            relate(&p, "personal", &a.id, &b.id, "depends_on", "src/lib.rs:1").expect("edge");
        assert_eq!(
            relate(&p, "personal", &a.id, &b.id, "depends_on", "src/lib.rs:1")
                .expect("idempotent edge"),
            edge
        );
        assert!(relate(&p, "personal", &a.id, &b.id, "contains", "src/lib.rs:1").is_ok());
        assert!(matches!(
            relate(&p, "personal", &a.id, &a.id, "depends_on", "src/lib.rs:1"),
            Err(LkeError::Input(_))
        ));
        let self_edge = relate(&p, "personal", &a.id, &a.id, "relates_to", "src/lib.rs:2")
            .expect("documented self edge");
        assert_ne!(self_edge, edge);
        let _ = std::fs::remove_dir_all(p.root);
    }

    #[test]
    fn project_worktree_alias_is_idempotent_and_cannot_cross_projects() {
        let p = fixture("aliases");
        init(&p).expect("init");
        let dirs = p.root.join("fixture-projects");
        let first_root = dirs.join("first");
        let worktree = dirs.join("first-worktree");
        let second_root = dirs.join("second");
        std::fs::create_dir_all(&first_root).expect("first root");
        std::fs::create_dir_all(&worktree).expect("worktree");
        std::fs::create_dir_all(&second_root).expect("second root");
        let first = project(&p, first_root.to_str().expect("utf-8"), Some("first"))
            .expect("register first");
        let second = project(&p, second_root.to_str().expect("utf-8"), Some("second"))
            .expect("register second");
        project_alias(&p, &first.id, worktree.to_str().expect("utf-8")).expect("link alias");
        project_alias(&p, &first.id, worktree.to_str().expect("utf-8")).expect("repeat alias");
        let c = open(&p.database()).expect("open");
        let count: i64 = c
            .query_row(
                "SELECT count(*) FROM project_aliases WHERE scope_id=?1",
                [&first.scope],
                |r| r.get(0),
            )
            .expect("alias count");
        assert_eq!(count, 2);
        assert!(matches!(
            project_alias(&p, &second.id, worktree.to_str().expect("utf-8")),
            Err(LkeError::Conflict(_))
        ));
        drop(c);
        let _ = std::fs::remove_dir_all(p.root);
    }

    #[test]
    fn backup_is_created_and_passes_sqlite_integrity_checks() {
        let p = fixture("backup");
        init(&p).expect("init");
        let backup = backup(&p, None).expect("backup");
        let restored = restore_to_scratch(
            &p,
            backup.to_str().expect("backup path"),
            Some("restore-preview.sqlite3"),
        )
        .expect("restore preview");
        let scratch = std::fs::canonicalize(p.root.join("scratch")).expect("canonical scratch");
        assert!(restored.starts_with(scratch));
        assert!(matches!(
            restore_to_scratch(
                &p,
                backup.to_str().expect("backup path"),
                Some("../outside.sqlite3"),
            ),
            Err(LkeError::Input(_))
        ));
        assert!(matches!(
            restore_to_scratch(
                &p,
                backup.to_str().expect("backup path"),
                Some("restore-preview.sqlite3"),
            ),
            Err(LkeError::Input(_))
        ));
        let c = Connection::open(&restored).expect("open restored preview");
        let integrity: String = c
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .expect("integrity");
        assert_eq!(integrity, "ok");
        let mut statement = c.prepare("PRAGMA foreign_key_check").expect("fk check");
        assert!(
            statement
                .query([])
                .expect("fk rows")
                .next()
                .expect("fk result")
                .is_none()
        );
        drop(statement);
        drop(c);
        remove_sqlite_files(&backup);
        remove_sqlite_files(&restored);
        let _ = std::fs::remove_dir_all(p.root);
    }

    #[test]
    fn secret_like_memory_is_rejected_before_storage() {
        let p = fixture("secret");
        init(&p).expect("init");
        let mut input = write_input(
            "personal",
            "credential",
            "Credential",
            "token=ghp_abcdefghijklmnopqrstuvwxyz123456",
            "secret-1",
        );
        input.source_ref = "src/config.rs".into();
        assert!(matches!(write(&p, input), Err(LkeError::Input(_))));
        let _ = std::fs::remove_dir_all(p.root);
    }

    #[test]
    fn project_node_quota_blocks_new_nodes() {
        let p = fixture("node-quota");
        init(&p).expect("init");
        let mut c = open(&p.database()).expect("open");
        let t = c.transaction().expect("transaction");
        for n in 0..20_000 {
            let id = format!("fixture-{n}");
            let key = format!("fixture.key.{n}");
            t.execute(
                "INSERT INTO nodes VALUES(?1,'personal',?2,'fact',0)",
                rusqlite::params![id, key],
            )
            .expect("seed node");
        }
        t.commit().expect("commit fixtures");
        let result = write(
            &p,
            write_input("personal", "one-too-many", "Extra", "Extra node", "quota-1"),
        );
        assert!(matches!(result, Err(LkeError::Quota(_))));
        let _ = std::fs::remove_dir_all(p.root);
    }

    #[test]
    fn schema_v1_upgrades_to_latest_without_rewriting_migration_one() {
        let mut c = Connection::open_in_memory().expect("in-memory database");
        c.execute_batch("CREATE TABLE schema_migrations(version INTEGER PRIMARY KEY,checksum TEXT NOT NULL,applied_at INTEGER NOT NULL);")
            .expect("migration table");
        c.execute_batch(MIGRATION_1).expect("schema v1");
        c.execute(
            "INSERT INTO schema_migrations VALUES(1,?1,?2)",
            rusqlite::params![sha(MIGRATION_1.as_bytes()), 1_i64],
        )
        .expect("record v1");
        c.pragma_update(None, "user_version", 1).expect("version 1");
        migrate(&mut c).expect("upgrade");
        let version: i64 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .expect("read version");
        assert_eq!(version, LATEST_SCHEMA_VERSION);
        let agents: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='agents'",
                [],
                |r| r.get(0),
            )
            .expect("agent schema");
        assert_eq!(agents, 1);
        let conflicts: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='conflicts'",
                [],
                |r| r.get(0),
            )
            .expect("conflict schema");
        assert_eq!(conflicts, 1);
        let pins: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='memory_pins'",
                [],
                |r| r.get(0),
            )
            .expect("memory pin schema");
        assert_eq!(pins, 1);
        let feedback: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='memory_feedback'",
                [],
                |r| r.get(0),
            )
            .expect("memory feedback schema");
        assert_eq!(feedback, 1);
        let plans: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='compaction_plans'",
                [],
                |r| r.get(0),
            )
            .expect("compaction plan schema");
        assert_eq!(plans, 1);
        let operations: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='compaction_operations'",
                [],
                |r| r.get(0),
            )
            .expect("compaction operation schema");
        assert_eq!(operations, 1);
        let retention: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='retention_plans'",
                [],
                |r| r.get(0),
            )
            .expect("retention plan schema");
        assert_eq!(retention, 1);
        let skill_feedback: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='skill_feedback'",
                [],
                |r| r.get(0),
            )
            .expect("skill feedback schema");
        assert_eq!(skill_feedback, 1);
        let skill_resources: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='master_skill_resources'",
                [],
                |r| r.get(0),
            )
            .expect("skill resource schema");
        assert_eq!(skill_resources, 1);
    }

    fn retention_fixture(label: &str) -> (DataPaths, Memory) {
        let paths = fixture(label);
        init(&paths).expect("init");
        let first = write(
            &paths,
            write_input(
                "personal",
                "retention.fact",
                "Fact r1",
                "Old assertion",
                "retention-r1",
            ),
        )
        .expect("write first revision");
        let mut current =
            review_after_dashboard_auth(&paths, "personal", &first.id, first.revision)
                .expect("confirm first revision");
        for revision in 2..=3 {
            let mut input = write_input(
                "personal",
                "retention.fact",
                &format!("Fact r{revision}"),
                &format!("Current assertion revision {revision}"),
                &format!("retention-r{revision}"),
            );
            input.expected_revision = Some(current.revision);
            let draft = write(&paths, input).expect("write next revision");
            current = review_after_dashboard_auth(&paths, "personal", &draft.id, draft.revision)
                .expect("confirm next revision");
        }
        let old = now().expect("time") - 400 * 86_400;
        let connection = open(&paths.database()).expect("open");
        connection
            .execute(
                "UPDATE node_revisions SET created_at=?1 WHERE scope_id='personal' AND node_id=?2 AND revision=1",
                rusqlite::params![old, current.id],
            )
            .expect("age old revision");
        (paths, current)
    }

    #[test]
    fn bundled_master_skills_require_hash_bound_owner_activation_and_route_deterministically() {
        let paths = fixture("master-skills");
        init(&paths).expect("init");
        let inventory = master_skill_inventory(&paths, 50).expect("inventory");
        assert_eq!(inventory["skill_count"], 15);
        assert_eq!(inventory["pack"]["active"], false);
        assert_eq!(
            list_active_skills(&paths, None, None, 0, 50)
                .expect("inactive list")
                .len(),
            0
        );
        let manifest = inventory["pack"]["manifest_sha256"]
            .as_str()
            .expect("manifest hash");
        assert!(matches!(
            approve_bundled_skills_after_dashboard_auth(&paths, &"0".repeat(64)),
            Err(LkeError::Conflict(_))
        ));
        let activated = approve_bundled_skills_after_dashboard_auth(&paths, manifest)
            .expect("owner accepts bundled starter");
        assert_eq!(activated["pack"]["active"], true);
        assert_eq!(activated["pack"]["active_skills"], 15);
        assert_eq!(
            list_active_skills(&paths, None, None, 0, 50)
                .expect("active list")
                .len(),
            15
        );
        assert!(
            get_active_skill(&paths, "workflow.systematic-debugging").expect("read approved skill")
                ["skill"]["steps"]
                .as_array()
                .is_some_and(|steps| !steps.is_empty())
        );
        let route = route_skills(
            &paths,
            "personal",
            "Debugging a failing Rust MCP test",
            Some("Rust"),
            Some("debug"),
            3,
            8192,
        )
        .expect("route skills");
        let selected = route["selected"].as_array().expect("selected array");
        assert!(
            selected
                .iter()
                .any(|skill| { skill["key"] == "workflow.systematic-debugging" })
        );
        assert!(serde_json::to_vec(&route).expect("serialize route").len() <= 8192);
        let issued = agent_issue(&paths, "personal", "skill feedback agent").expect("issue agent");
        let feedback = record_skill_feedback(
            &paths,
            &issued.agent_id,
            SkillFeedbackWrite {
                scope_id: "personal".into(),
                skill_id: "workflow.systematic-debugging".into(),
                version: "1.0.0".into(),
                task_type: "test".into(),
                useful: true,
                evidence_ref: "synthetic test passed".into(),
                reason: Some("reproduction steps were useful".into()),
                idempotency_key: "skill-feedback-1".into(),
            },
        )
        .expect("record feedback");
        let replay = record_skill_feedback(
            &paths,
            &issued.agent_id,
            SkillFeedbackWrite {
                scope_id: "personal".into(),
                skill_id: "workflow.systematic-debugging".into(),
                version: "1.0.0".into(),
                task_type: "test".into(),
                useful: true,
                evidence_ref: "synthetic test passed".into(),
                reason: Some("reproduction steps were useful".into()),
                idempotency_key: "skill-feedback-1".into(),
            },
        )
        .expect("idempotent feedback replay");
        assert_eq!(feedback, replay);
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn project_skill_exceptions_are_scoped_evaluated_and_applied_to_routing() {
        let paths = fixture("project-skill-exceptions");
        init(&paths).expect("init");
        let root = paths.root.join("project-scope");
        std::fs::create_dir_all(&root).expect("create project root");
        let project = project(
            &paths,
            root.to_str().expect("UTF-8 project path"),
            Some("skill-exception-project"),
        )
        .expect("register project");
        let agent = agent_issue(&paths, &project.scope, "skill-eval-agent").expect("agent");
        let inventory = master_skill_inventory(&paths, 50).expect("starter inventory");
        let manifest = inventory["pack"]["manifest_sha256"]
            .as_str()
            .expect("starter manifest");
        approve_bundled_skills_after_dashboard_auth(&paths, manifest).expect("activate starter");

        let task = "Debugging a failing Rust MCP test";
        write(
            &paths,
            write_input(
                &project.scope,
                "project.debugging.policy",
                "Project debugging policy",
                "Use the project-specific debugging policy.",
                "project-debug-policy",
            ),
        )
        .expect("create project evidence");
        let before = route_skills(
            &paths,
            &project.scope,
            task,
            Some("Rust"),
            Some("debug"),
            4,
            8192,
        )
        .expect("route before exception");
        assert!(before["selected"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item["key"] == "workflow.systematic-debugging")
        }));

        let added = create_project_skill_exception_after_dashboard_auth(
            &paths,
            &project.scope,
            "workflow.systematic-debugging",
            "1.0.0",
            "src/config.rs:10",
            "Use the project's reviewed debugging workflow for Rust failures.",
        )
        .expect("create evidence-backed project exception");
        let exception_id = added["id"].as_str().expect("exception id");
        let feedback = record_skill_feedback(
            &paths,
            &agent.agent_id,
            SkillFeedbackWrite {
                scope_id: project.scope.clone(),
                skill_id: "workflow.systematic-debugging".into(),
                version: "1.0.0".into(),
                task_type: "debug".into(),
                useful: false,
                evidence_ref: "tests/failed-debugging-run".into(),
                reason: Some("The guidance did not match this project workflow.".into()),
                idempotency_key: "project-skill-eval-1".into(),
            },
        )
        .expect("record project-scoped outcome");
        assert!(!feedback.useful);
        assert_eq!(feedback.task_type, "debug");

        let invalid_category = record_skill_feedback(
            &paths,
            &agent.agent_id,
            SkillFeedbackWrite {
                scope_id: project.scope.clone(),
                skill_id: "workflow.systematic-debugging".into(),
                version: "1.0.0".into(),
                task_type: "debug this failing test".into(),
                useful: false,
                evidence_ref: "tests/failed-debugging-run".into(),
                reason: None,
                idempotency_key: "project-skill-eval-invalid-category".into(),
            },
        );
        assert!(invalid_category.is_err());

        let evaluation = project_skill_evaluation(&paths, &project.scope, 50)
            .expect("project-scoped evaluation");
        assert_eq!(
            evaluation["feedback"][0]["skill_id"],
            "workflow.systematic-debugging"
        );
        assert_eq!(evaluation["feedback"][0]["task_type"], "debug");
        assert_eq!(evaluation["feedback"][0]["useful"], 0);
        assert_eq!(evaluation["feedback"][0]["not_useful"], 1);
        assert_eq!(evaluation["exceptions"][0]["id"], exception_id);
        assert_eq!(
            evaluation["exceptions"][0]["evidence_ref"],
            "src/config.rs:10"
        );
        assert_eq!(evaluation["metadata_is_project_scoped"], true);
        assert_eq!(evaluation["feedback_is_not_truth_or_approval"], true);

        let after = route_skills(
            &paths,
            &project.scope,
            task,
            Some("Rust"),
            Some("debug"),
            4,
            8192,
        )
        .expect("route after project exception");
        assert!(!after["selected"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item["key"] == "workflow.systematic-debugging")
        }));
        assert!(after["exceptions"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item["skill_id"] == "workflow.systematic-debugging")
        }));

        let personal = route_skills(
            &paths,
            "personal",
            task,
            Some("Rust"),
            Some("debug"),
            4,
            8192,
        )
        .expect("personal route is isolated");
        assert!(personal["selected"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item["key"] == "workflow.systematic-debugging")
        }));

        assert!(
            retract_project_skill_exception_after_dashboard_auth(
                &paths,
                &project.scope,
                exception_id,
            )
            .expect("retract project exception")
        );
        let restored = route_skills(
            &paths,
            &project.scope,
            task,
            Some("Rust"),
            Some("debug"),
            4,
            8192,
        )
        .expect("route after exception retraction");
        assert!(restored["selected"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item["key"] == "workflow.systematic-debugging")
        }));
        assert!(
            !retract_project_skill_exception_after_dashboard_auth(
                &paths,
                &project.scope,
                exception_id,
            )
            .expect("repeated retraction is idempotent")
        );
        assert!(matches!(
            project_skill_evaluation(&paths, "personal", 50),
            Err(LkeError::Conflict(_))
        ));
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn skill_activation_rejects_a_changed_seed_manifest() {
        let paths = fixture("master-skills-hash");
        init(&paths).expect("init");
        let result = approve_bundled_skills_after_dashboard_auth(&paths, &"f".repeat(64));
        assert!(matches!(result, Err(LkeError::Conflict(_))));
        assert_eq!(master_counts(&paths).expect("counts").3, 0);
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn retention_preview_is_bounded_owner_triggered_and_backup_precedes_pruning() {
        let (paths, current) = retention_fixture("retention-apply");
        let plan = propose_retention_plan_after_dashboard_auth(&paths, "personal", 365, 1)
            .expect("preview");
        assert_eq!(plan.candidate_count, 1);
        assert!(plan.estimated_bytes > 0);
        assert_eq!(
            list_retention_plans(&paths, "personal", 10).expect("list plans")[0].id,
            plan.id
        );
        let result = apply_retention_plan_after_dashboard_auth(
            &paths,
            "personal",
            &plan.id,
            &plan.expected_hash,
        )
        .expect("apply retention");
        assert_eq!(result.deleted_revisions, 1);
        assert!(result.backup_file.is_some());
        assert!(paths.backups.join(result.backup_file.unwrap()).is_file());
        let connection = open(&paths.database()).expect("open");
        let revisions: i64 = connection
            .query_row(
                "SELECT count(*) FROM node_revisions WHERE scope_id='personal' AND node_id=?1",
                [&current.id],
                |row| row.get(0),
            )
            .expect("count revisions");
        assert_eq!(revisions, 2);
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn retention_never_prunes_pins_or_master_and_revalidates_the_preview() {
        let (paths, current) = retention_fixture("retention-protected");
        let plan = propose_retention_plan_after_dashboard_auth(&paths, "personal", 365, 1)
            .expect("preview");
        assert_eq!(plan.candidate_count, 1);
        pin_node_after_dashboard_auth(&paths, "personal", &current.id, "retain history")
            .expect("pin");
        assert!(matches!(
            apply_retention_plan_after_dashboard_auth(
                &paths,
                "personal",
                &plan.id,
                &plan.expected_hash
            ),
            Err(LkeError::Conflict(_))
        ));
        assert!(matches!(
            propose_retention_plan_after_dashboard_auth(&paths, "master", 365, 1),
            Err(LkeError::Forbidden(_))
        ));
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn agent_tokens_are_hashed_scoped_and_revocable() {
        let p = fixture("agent-auth");
        init(&p).expect("init");
        let project_root = p.root.join("authorized-project");
        std::fs::create_dir_all(&project_root).expect("project directory");
        let project = project(
            &p,
            project_root.to_str().expect("utf-8"),
            Some("authorized"),
        )
        .expect("register project");
        let issued = agent_issue(&p, &project.scope, "cursor").expect("issue project credential");
        let auth = authorize_agent(&p, &issued.token).expect("authorize");
        assert!(agent_has_scope(&auth, &project.scope, false));
        assert!(agent_has_scope(&auth, &project.scope, true));
        assert!(!agent_has_scope(&auth, "personal", false));
        let c = open(&p.database()).expect("open database");
        let stored_hash: String = c
            .query_row(
                "SELECT token_sha256 FROM agents WHERE agent_id=?1",
                [&issued.agent_id],
                |r| r.get(0),
            )
            .expect("stored verifier");
        assert_eq!(stored_hash, sha(issued.token.as_bytes()));
        drop(c);

        let master = agent_issue(&p, "master", "master-reader").expect("issue Master credential");
        let master_auth = authorize_agent(&p, &master.token).expect("authorize Master reader");
        assert!(agent_has_scope(&master_auth, "master", false));
        assert!(!agent_has_scope(&master_auth, "master", true));

        agent_revoke(&p, &issued.agent_id).expect("revoke");
        assert!(matches!(
            authorize_agent(&p, &issued.token),
            Err(LkeError::Input(_))
        ));
        let _ = std::fs::remove_dir_all(p.root);
    }

    #[test]
    fn graph_neighbors_are_scoped_depth_bounded_and_hide_drafts() {
        let p = fixture("graph-neighbors");
        let initialized = init(&p).expect("init");
        let owner = initialized.token.expect("owner token");
        let project_root = p.root.join("graph-project");
        std::fs::create_dir_all(&project_root).expect("project directory");
        let project = project(&p, project_root.to_str().expect("utf-8"), Some("graph"))
            .expect("register project");
        let create = |key: &str, idem: &str| {
            write(
                &p,
                write_input(
                    &project.scope,
                    key,
                    key,
                    &format!("The {key} fixture"),
                    idem,
                ),
            )
            .expect("write graph node")
        };
        let alpha = create("graph.alpha", "graph-alpha");
        let beta = create("graph.beta", "graph-beta");
        let gamma = create("graph.gamma", "graph-gamma");
        for node in [&alpha, &beta, &gamma] {
            review(&p, &project.scope, &node.id, node.revision, &owner)
                .expect("activate graph fixture");
        }
        relate(
            &p,
            &project.scope,
            &alpha.id,
            &beta.id,
            "depends_on",
            "src/alpha.rs:1",
        )
        .expect("alpha-beta edge");
        relate(
            &p,
            &project.scope,
            &beta.id,
            &gamma.id,
            "uses",
            "src/beta.rs:2",
        )
        .expect("beta-gamma edge");
        let one_hop = neighbors(&p, &project.scope, &alpha.id, 1, 10).expect("one-hop graph");
        assert_eq!(one_hop.len(), 1);
        assert_eq!(one_hop[0].node.id, beta.id);
        assert_eq!(one_hop[0].depth, 1);
        assert_eq!(one_hop[0].direction, "outgoing");
        assert_eq!(one_hop[0].evidence_refs, vec!["src/alpha.rs:1"]);
        let two_hop = neighbors(&p, &project.scope, &alpha.id, 3, 10).expect("bounded graph");
        assert_eq!(two_hop.len(), 2);
        assert!(
            two_hop
                .iter()
                .any(|edge| edge.node.id == gamma.id && edge.depth == 2)
        );
        assert_eq!(
            neighbors(&p, &project.scope, &alpha.id, 3, 1)
                .expect("limited graph")
                .len(),
            1
        );
        assert!(neighbors(&p, "personal", &alpha.id, 1, 10).is_err());
        let _ = std::fs::remove_dir_all(p.root);
    }

    #[test]
    fn session_checkpoints_are_ordered_retained_and_end_atomically_with_handover() {
        let p = fixture("sessions");
        init(&p).expect("init");
        let project_root = p.root.join("session-project");
        std::fs::create_dir_all(&project_root).expect("project directory");
        let project = project(&p, project_root.to_str().expect("utf-8"), Some("sessions"))
            .expect("register project");
        let first_agent = agent_issue(&p, &project.scope, "session-writer").expect("writer");
        let second_agent = agent_issue(&p, &project.scope, "handover-reader").expect("reader");
        let session = session_start(
            &p,
            &first_agent.agent_id,
            &project.scope,
            "Implement the storage lifecycle",
            Some("feature/sessions"),
            Some("abcdef0123456789"),
            "session-start-1",
        )
        .expect("start session");
        assert_eq!(session.latest_sequence, 0);
        let replay = session_start(
            &p,
            &first_agent.agent_id,
            &project.scope,
            "Implement the storage lifecycle",
            Some("feature/sessions"),
            Some("abcdef0123456789"),
            "session-start-1",
        )
        .expect("idempotent start");
        assert_eq!(replay.id, session.id);

        for sequence in 0..5 {
            let checkpoint = session_checkpoint(
                &p,
                &first_agent.agent_id,
                &project.scope,
                &session.id,
                sequence,
                &serde_json::json!({
                    "goal":"Validate session lifecycle",
                    "completed":[format!("step-{sequence}")],
                    "pending":[],
                    "blockers":[],
                    "decisions":[],
                    "affected_paths":[],
                    "unresolved_conflicts":[]
                }),
                &format!("checkpoint-{sequence}"),
            )
            .expect("checkpoint");
            assert_eq!(checkpoint.sequence, sequence + 1);
        }
        let c = open(&p.database()).expect("open");
        let (count, first_sequence): (i64, i64) = c
            .query_row(
                "SELECT count(*),min(sequence) FROM checkpoints WHERE scope_id=?1 AND session_id=?2",
                rusqlite::params![project.scope, session.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("retained checkpoint range");
        assert_eq!(count, 3);
        assert_eq!(first_sequence, 3);
        drop(c);

        assert!(matches!(
            session_checkpoint(
                &p,
                &first_agent.agent_id,
                &project.scope,
                &session.id,
                0,
                &serde_json::json!({
                    "goal":"Validate session lifecycle",
                    "completed":[],
                    "pending":["stale"],
                    "blockers":[],
                    "decisions":[],
                    "affected_paths":[],
                    "unresolved_conflicts":[]
                }),
                "checkpoint-stale"
            ),
            Err(LkeError::Conflict(_))
        ));
        let end = session_end(
            &p,
            &first_agent.agent_id,
            SessionEndRequest {
                scope_id: project.scope.clone(),
                session_id: session.id.clone(),
                expected_sequence: 5,
                summary: serde_json::json!({
                    "goal":"Validate session lifecycle",
                    "completed":["all"],
                    "pending":["review"],
                    "blockers":[],
                    "decisions":[],
                    "affected_paths":[],
                    "next_action":"review",
                    "unresolved_conflicts":[]
                }),
                state: "partial".into(),
                idempotency_key: "session-end-1".into(),
            },
        )
        .expect("end");
        assert_eq!(end.sequence, 6);
        let handover = get_handover(&p, &second_agent.agent_id, &project.scope, &session.id)
            .expect("handover visible to another authorized agent");
        assert_eq!(handover.state, "partial");
        assert_eq!(handover.summary["next_action"], "review");
        let replay_end = session_end(
            &p,
            &first_agent.agent_id,
            SessionEndRequest {
                scope_id: project.scope.clone(),
                session_id: session.id.clone(),
                expected_sequence: 5,
                summary: serde_json::json!({
                    "goal":"Validate session lifecycle",
                    "completed":["all"],
                    "pending":["review"],
                    "blockers":[],
                    "decisions":[],
                    "affected_paths":[],
                    "next_action":"review",
                    "unresolved_conflicts":[]
                }),
                state: "partial".into(),
                idempotency_key: "session-end-1".into(),
            },
        )
        .expect("idempotent end");
        assert_eq!(replay_end.handover_id, end.handover_id);
        assert!(matches!(
            session_checkpoint(
                &p,
                &first_agent.agent_id,
                &project.scope,
                &session.id,
                6,
                &serde_json::json!({
                    "goal":"Validate session lifecycle",
                    "completed":[],
                    "pending":["should fail"],
                    "blockers":[],
                    "decisions":[],
                    "affected_paths":[],
                    "unresolved_conflicts":[]
                }),
                "checkpoint-closed"
            ),
            Err(LkeError::Conflict(_))
        ));
        let _ = std::fs::remove_dir_all(p.root);
    }

    #[test]
    fn session_scope_revocation_and_secret_summaries_are_rejected() {
        let p = fixture("session-guard");
        init(&p).expect("init");
        let project_root = p.root.join("guarded-project");
        std::fs::create_dir_all(&project_root).expect("project directory");
        let project = project(&p, project_root.to_str().expect("utf-8"), Some("guarded"))
            .expect("register project");
        let issued = agent_issue(&p, &project.scope, "guarded-writer").expect("writer");
        let session = session_start(
            &p,
            &issued.agent_id,
            &project.scope,
            "Validate access",
            None,
            None,
            "start-guarded",
        )
        .expect("start");
        assert!(matches!(
            session_checkpoint(
                &p,
                &issued.agent_id,
                &project.scope,
                &session.id,
                0,
                &serde_json::json!({"secret":"ghp_abcdefghijklmnopqrstuvwxyz123456"}),
                "secret-checkpoint"
            ),
            Err(LkeError::Input(_))
        ));
        agent_revoke(&p, &issued.agent_id).expect("revoke");
        assert!(matches!(
            session_checkpoint(
                &p,
                &issued.agent_id,
                &project.scope,
                &session.id,
                0,
                &serde_json::json!({
                    "goal":"Validate access",
                    "completed":[],
                    "pending":["anything"],
                    "blockers":[],
                    "decisions":[],
                    "affected_paths":[],
                    "unresolved_conflicts":[]
                }),
                "revoked-checkpoint"
            ),
            Err(LkeError::Forbidden(_))
        ));
        let _ = std::fs::remove_dir_all(p.root);
    }

    #[test]
    fn init_seeds_master_once_and_owner_review_activates_scoped_memory() {
        let p = fixture("seed");
        let first = init(&p).expect("init");
        let token = first.token.expect("one-time owner token");
        let second = init(&p).expect("idempotent init");
        assert!(second.token.is_none());
        assert_eq!(master_counts(&p).expect("counts"), (305, 15, 15, 0));
        assert!(
            master_search(&p, "visual hierarchy")
                .expect("search")
                .iter()
                .any(|hit| hit.kind == "skill"
                    && !hit.active
                    && hit.review_state == "review_required")
        );
        let input = Write {
            scope: "personal".into(),
            key: "payment.gateway".into(),
            kind: "fact".into(),
            title: "Payment gateway".into(),
            content: "The project uses Midtrans for payments".into(),
            source_ref: "config/services.php".into(),
            expected_revision: None,
            idempotency_key: "write-001".into(),
        };
        let created = write(&p, input).expect("write");
        assert_eq!(created.state, "draft");
        let active =
            review(&p, &created.scope, &created.id, created.revision, &token).expect("review");
        assert_eq!(active.state, "active");
        assert_eq!(
            search(&p, "personal", "Midtrans", false, 8)
                .expect("search")
                .len(),
            1
        );
        assert!(
            search(&p, "master", "Midtrans", true, 8)
                .expect("scope isolation")
                .is_empty()
        );
        let _ = std::fs::remove_dir_all(p.root);
    }

    fn conflict_setup(label: &str) -> (DataPaths, Project, IssuedAgent, Memory) {
        let paths = fixture(label);
        init(&paths).expect("initialize");
        let root = paths.root.join("conflict-project");
        std::fs::create_dir_all(&root).expect("project directory");
        let project = project(
            &paths,
            root.to_str().expect("UTF-8 project path"),
            Some("conflict-test"),
        )
        .expect("register project");
        let agent =
            agent_issue(&paths, &project.scope, "conflict-test").expect("issue scoped agent");
        let draft = write(
            &paths,
            write_input(
                &project.scope,
                "service.endpoint",
                "Service endpoint",
                "The service listens on port 8080.",
                "conflict-initial",
            ),
        )
        .expect("create initial memory");
        let active = review_after_dashboard_auth(&paths, &project.scope, &draft.id, draft.revision)
            .expect("confirm initial memory");
        (paths, project, agent, active)
    }

    #[test]
    fn conflict_candidates_stay_disputed_until_owner_keeps_current() {
        let (paths, project, agent, current) = conflict_setup("conflict-keep");
        let first = report_conflict(
            &paths,
            &agent.agent_id,
            ConflictWrite {
                scope_id: project.scope.clone(),
                node_id: current.id.clone(),
                expected_revision: current.revision,
                candidate_title: "Updated service endpoint".into(),
                candidate_content: "The service listens on port 9090.".into(),
                evidence_ref: "src/server.rs:22".into(),
                idempotency_key: "conflict-report-1".into(),
            },
        )
        .expect("report candidate");
        assert_eq!(first.state, "open");
        assert_eq!(
            get(&paths, &project.scope, &current.id)
                .expect("read disputed")
                .state,
            "disputed"
        );
        assert!(matches!(
            review_after_dashboard_auth(&paths, &project.scope, &current.id, current.revision),
            Err(LkeError::Conflict(_))
        ));
        let mut update = write_input(
            &project.scope,
            "service.endpoint",
            "New endpoint",
            "The service listens on port 9090.",
            "conflict-write-bypass",
        );
        update.expected_revision = Some(current.revision);
        assert!(matches!(
            write_as(&paths, &agent.agent_id, update),
            Err(LkeError::Conflict(_))
        ));
        let replay = report_conflict(
            &paths,
            &agent.agent_id,
            ConflictWrite {
                scope_id: project.scope.clone(),
                node_id: current.id.clone(),
                expected_revision: current.revision,
                candidate_title: "Updated service endpoint".into(),
                candidate_content: "The service listens on port 9090.".into(),
                evidence_ref: "src/server.rs:23".into(),
                idempotency_key: "conflict-report-duplicate".into(),
            },
        )
        .expect("deduplicate open candidate");
        assert_eq!(replay.id, first.id);
        assert_eq!(
            list_conflicts(&paths, &project.scope, 20)
                .expect("list conflicts")
                .len(),
            1
        );
        assert!(matches!(
            resolve_conflict_after_dashboard_auth(
                &paths,
                &project.scope,
                &first.id,
                current.revision + 1,
                "keep_current"
            ),
            Err(LkeError::Conflict(_))
        ));
        let kept = resolve_conflict_after_dashboard_auth(
            &paths,
            &project.scope,
            &first.id,
            current.revision,
            "keep_current",
        )
        .expect("keep current assertion");
        assert_eq!(kept.state, "active");
        assert_eq!(kept.content, current.content);
        assert!(
            list_conflicts(&paths, &project.scope, 20)
                .expect("empty conflict queue")
                .is_empty()
        );
        let details = memory_details(&paths, &project.scope, &current.id, current.revision)
            .expect("review provenance");
        assert_eq!(details.verification, "owner_confirmed");
        assert!(
            details
                .sources
                .iter()
                .any(|source| source == "owner-conflict-review")
        );
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn conflict_acceptance_creates_owner_confirmed_revision_with_candidate_evidence() {
        let (paths, project, agent, current) = conflict_setup("conflict-accept");
        let candidate = report_conflict(
            &paths,
            &agent.agent_id,
            ConflictWrite {
                scope_id: project.scope.clone(),
                node_id: current.id.clone(),
                expected_revision: current.revision,
                candidate_title: "Updated service endpoint".into(),
                candidate_content: "The service listens on port 9090.".into(),
                evidence_ref: "src/server.rs:22".into(),
                idempotency_key: "conflict-report-accept".into(),
            },
        )
        .expect("report candidate");
        let accepted = resolve_conflict_after_dashboard_auth(
            &paths,
            &project.scope,
            &candidate.id,
            current.revision,
            "accept_candidate",
        )
        .expect("accept candidate");
        assert_eq!(accepted.revision, current.revision + 1);
        assert_eq!(accepted.state, "active");
        assert_eq!(accepted.content, "The service listens on port 9090.");
        let details = memory_details(&paths, &project.scope, &accepted.id, accepted.revision)
            .expect("accepted candidate provenance");
        assert_eq!(details.verification, "owner_confirmed");
        assert!(
            details
                .sources
                .iter()
                .any(|source| source == "src/server.rs:22")
        );
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn owner_pins_protect_memory_and_feedback_is_idempotent_and_non_mutating() {
        let (paths, project, agent, current) = conflict_setup("pins-feedback");
        pin_node_after_dashboard_auth(&paths, &project.scope, &current.id, "security invariant")
            .expect("pin memory");
        assert!(is_pinned(&paths, &project.scope, &current.id).expect("read pin"));
        let before = get(&paths, &project.scope, &current.id).expect("read before feedback");
        let input = FeedbackWrite {
            scope_id: project.scope.clone(),
            node_id: current.id.clone(),
            revision: current.revision,
            useful: false,
            reason: Some("This fact was not relevant to the task.".into()),
            idempotency_key: "feedback-1".into(),
        };
        let feedback =
            record_feedback(&paths, &agent.agent_id, input.clone()).expect("record feedback");
        let replay =
            record_feedback(&paths, &agent.agent_id, input).expect("idempotent feedback replay");
        assert_eq!(feedback, replay);
        let after = get(&paths, &project.scope, &current.id).expect("read after feedback");
        assert_eq!(before.revision, after.revision);
        assert_eq!(before.state, after.state);
        let stats = memory_stats(&paths, &project.scope).expect("scope stats");
        assert_eq!(stats.pinned_nodes, 1);
        assert_eq!(stats.feedback_entries, 1);
        assert!(
            unpin_node_after_dashboard_auth(&paths, &project.scope, &current.id).expect("unpin")
        );
        assert!(!is_pinned(&paths, &project.scope, &current.id).expect("pin removed"));
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn exact_duplicate_merge_is_hash_bound_preserves_graph_evidence_and_redirects_old_ids() {
        let (paths, project, _agent, original) = conflict_setup("exact-merge");
        let duplicate_draft = write(
            &paths,
            write_input(
                &project.scope,
                "service.endpoint.duplicate",
                "Service endpoint",
                "The service listens on port 8080.",
                "exact-merge-duplicate",
            ),
        )
        .expect("create duplicate assertion");
        let duplicate = review_after_dashboard_auth(
            &paths,
            &project.scope,
            &duplicate_draft.id,
            duplicate_draft.revision,
        )
        .expect("activate duplicate assertion");
        let neighbor_draft = write(
            &paths,
            write_input(
                &project.scope,
                "service.worker",
                "Service worker",
                "The background worker processes queued jobs.",
                "exact-merge-neighbor",
            ),
        )
        .expect("create neighbor");
        let neighbor = review_after_dashboard_auth(
            &paths,
            &project.scope,
            &neighbor_draft.id,
            neighbor_draft.revision,
        )
        .expect("activate neighbor");

        let source_edge_id = Uuid::new_v4().to_string();
        let target_edge_id = Uuid::new_v4().to_string();
        let self_edge_id = Uuid::new_v4().to_string();
        let source_edge_evidence = Uuid::new_v4().to_string();
        let target_edge_evidence = Uuid::new_v4().to_string();
        let self_edge_evidence = Uuid::new_v4().to_string();
        {
            let mut connection = open(&paths.database()).expect("open fixture DB");
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .expect("begin fixture edges");
            for (evidence_id, reference) in [
                (&source_edge_evidence, "src/source-edge.rs:4"),
                (&target_edge_evidence, "src/target-edge.rs:7"),
                (&self_edge_evidence, "src/self-edge.rs:9"),
            ] {
                transaction
                    .execute(
                        "INSERT INTO evidence(id,scope_id,source_ref,created_at)
                         VALUES(?1,?2,?3,?4)",
                        rusqlite::params![
                            evidence_id,
                            project.scope,
                            reference,
                            now().expect("time")
                        ],
                    )
                    .expect("insert edge evidence");
            }
            for (edge_id, source_id, target_id, evidence_id, relation) in [
                (
                    &source_edge_id,
                    &duplicate.id,
                    &neighbor.id,
                    &source_edge_evidence,
                    "uses",
                ),
                (
                    &target_edge_id,
                    &original.id,
                    &neighbor.id,
                    &target_edge_evidence,
                    "uses",
                ),
                (
                    &self_edge_id,
                    &duplicate.id,
                    &original.id,
                    &self_edge_evidence,
                    "depends_on",
                ),
            ] {
                transaction
                    .execute(
                        "INSERT INTO edges(id,scope_id,source_id,target_id,relation,created_at)
                         VALUES(?1,?2,?3,?4,?5,?6)",
                        rusqlite::params![
                            edge_id,
                            project.scope,
                            source_id,
                            target_id,
                            relation,
                            now().expect("time")
                        ],
                    )
                    .expect("insert edge");
                transaction
                    .execute(
                        "INSERT INTO edge_evidence(scope_id,edge_id,evidence_id) VALUES(?1,?2,?3)",
                        rusqlite::params![project.scope, edge_id, evidence_id],
                    )
                    .expect("attach edge evidence");
            }
            transaction.commit().expect("commit fixture edges");
        }
        pin_node_after_dashboard_auth(
            &paths,
            &project.scope,
            &duplicate.id,
            "preserve duplicate pin",
        )
        .expect("pin duplicate");

        let first_preview = exact_duplicate_merge_candidates(&paths, &project.scope, 20)
            .expect("preview exact duplicates");
        let pair = first_preview
            .iter()
            .find(|item| {
                let source = item["source_id"].as_str().unwrap_or("");
                let target = item["target_id"].as_str().unwrap_or("");
                (source == duplicate.id && target == original.id)
                    || (source == original.id && target == duplicate.id)
            })
            .expect("find duplicate pair");
        let source_id = pair["source_id"].as_str().expect("source ID").to_string();
        let target_id = pair["target_id"].as_str().expect("target ID").to_string();
        let stale_hash = pair["expected_hash"]
            .as_str()
            .expect("preview hash")
            .to_string();
        let phrase = pair["confirmation_phrase"]
            .as_str()
            .expect("confirmation phrase")
            .to_string();
        pin_node_after_dashboard_auth(&paths, &project.scope, &source_id, "preserve source pin")
            .expect("pin merge source");

        assert!(matches!(
            merge_exact_duplicate_after_dashboard_auth(
                &paths,
                &project.scope,
                &source_id,
                &target_id,
                &stale_hash,
                "wrong phrase"
            ),
            Err(LkeError::Input(_))
        ));
        {
            let connection = open(&paths.database()).expect("open fixture DB");
            let changed_evidence_id = Uuid::new_v4().to_string();
            connection
                .execute(
                    "INSERT INTO evidence(id,scope_id,source_ref,created_at)
                     VALUES(?1,?2,'src/changed-edge.rs:1',?3)",
                    rusqlite::params![changed_evidence_id, project.scope, now().expect("time")],
                )
                .expect("insert changed evidence");
            connection
                .execute(
                    "INSERT INTO edge_evidence(scope_id,edge_id,evidence_id)
                     VALUES(?1,?2,?3)",
                    rusqlite::params![project.scope, source_edge_id, changed_evidence_id],
                )
                .expect("change evidence after preview");
        }
        assert!(matches!(
            merge_exact_duplicate_after_dashboard_auth(
                &paths,
                &project.scope,
                &source_id,
                &target_id,
                &stale_hash,
                &phrase
            ),
            Err(LkeError::Conflict(_))
        ));

        let refreshed = exact_duplicate_merge_candidates(&paths, &project.scope, 20)
            .expect("refresh exact duplicate preview");
        let pair = refreshed
            .iter()
            .find(|item| {
                item["source_id"].as_str() == Some(source_id.as_str())
                    && item["target_id"].as_str() == Some(target_id.as_str())
            })
            .expect("refreshed pair");
        let expected_hash = pair["expected_hash"].as_str().expect("fresh hash");
        let result = merge_exact_duplicate_after_dashboard_auth(
            &paths,
            &project.scope,
            &source_id,
            &target_id,
            expected_hash,
            &phrase,
        )
        .expect("merge exact duplicate");
        let redirected = get(&paths, &project.scope, &source_id).expect("resolve old node ID");
        assert_eq!(redirected.id, target_id);
        assert!(is_pinned(&paths, &project.scope, &target_id).expect("target pin state"));
        assert!(!is_pinned(&paths, &project.scope, &source_id).expect("source pin state"));
        let neighbors =
            neighbors(&paths, &project.scope, &source_id, 1, 20).expect("follow redirect");
        assert!(neighbors.iter().any(|item| item.node.id == neighbor.id));

        let connection = open(&paths.database()).expect("open merged DB");
        let merged_edge_count: i64 = connection
            .query_row(
                "SELECT count(*) FROM edges
             WHERE scope_id=?1 AND source_id=?2 AND target_id=?3 AND relation='uses'",
                rusqlite::params![project.scope, target_id, neighbor.id],
                |row| row.get(0),
            )
            .expect("count merged edges");
        assert_eq!(merged_edge_count, 1);
        let merged_edge_evidence: i64 = connection
            .query_row(
                "SELECT count(*) FROM edge_evidence ee JOIN edges e
               ON e.scope_id=ee.scope_id AND e.id=ee.edge_id
             WHERE e.scope_id=?1 AND e.source_id=?2 AND e.target_id=?3 AND e.relation='uses'",
                rusqlite::params![project.scope, target_id, neighbor.id],
                |row| row.get(0),
            )
            .expect("count merged edge evidence");
        assert_eq!(merged_edge_evidence, 3);
        let self_evidence_preserved: i64 = connection
            .query_row(
                "SELECT count(*) FROM revision_evidence
             WHERE scope_id=?1 AND node_id=?2 AND evidence_id=?3",
                rusqlite::params![project.scope, target_id, self_edge_evidence],
                |row| row.get(0),
            )
            .expect("check self-loop evidence");
        assert_eq!(self_evidence_preserved, 1);
        let backup = PathBuf::from(result["backup_file"].as_str().expect("backup path"));
        assert!(backup.is_file());
        validate_database(&backup).expect("validate pre-merge backup");
        let _ = std::fs::remove_dir_all(paths.root);
    }

    fn compaction_setup(label: &str) -> (DataPaths, Project, IssuedAgent, Memory) {
        let (paths, project, agent, first) = conflict_setup(label);
        let mut update = write_input(
            &project.scope,
            "service.endpoint",
            "Service endpoint revision two",
            "The service listens on port 9090.",
            "compaction-revision-two",
        );
        update.expected_revision = Some(first.revision);
        update.source_ref = "src/server.rs:20".into();
        let draft = write_as(&paths, &agent.agent_id, update).expect("write second revision");
        let current =
            review_after_dashboard_auth(&paths, &project.scope, &draft.id, draft.revision)
                .expect("confirm second revision");
        (paths, project, agent, current)
    }

    fn compaction_input(project: &Project, current: &Memory, key: &str) -> CompactionWrite {
        CompactionWrite {
            scope_id: project.scope.clone(),
            node_id: current.id.clone(),
            expected_revision: current.revision,
            input_revisions: vec![1, current.revision],
            proposed_title: "Service endpoint".into(),
            proposed_content: "The service listens on port 9090 for API traffic.".into(),
            idempotency_key: key.into(),
        }
    }

    #[test]
    fn owner_compaction_preserves_evidence_and_undoes_only_while_current_is_unchanged() {
        let (paths, project, agent, current) = compaction_setup("compact-undo");
        pin_node_after_dashboard_auth(&paths, &project.scope, &current.id, "keep precise")
            .expect("pin node");
        assert!(matches!(
            propose_compaction(
                &paths,
                &agent.agent_id,
                compaction_input(&project, &current, "compaction-pinned")
            ),
            Err(LkeError::Conflict(_))
        ));
        unpin_node_after_dashboard_auth(&paths, &project.scope, &current.id).expect("unpin node");
        let request = compaction_input(&project, &current, "compaction-plan");
        let plan = propose_compaction(&paths, &agent.agent_id, request.clone())
            .expect("propose compaction");
        let replay =
            propose_compaction(&paths, &agent.agent_id, request).expect("idempotent plan replay");
        assert_eq!(plan, replay);
        assert_eq!(
            list_compaction_plans(&paths, &project.scope, 20)
                .expect("list pending plans")
                .len(),
            1
        );
        pin_node_after_dashboard_auth(
            &paths,
            &project.scope,
            &current.id,
            "owner pinned after proposal",
        )
        .expect("pin after proposal");
        assert!(matches!(
            apply_compaction_after_dashboard_auth(
                &paths,
                &project.scope,
                &plan.id,
                &plan.expected_hash
            ),
            Err(LkeError::Conflict(_))
        ));
        unpin_node_after_dashboard_auth(&paths, &project.scope, &current.id)
            .expect("unpin before explicit apply");
        let operation = apply_compaction_after_dashboard_auth(
            &paths,
            &project.scope,
            &plan.id,
            &plan.expected_hash,
        )
        .expect("apply owner-approved plan");
        let compacted = get(&paths, &project.scope, &current.id).expect("read compacted node");
        assert_eq!(compacted.revision, current.revision + 1);
        assert_eq!(
            compacted.content,
            "The service listens on port 9090 for API traffic."
        );
        assert_eq!(compacted.state, "active");
        let details = memory_details(&paths, &project.scope, &current.id, compacted.revision)
            .expect("read consolidated provenance");
        assert!(
            details
                .sources
                .iter()
                .any(|source| source == "src/config.rs:10")
        );
        assert!(
            details
                .sources
                .iter()
                .any(|source| source == "src/server.rs:20")
        );
        let restored = undo_compaction_after_dashboard_auth(&paths, &project.scope, &operation.id)
            .expect("undo compaction");
        assert_eq!(restored.revision, current.revision);
        assert_eq!(restored.content, current.content);
        assert_eq!(restored.state, "active");
        assert!(matches!(
            undo_compaction_after_dashboard_auth(&paths, &project.scope, &operation.id),
            Err(LkeError::Conflict(_))
        ));
        let operations =
            list_compaction_operations(&paths, &project.scope, 20).expect("list operation history");
        assert_eq!(operations.len(), 1);
        assert!(operations[0].undone_at.is_some());
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn stale_compaction_plan_cannot_replace_a_newer_revision() {
        let (paths, project, agent, current) = compaction_setup("compact-stale");
        let plan = propose_compaction(
            &paths,
            &agent.agent_id,
            compaction_input(&project, &current, "compaction-stale"),
        )
        .expect("propose plan");
        let mut update = write_input(
            &project.scope,
            "service.endpoint",
            "Service endpoint revision three",
            "The service listens on port 7070.",
            "compaction-newer-write",
        );
        update.expected_revision = Some(current.revision);
        let newer = write_as(&paths, &agent.agent_id, update).expect("write newer revision");
        review_after_dashboard_auth(&paths, &project.scope, &newer.id, newer.revision)
            .expect("confirm newer revision");
        assert!(matches!(
            apply_compaction_after_dashboard_auth(
                &paths,
                &project.scope,
                &plan.id,
                &plan.expected_hash
            ),
            Err(LkeError::Conflict(_))
        ));
        assert_eq!(
            get(&paths, &project.scope, &current.id)
                .expect("read current")
                .content,
            "The service listens on port 7070."
        );
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn dashboard_audit_feed_is_bounded_and_redacts_metadata() {
        let paths = fixture("audit-feed");
        init(&paths).expect("initialize");
        let mut connection = open(&paths.database()).expect("open database");
        let transaction = connection.transaction().expect("start transaction");
        audit(
            &transaction,
            "personal",
            "fixture_audit_action",
            "fixture-object",
            now().expect("current time"),
            r#"{"secret":"must not be returned"}"#,
        )
        .expect("record audit event");
        transaction.commit().expect("commit audit event");

        let feed = dashboard_audit_events(&paths, Some("personal"), 10).expect("audit feed");
        let events = feed["events"].as_array().expect("events array");
        let event = events
            .iter()
            .find(|event| event["action"] == "fixture_audit_action")
            .expect("fixture audit event");
        assert_eq!(event["object_id"], "fixture-object");
        assert!(event.get("metadata").is_none());
        assert_eq!(feed["metadata_redacted"], true);
        assert!(matches!(
            dashboard_audit_events(&paths, Some("missing-scope"), 10),
            Err(LkeError::NotFound(_))
        ));
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn scope_purge_is_hash_bound_backed_up_and_keeps_master_protected() {
        let paths = fixture("scope-purge");
        init(&paths).expect("initialize");
        write(
            &paths,
            write_input(
                "personal",
                "purge.first",
                "First private fact",
                "Sensitive content for purge test",
                "purge-first",
            ),
        )
        .expect("write first fact");
        let first_preview = scope_purge_preview(&paths, "personal").expect("preview first");
        assert_eq!(first_preview["counts"]["nodes"], 1);
        let expected_first = first_preview["expected_hash"]
            .as_str()
            .expect("first preview hash");
        write(
            &paths,
            write_input(
                "personal",
                "purge.second",
                "Second private fact",
                "Another sensitive fact",
                "purge-second",
            ),
        )
        .expect("write second fact");
        assert!(matches!(
            purge_scope_after_dashboard_auth(
                &paths,
                "personal",
                expected_first,
                "PURGE SCOPE personal"
            ),
            Err(LkeError::Conflict(_))
        ));
        assert!(matches!(
            scope_purge_preview(&paths, "master"),
            Err(LkeError::Conflict(_))
        ));
        let preview = scope_purge_preview(&paths, "personal").expect("fresh preview");
        let expected_hash = preview["expected_hash"].as_str().expect("preview hash");
        assert!(matches!(
            purge_scope_after_dashboard_auth(&paths, "personal", expected_hash, "wrong phrase"),
            Err(LkeError::Input(_))
        ));
        let result = purge_scope_after_dashboard_auth(
            &paths,
            "personal",
            expected_hash,
            "PURGE SCOPE personal",
        )
        .expect("purge scope");
        assert_eq!(result["state"], "purged");
        assert_eq!(result["backup_contains_pre_purge_data"], true);
        assert!(Path::new(result["backup_file"].as_str().expect("backup path")).is_file());
        assert_eq!(
            scope_purge_preview(&paths, "personal").expect("empty preview")["total_records"],
            0
        );
        let _ = std::fs::remove_dir_all(paths.root);
    }

    fn sample_master_import() -> MasterImportInput {
        MasterImportInput {
            schema_version: 1,
            pack_id: "external-pack".into(),
            version: "1.0.0".into(),
            source_url: "https://example.org/skills".into(),
            upstream_revision: "0123456789abcdef".into(),
            source_path: "skills/debugging/SKILL.md".into(),
            license_identifier: "MIT".into(),
            license_text_sha256: None,
            skills: vec![MasterImportSkill {
                id: "debugging.systematic".into(),
                title: "Systematic debugging".into(),
                description: "Evidence-first debugging checklist".into(),
                content_markdown: "# Systematic debugging\n\nReproduce the failure and test one hypothesis at a time.".into(),
            }],
            resources: vec![MasterImportResource {
                skill_id: "debugging.systematic".into(),
                resource_id: "checklist".into(),
                path: "resources/checklist.md".into(),
                media_type: "text/markdown".into(),
                content_text: "# Checklist\n\nCapture the failing command and expected result.".into(),
            }],
        }
    }

    #[test]
    fn legacy_import_manifest_without_resources_still_deserializes_and_hashes() {
        let mut legacy = sample_master_import();
        legacy.resources.clear();

        let serialized = serde_json::to_value(&legacy).expect("serialize legacy shape");
        assert!(serialized.get("resources").is_none());

        let deserialized: MasterImportInput =
            serde_json::from_value(serialized).expect("deserialize old manifest without resources");
        assert!(deserialized.resources.is_empty());
        let canonical = validate_master_import(&deserialized).expect("validate old manifest");
        assert!(!canonical.contains("\"resources\""));
    }

    #[test]
    fn import_preview_is_read_only_and_detects_duplicate_pack_versions() {
        let paths = fixture("import-preview");
        init(&paths).expect("initialize");
        let input = sample_master_import();
        let preview = preview_master_import(&paths, &input).expect("preview");
        assert_eq!(preview["writes_database"], false);
        assert_eq!(preview["executes_content"], false);
        assert_eq!(preview["status"], "would_be_quarantined");
        assert_eq!(preview["resource_count"], 1);
        assert_eq!(preview["resources"][0]["path"], "resources/checklist.md");
        assert_eq!(
            list_master_imports(&paths, 10).expect("empty quarantine")["total"],
            0
        );
        let staged = stage_master_import_after_dashboard_auth(&paths, &input).expect("stage");
        assert_eq!(staged["manifest_sha256"], preview["manifest_sha256"]);
        assert!(matches!(
            preview_master_import(&paths, &input),
            Err(LkeError::Conflict(_))
        ));
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn imported_skill_paths_and_markup_are_rejected_before_quarantine() {
        let paths = fixture("import-path-guard");
        init(&paths).expect("initialize");
        let mut input = sample_master_import();
        input.source_path = "skills/../../outside/SKILL.md".into();
        assert!(matches!(
            stage_master_import_after_dashboard_auth(&paths, &input),
            Err(LkeError::Input(_))
        ));
        input.source_path = "skills/debugging/SKILL.md".into();
        input.skills[0].content_markdown = "<script>alert(1)</script>".into();
        assert!(matches!(
            stage_master_import_after_dashboard_auth(&paths, &input),
            Err(LkeError::Input(_))
        ));
        input.skills[0].content_markdown = "Safe markdown".into();
        input.resources[0].path = "resources/../outside.md".into();
        assert!(matches!(
            stage_master_import_after_dashboard_auth(&paths, &input),
            Err(LkeError::Input(_))
        ));
        input.resources[0].path = "resources/checklist.md".into();
        input.resources[0].media_type = "text/html".into();
        assert!(matches!(
            stage_master_import_after_dashboard_auth(&paths, &input),
            Err(LkeError::Input(_))
        ));
        input.resources[0].media_type = "text/markdown".into();
        input.resources[0].content_text = "x".repeat(MAX_SKILL_RESOURCE_BYTES);
        assert!(validate_master_import(&input).is_ok());
        input.resources[0].content_text = "x".repeat(MAX_SKILL_RESOURCE_BYTES + 1);
        assert!(matches!(
            validate_master_import(&input),
            Err(LkeError::Input(_))
        ));
        input.resources[0].content_text =
            "# Checklist\n\nCapture the failing command and expected result.".into();
        input.skills.push(input.skills[0].clone());
        assert!(matches!(
            stage_master_import_after_dashboard_auth(&paths, &input),
            Err(LkeError::Input(_))
        ));
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn imported_pack_stays_quarantined_until_license_review_and_never_auto_activates() {
        let paths = fixture("import-quarantine");
        init(&paths).expect("initialize");
        let mut input = sample_master_import();
        input.license_identifier = "NOASSERTION".into();
        let staged = stage_master_import_after_dashboard_auth(&paths, &input).expect("quarantine");
        assert_eq!(staged["status"], "quarantined");
        let id = staged["import_id"].as_str().expect("import ID");
        let hash = staged["manifest_sha256"].as_str().expect("hash");
        let detail = get_master_import_after_dashboard_auth(&paths, id).expect("detail");
        assert_eq!(
            detail["manifest"]["skills"].as_array().map(Vec::len),
            Some(1)
        );
        assert!(matches!(
            review_master_import_after_dashboard_auth(
                &paths,
                id,
                hash,
                "approve",
                true,
                Some("Reviewed")
            ),
            Err(LkeError::Input(_))
        ));
        let still_quarantined = get_master_import_after_dashboard_auth(&paths, id)
            .expect("unchanged after failed review");
        assert_eq!(still_quarantined["status"], "quarantined");
        let mut corrected = input.clone();
        corrected.license_identifier = "MIT".into();
        let revised = revise_master_import_after_dashboard_auth(&paths, id, hash, &corrected)
            .expect("correct manifest license while quarantined");
        let revised_hash = revised["manifest_sha256"].as_str().expect("revised hash");
        assert_ne!(hash, revised_hash);
        assert!(matches!(
            review_master_import_after_dashboard_auth(&paths, id, hash, "approve", true, None),
            Err(LkeError::Conflict(_))
        ));
        let approved = review_master_import_after_dashboard_auth(
            &paths,
            id,
            revised_hash,
            "approve",
            true,
            Some("Verified the corrected license"),
        )
        .expect("review corrected manifest");
        assert_eq!(approved["status"], "approved_pending_activation");
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn license_approved_import_remains_pending_activation_and_is_hash_bound() {
        let paths = fixture("import-review");
        init(&paths).expect("initialize");
        let staged = stage_master_import_after_dashboard_auth(&paths, &sample_master_import())
            .expect("quarantine");
        let id = staged["import_id"].as_str().expect("import ID");
        let hash = staged["manifest_sha256"].as_str().expect("hash");
        assert!(matches!(
            review_master_import_after_dashboard_auth(
                &paths,
                id,
                &"0".repeat(64),
                "approve",
                true,
                None
            ),
            Err(LkeError::Conflict(_))
        ));
        let approved = review_master_import_after_dashboard_auth(
            &paths,
            id,
            hash,
            "approve",
            true,
            Some("Source and license checked by owner"),
        )
        .expect("owner license review");
        assert_eq!(approved["status"], "approved_pending_activation");
        assert_eq!(approved["active"], false);
        assert_eq!(master_counts(&paths).expect("seed counts").3, 0);
        assert_eq!(
            list_master_imports(&paths, 10).expect("import list")["total"],
            1
        );
        let duplicate = stage_master_import_after_dashboard_auth(&paths, &sample_master_import());
        assert!(matches!(duplicate, Err(LkeError::Conflict(_))));
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn revoked_external_skill_version_cannot_route_or_reactivate() {
        let paths = fixture("import-revoke");
        init(&paths).expect("initialize");
        let staged = stage_master_import_after_dashboard_auth(&paths, &sample_master_import())
            .expect("stage import");
        let import_id = staged["import_id"].as_str().expect("import ID");
        let manifest_hash = staged["manifest_sha256"].as_str().expect("manifest hash");
        review_master_import_after_dashboard_auth(
            &paths,
            import_id,
            manifest_hash,
            "approve",
            true,
            Some("Verified source and license"),
        )
        .expect("review license");
        activate_master_import_after_dashboard_auth(&paths, import_id, manifest_hash)
            .expect("activate import");

        let revoked = revoke_master_import_after_dashboard_auth(&paths, import_id, manifest_hash)
            .expect("revoke version");
        assert_eq!(revoked["status"], "revoked");
        assert_eq!(revoked["active"], false);
        assert_eq!(
            get_master_import_after_dashboard_auth(&paths, import_id).expect("revoked import")["status"],
            "rejected"
        );
        assert!(
            list_active_skills(&paths, None, None, 0, 50)
                .expect("no revoked skills are active")
                .is_empty()
        );
        assert!(matches!(
            activate_master_import_after_dashboard_auth(&paths, import_id, manifest_hash),
            Err(LkeError::Conflict(_))
        ));
        let _ = std::fs::remove_dir_all(paths.root);
    }

    #[test]
    fn external_skill_activation_keeps_baseline_and_rolls_back_to_prior_version() {
        let paths = fixture("import-lifecycle");
        init(&paths).expect("initialize");
        let seed_hash = crate::seed::validate_embedded()
            .expect("embedded seed")
            .manifest_sha256;
        approve_bundled_skills_after_dashboard_auth(&paths, &seed_hash)
            .expect("activate reviewed original starter");

        let first = sample_master_import();
        let staged_first =
            stage_master_import_after_dashboard_auth(&paths, &first).expect("stage v1");
        let first_id = staged_first["import_id"].as_str().expect("v1 import ID");
        let first_hash = staged_first["manifest_sha256"].as_str().expect("v1 hash");
        review_master_import_after_dashboard_auth(
            &paths,
            first_id,
            first_hash,
            "approve",
            true,
            Some("Verified upstream source and MIT license"),
        )
        .expect("review v1 license");
        assert!(matches!(
            activate_master_import_after_dashboard_auth(&paths, first_id, &"0".repeat(64)),
            Err(LkeError::Conflict(_))
        ));
        activate_master_import_after_dashboard_auth(&paths, first_id, first_hash)
            .expect("activate v1");
        assert_eq!(master_counts(&paths).expect("active count").3, 16);
        let inventory = master_skill_inventory(&paths, 50).expect("complete skill inventory");
        assert_eq!(inventory["active_packs"], 2);
        assert_eq!(
            inventory["skills"]
                .as_array()
                .expect("inventory skills")
                .len(),
            16
        );
        assert!(
            inventory["packs"]
                .as_array()
                .expect("pack inventory")
                .iter()
                .any(|pack| pack["pack_id"] == "external-pack" && pack["active"] == true)
        );
        assert!(
            inventory["skills"]
                .as_array()
                .expect("inventory skills")
                .iter()
                .any(|skill| skill["stable_key"] == "external-pack::debugging.systematic")
        );

        let first_page = master_skill_inventory_page(&paths, 0, 1, None).expect("first page");
        let second_page = master_skill_inventory_page(&paths, 1, 1, None).expect("second page");
        assert_eq!(first_page["next_offset"], 1);
        assert_eq!(second_page["offset"], 1);
        assert_ne!(
            first_page["skills"][0]["stable_key"],
            second_page["skills"][0]["stable_key"]
        );
        let filtered =
            master_skill_inventory_page(&paths, 0, 50, Some("evidence-first")).expect("filter");
        assert_eq!(filtered["skill_count"], 1);
        assert_eq!(
            filtered["skills"][0]["stable_key"],
            "external-pack::debugging.systematic"
        );

        let resource_v1 = get_active_skill_resource(
            &paths,
            "external-pack::debugging.systematic",
            "1.0.0",
            "checklist",
        )
        .expect("read explicit active skill resource");
        assert_eq!(resource_v1["media_type"], "text/markdown");
        assert_eq!(resource_v1["execution"], "text_only");
        assert_eq!(
            resource_v1["content"],
            "# Checklist\n\nCapture the failing command and expected result."
        );

        let routed_v1 = route_skills(
            &paths,
            "personal",
            "Debugging a failing MCP test",
            Some("Rust"),
            Some("debug"),
            3,
            8192,
        )
        .expect("route v1");
        let selected_v1 = routed_v1["selected"].as_array().expect("selected skills");
        let imported_v1 = selected_v1
            .iter()
            .find(|skill| skill["key"] == "external-pack::debugging.systematic")
            .expect("external v1 selected");
        assert_eq!(imported_v1["license_state"], "owner_reviewed");
        assert_eq!(imported_v1["license_identifier"], "MIT");

        let mut second = first.clone();
        second.version = "2.0.0".into();
        second.skills[0].content_markdown =
            "# Systematic debugging v2\n\nCapture the failing test and isolate one regression."
                .into();
        let staged_second =
            stage_master_import_after_dashboard_auth(&paths, &second).expect("stage v2");
        let second_id = staged_second["import_id"].as_str().expect("v2 import ID");
        let second_hash = staged_second["manifest_sha256"].as_str().expect("v2 hash");
        review_master_import_after_dashboard_auth(
            &paths,
            second_id,
            second_hash,
            "approve",
            true,
            Some("Verified new immutable version and license"),
        )
        .expect("review v2 license");
        activate_master_import_after_dashboard_auth(&paths, second_id, second_hash)
            .expect("activate v2");
        assert_eq!(master_counts(&paths).expect("v2 active count").3, 16);
        assert_eq!(
            get_master_import_after_dashboard_auth(&paths, first_id).expect("v1 state")["status"],
            "approved_pending_activation"
        );

        let rollback = rollback_master_import_after_dashboard_auth(&paths, second_id, second_hash)
            .expect("rollback to v1");
        assert_eq!(rollback["active_version"], "1.0.0");
        assert_eq!(
            get_master_import_after_dashboard_auth(&paths, first_id).expect("restored v1")["status"],
            "activated"
        );
        assert_eq!(
            get_master_import_after_dashboard_auth(&paths, second_id).expect("rolled v2")["status"],
            "approved_pending_activation"
        );
        let routed_after_rollback = route_skills(
            &paths,
            "personal",
            "Debugging a failing MCP test",
            Some("Rust"),
            Some("debug"),
            3,
            8192,
        )
        .expect("route after rollback");
        assert!(
            routed_after_rollback["selected"]
                .as_array()
                .expect("selected after rollback")
                .iter()
                .any(|skill| skill["revision"] == "1.0.0")
        );

        let no_prior = rollback_master_import_after_dashboard_auth(&paths, first_id, first_hash)
            .expect("disable first imported version");
        assert_eq!(no_prior["active"], false);
        assert_eq!(master_counts(&paths).expect("starter remains active").3, 15);
        let _ = std::fs::remove_dir_all(paths.root);
    }
}
