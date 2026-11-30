use std::path::PathBuf;
use serde::{Deserialize, Serialize};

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
pub(crate) struct PortableGraphBundle {
    pub(crate) format: String,
    pub(crate) schema_version: u8,
    pub(crate) exported_at: i64,
    pub(crate) source_plane: String,
    pub(crate) nodes: Vec<PortableGraphNode>,
    pub(crate) edges: Vec<PortableGraphEdge>,
    pub(crate) conflicts: Vec<PortableGraphConflict>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PortableGraphNode {
    pub(crate) id: String,
    pub(crate) canonical_key: String,
    pub(crate) node_type: String,
    pub(crate) created_at: i64,
    pub(crate) revisions: Vec<PortableGraphRevision>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PortableGraphRevision {
    pub(crate) revision: i64,
    pub(crate) title: String,
    pub(crate) content: String,
    pub(crate) content_sha256: String,
    pub(crate) verification: String,
    pub(crate) state: String,
    pub(crate) created_at: i64,
    pub(crate) is_current: bool,
    pub(crate) evidence: Vec<PortableGraphEvidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PortableGraphEdge {
    pub(crate) id: String,
    pub(crate) source_id: String,
    pub(crate) target_id: String,
    pub(crate) relation: String,
    pub(crate) created_at: i64,
    pub(crate) evidence: Vec<PortableGraphEvidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PortableGraphConflict {
    pub(crate) node_id: String,
    pub(crate) base_revision: i64,
    pub(crate) candidate_title: String,
    pub(crate) candidate_content: String,
    pub(crate) evidence: PortableGraphEvidence,
    pub(crate) reported_by: String,
    pub(crate) created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PortableGraphEvidence {
    pub(crate) source_ref: String,
    pub(crate) created_at: i64,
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
pub(crate) struct CompactionPlanRow {
    pub(crate) scope_id: String,
    pub(crate) node_id: String,
    pub(crate) expected_revision: i64,
    pub(crate) input_revisions_json: String,
    pub(crate) proposed_title: String,
    pub(crate) proposed_content: String,
    pub(crate) expected_hash: String,
    pub(crate) state: String,
    pub(crate) expires_at: i64,
    pub(crate) created_by: String,
    pub(crate) created_at: i64,
    pub(crate) plan_id: String,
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
pub(crate) struct RetentionPlanRow {
    pub(crate) scope_id: String,
    pub(crate) older_than_days: i64,
    pub(crate) keep_revisions: i64,
    pub(crate) cutoff_at: i64,
    pub(crate) candidates_json: String,
    pub(crate) truncated: bool,
    pub(crate) expected_hash: String,
    pub(crate) state: String,
    pub(crate) expires_at: i64,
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

pub(crate) type HandoverRow = (String, String, Option<String>, Option<String>, String, i64);
pub(crate) type MasterImportRow = (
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
pub(crate) type MasterImportActivationRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
);


#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SearchHit {
    pub memory: Memory,
    pub lexical_rank: Option<u32>,
    pub vector_score: Option<f32>,
    pub fused_score: f32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SearchResult {
    pub hits: Vec<SearchHit>,
    pub mode: String,
    pub embedding_model: Option<String>,
    pub embedding_fallback_reason: Option<String>,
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

#[derive(Debug, Clone)]
pub(crate) struct ActiveSkill {
    pub(crate) stable_key: String,
    pub(crate) revision: String,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) trust_state: String,
    pub(crate) status: String,
    pub(crate) protected: bool,
    pub(crate) content: serde_json::Value,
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

pub(crate) fn unknown_skill_task_type() -> String {
    "unknown".into()
}

