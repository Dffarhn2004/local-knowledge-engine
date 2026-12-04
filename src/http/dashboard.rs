use crate::{chat, error::LkeError, paths::DataPaths, storage};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const HOST: &str = "127.0.0.1:7890";
const ORIGIN: &str = "http://127.0.0.1:7890";
const SESSION_TTL: Duration = Duration::from_secs(1800);
const DASHBOARD_HTML: &str = concat!(
    include_str!("../../assets/dashboard/document-start.html"),
    include_str!("../../assets/dashboard/shell.html"),
    include_str!("../../assets/dashboard/app-start.html"),
    include_str!("../../assets/dashboard/views/overview.html"),
    include_str!("../../assets/dashboard/views/knowledge.html"),
    include_str!("../../assets/dashboard/views/reviews.html"),
    include_str!("../../assets/dashboard/views/skills.html"),
    include_str!("../../assets/dashboard/views/chat.html"),
    include_str!("../../assets/dashboard/views/agents.html"),
    include_str!("../../assets/dashboard/views/maintenance.html"),
    include_str!("../../assets/dashboard/app-end.html"),
);

#[derive(Clone)]
struct StateData {
    paths: DataPaths,
    sessions: Arc<Mutex<Sessions>>,
    /// Only one agent process runs at a time.
    chat_busy: Arc<AtomicBool>,
    /// Only one sign-in window at a time.
    login_busy: Arc<AtomicBool>,
}
#[derive(Default)]
struct Sessions {
    values: HashMap<String, OwnerSession>,
}
struct OwnerSession {
    csrf: String,
    csrf_hash: String,
    expires: Instant,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScopeQuery {
    scope_id: String,
    offset: Option<usize>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    scope_id: String,
    expected_revision: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConflictQuery {
    scope_id: String,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConflictResolutionInput {
    scope_id: String,
    expected_revision: i64,
    decision: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PinInput {
    scope_id: String,
    reason: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompactionQuery {
    scope_id: String,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompactionDecisionInput {
    scope_id: String,
    expected_hash: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillQuery {
    limit: Option<usize>,
    offset: Option<usize>,
    query: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillExceptionInput {
    scope_id: String,
    skill_id: String,
    version: String,
    evidence_ref: String,
    reason: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillExceptionRetractInput {
    scope_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuditQuery {
    scope_id: Option<String>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillActivationInput {
    expected_manifest_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillImportQuery {
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillImportReviewInput {
    expected_manifest_sha256: String,
    decision: String,
    license_reviewed: bool,
    notes: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillImportLifecycleInput {
    expected_manifest_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillImportRevisionInput {
    expected_manifest_sha256: String,
    manifest: storage::MasterImportInput,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScopePurgePreviewInput {
    scope_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScopePurgeApplyInput {
    scope_id: String,
    expected_hash: String,
    confirmation: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RetentionPreviewInput {
    scope_id: String,
    older_than_days: i64,
    keep_revisions: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RetentionApplyInput {
    scope_id: String,
    expected_hash: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GraphMergeInput {
    scope_id: String,
    target_id: String,
    expected_hash: String,
    confirmation: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GraphMergeUndoInput {
    scope_id: String,
    expected_hash: String,
    confirmation: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmbeddingActivateInput {
    model_key: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourcePolicyQuery {
    resource_override: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MaintenanceJobActionInput {
    scope_id: String,
    resource_override: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MemoryQuery {
    scope_id: String,
    query: Option<String>,
    state: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CorrectionInput {
    scope_id: String,
    expected_revision: i64,
    title: String,
    content: String,
    source_ref: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchiveInput {
    scope_id: String,
    expected_revision: i64,
    reason: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoutePreviewInput {
    scope_id: String,
    task: String,
    task_type: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewMemoryInput {
    scope_id: String,
    kind: String,
    title: String,
    content: String,
    source_ref: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteQuery {
    scope_id: String,
    query: Option<String>,
    property_key: Option<String>,
    property_value: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteGraphQuery {
    scope_id: String,
    center: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteInput {
    scope_id: String,
    expected_revision: Option<i64>,
    title: String,
    body: String,
    tags: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteStateInput {
    scope_id: String,
    expected_revision: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteRecoveryQuery { scope_id: String, note_id: String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteTitleQuery { scope_id: String, title: String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteRecoveryInput { scope_id: String, note_id: String, base_revision: Option<i64>, title: String, body: String, tags: Vec<String> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteRecoveryClearInput { scope_id: String, note_id: String, expected_body: Option<String>, expected_title: Option<String>, expected_tags: Option<Vec<String>> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InboxInput { scope_id: String, title: String, body: String, source_ref: String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InboxActionInput { scope_id: String, kind: Option<String> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkUpdateInput { scope_id: String, expected_revision: i64, title: String, body: String, status: String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskFromDecisionInput { scope_id: String, title: String, body: String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContextInput { scope_id: String, title: String, items: Vec<storage::ContextSelection>, expected_hash: Option<String> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContextRevokeInput { scope_id: String, expected_revision: i64 }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VaultAttachInput {
    scope_id: String,
    path: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VaultResolveInput {
    scope_id: String,
    note_id: String,
    action: String,
    expected_revision: i64,
    expected_disk_sha: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VaultScanInput { scope_id: String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VaultMediaQuery { scope_id: String, note_id: String, path: String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VaultUploadQuery { scope_id: String, note_id: String, filename: String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectInput {
    path: String,
    name: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentInput {
    scope_id: String,
    name: String,
    skills: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentSkillsInput {
    enabled: bool,
}

pub fn router(paths: DataPaths) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/assets/dashboard/style.css", get(dashboard_css))
        .route("/assets/dashboard/brand-mark.svg", get(dashboard_brand_mark))
        .route("/assets/dashboard/js/core.js", get(dashboard_core_js))
        .route(
            "/assets/dashboard/js/knowledge.js",
            get(dashboard_knowledge_js),
        )
        .route("/assets/dashboard/js/notes.js", get(dashboard_notes_js))
        .route("/assets/dashboard/js/notes-workflow.js", get(dashboard_notes_workflow_js))
        .route("/assets/dashboard/js/project-workflow.js", get(dashboard_project_workflow_js))
        .route("/assets/dashboard/js/markdown.js", get(dashboard_markdown_js))
        .route("/assets/dashboard/js/preview-plugins.js", get(dashboard_preview_plugins_js))
        .route("/assets/dashboard/vendor/katex/katex.min.js", get(dashboard_katex_js))
        .route("/assets/dashboard/vendor/katex/katex.min.css", get(dashboard_katex_css))
        .route("/assets/dashboard/vendor/katex/fonts/{font}", get(dashboard_katex_font))
        .route(
            "/assets/dashboard/js/agents-chat.js",
            get(dashboard_agents_chat_js),
        )
        .route("/assets/dashboard/js/reviews.js", get(dashboard_reviews_js))
        .route("/assets/dashboard/js/skills.js", get(dashboard_skills_js))
        .route(
            "/assets/dashboard/js/maintenance.js",
            get(dashboard_maintenance_js),
        )
        .route(
            "/assets/dashboard/js/bootstrap.js",
            get(dashboard_bootstrap_js),
        )
        .route("/health", get(health))
        .route("/api/v1/session", get(session))
        .route("/api/v1/projects", get(projects).post(register_project))
        .route("/api/v1/stats", get(stats))
        .route("/api/v1/audit", get(audit_events))
        .route("/api/v1/graph", get(graph))
        .route("/api/v1/conflicts", get(conflicts))
        .route("/api/v1/compactions", get(compactions))
        .route(
            "/api/v1/compactions/{plan_id}/commit",
            axum::routing::post(apply_compaction),
        )
        .route(
            "/api/v1/compactions/{plan_id}/reject",
            axum::routing::post(reject_compaction),
        )
        .route(
            "/api/v1/compactions/operations/{operation_id}/undo",
            axum::routing::post(undo_compaction),
        )
        .route("/api/v1/models", get(embedding_models))
        .route(
            "/api/v1/models/activate",
            axum::routing::post(activate_embedding_model),
        )
        .route(
            "/api/v1/models/deactivate",
            axum::routing::post(deactivate_embedding_model),
        )
        .route("/api/v1/maintenance/retention", get(retention_plans))
        .route("/api/v1/maintenance/merges", get(merge_candidates))
        .route(
            "/api/v1/maintenance/similarity-candidates",
            get(similarity_candidates),
        )
        .route(
            "/api/v1/maintenance/semantic-reviews",
            get(semantic_reviews).post(open_semantic_review),
        )
        .route(
            "/api/v1/maintenance/semantic-reviews/{review_id}/resolve",
            axum::routing::post(resolve_semantic_review),
        )
        .route(
            "/api/v1/maintenance/jobs",
            get(maintenance_jobs).post(create_maintenance_job),
        )
        .route("/api/v1/maintenance/jobs/limits", get(maintenance_limits))
        .route(
            "/api/v1/maintenance/jobs/resource-policy",
            get(maintenance_resource_policy),
        )
        .route(
            "/api/v1/maintenance/jobs/{job_id}/run",
            axum::routing::post(run_maintenance_job),
        )
        .route(
            "/api/v1/maintenance/jobs/{job_id}/cancel",
            axum::routing::post(cancel_maintenance_job),
        )
        .route(
            "/api/v1/maintenance/merges/{source_id}/apply",
            axum::routing::post(merge_exact_duplicate),
        )
        .route("/api/v1/maintenance/merge-undos", get(merge_undos))
        .route(
            "/api/v1/maintenance/merge-undos/{merge_id}/apply",
            axum::routing::post(undo_graph_merge),
        )
        .route(
            "/api/v1/maintenance/purge/preview",
            axum::routing::post(scope_purge_preview),
        )
        .route(
            "/api/v1/maintenance/purge/apply",
            axum::routing::post(purge_scope),
        )
        .route(
            "/api/v1/maintenance/retention/preview",
            axum::routing::post(retention_preview),
        )
        .route(
            "/api/v1/maintenance/retention/{plan_id}/apply",
            axum::routing::post(apply_retention),
        )
        .route("/api/v1/skills", get(skills))
        .route("/api/v1/skills/evaluation", get(skill_evaluation))
        .route(
            "/api/v1/skills/exceptions",
            axum::routing::post(create_skill_exception),
        )
        .route(
            "/api/v1/skills/exceptions/{link_id}/retract",
            axum::routing::post(retract_skill_exception),
        )
        .route(
            "/api/v1/skills/activate",
            axum::routing::post(activate_skills),
        )
        .route(
            "/api/v1/skills/imports",
            get(skill_imports).post(stage_skill_import),
        )
        .route(
            "/api/v1/skills/imports/preview",
            axum::routing::post(preview_skill_import),
        )
        .route(
            "/api/v1/skills/imports/{import_id}",
            get(skill_import_detail),
        )
        .route(
            "/api/v1/skills/imports/{import_id}/diff",
            get(skill_import_diff),
        )
        .route(
            "/api/v1/skills/imports/{import_id}/review",
            axum::routing::post(review_skill_import),
        )
        .route(
            "/api/v1/skills/imports/{import_id}/manifest",
            axum::routing::put(revise_skill_import),
        )
        .route(
            "/api/v1/skills/imports/{import_id}/activate",
            axum::routing::post(activate_skill_import),
        )
        .route(
            "/api/v1/skills/imports/{import_id}/rollback",
            axum::routing::post(rollback_skill_import),
        )
        .route(
            "/api/v1/skills/imports/{import_id}/revoke",
            axum::routing::post(revoke_skill_import),
        )
        .route(
            "/api/v1/conflicts/{conflict_id}/resolve",
            axum::routing::post(resolve_conflict),
        )
        .route(
            "/api/v1/nodes/{node_id}/pin",
            axum::routing::post(pin).delete(unpin),
        )
        .route("/api/v1/nodes/{node_id}", get(node))
        .route(
            "/api/v1/nodes/{node_id}/correct",
            axum::routing::post(correct_memory),
        )
        .route(
            "/api/v1/nodes/{node_id}/archive",
            axum::routing::post(archive_memory),
        )
        .route(
            "/api/v1/nodes/{node_id}/restore",
            axum::routing::post(restore_memory),
        )
        .route("/api/v1/memories", get(memories).post(create_memory))
        .route("/api/v1/workspace/notes", get(workspace_notes).post(create_workspace_note))
        .route("/api/v1/workflow/inbox", get(workflow_inbox).post(workflow_capture))
        .route("/api/v1/workflow/inbox/{id}/promote", axum::routing::post(workflow_promote))
        .route("/api/v1/workflow/inbox/{id}/dismiss", axum::routing::post(workflow_dismiss))
        .route("/api/v1/workflow/items", get(workflow_items))
        .route("/api/v1/workflow/items/{id}", axum::routing::post(workflow_update_item))
        .route("/api/v1/workflow/items/{id}/task", axum::routing::post(workflow_task_from_decision))
        .route("/api/v1/workflow/context", get(workflow_context).post(workflow_publish_context))
        .route("/api/v1/workflow/context/preview", axum::routing::post(workflow_preview_context))
        .route("/api/v1/workflow/context/candidates", get(workflow_context_candidates))
        .route("/api/v1/workflow/context/revoke", axum::routing::post(workflow_revoke_context))
        .route("/api/v1/workspace/notes/templates", get(workspace_templates))
        .route("/api/v1/workspace/notes/by-title", get(workspace_by_title))
        .route("/api/v1/workspace/notes/recovery", get(workspace_recovery).post(save_workspace_recovery))
        .route("/api/v1/workspace/notes/recovery/clear", axum::routing::post(clear_workspace_recovery))
        .route("/api/v1/workspace/notes/suggest", get(workspace_suggest))
        .route("/api/v1/workspace/graph", get(workspace_graph))
        .route("/api/v1/workspace/vault", get(workspace_vault).post(attach_workspace_vault).delete(detach_workspace_vault))
        .route("/api/v1/workspace/vault/resolve", axum::routing::post(resolve_workspace_vault))
        .route("/api/v1/workspace/vault/scan", axum::routing::post(scan_workspace_vault))
        .route("/api/v1/workspace/vault/media", get(workspace_vault_media))
        .route("/api/v1/workspace/vault/upload", axum::routing::post(workspace_vault_upload))
        .route("/api/v1/workspace/notes/{note_id}", get(workspace_note).post(save_workspace_note))
        .route("/api/v1/workspace/notes/{note_id}/publish", axum::routing::post(publish_workspace_note))
        .route("/api/v1/workspace/notes/{note_id}/unpublish", axum::routing::post(unpublish_workspace_note))
        .route("/api/v1/workspace/notes/{note_id}/archive", axum::routing::post(archive_workspace_note))
        .route("/api/v1/workspace/notes/{note_id}/restore", axum::routing::post(restore_workspace_note))
        .route("/api/v1/memory-stats", get(scope_memory_stats))
        .route("/api/v1/drafts", get(drafts))
        .route("/api/v1/agents", get(agents).post(create_agent))
        .route(
            "/api/v1/agents/{agent_id}/skills",
            axum::routing::post(set_agent_skills),
        )
        .route(
            "/api/v1/agents/{agent_id}/revoke",
            axum::routing::post(revoke_agent),
        )
        .route("/api/v1/backups", get(backups).post(create_backup))
        .route("/api/v1/chat", axum::routing::post(chat_message))
        .route("/api/v1/chat/providers", get(chat_providers))
        .route("/api/v1/chat/threads", get(chat_threads))
        .route(
            "/api/v1/chat/threads/{thread_id}",
            get(chat_thread).delete(delete_chat_thread),
        )
        .route(
            "/api/v1/chat/providers/{provider}/login",
            axum::routing::post(chat_login),
        )
        .route(
            "/api/v1/skills/route-preview",
            axum::routing::post(route_preview),
        )
        .route(
            "/api/v1/nodes/{node_id}/review",
            axum::routing::post(review),
        )
        .layer(DefaultBodyLimit::max(262_144))
        .with_state(StateData {
            paths,
            sessions: Arc::new(Mutex::new(Sessions::default())),
            chat_busy: Arc::new(AtomicBool::new(false)),
            login_busy: Arc::new(AtomicBool::new(false)),
        })
}

fn browser_ok(h: &HeaderMap) -> bool {
    h.get(header::HOST).and_then(|v| v.to_str().ok()) == Some(HOST)
        && h.get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .is_none_or(|v| v == ORIGIN)
        && h.get("sec-fetch-site")
            .and_then(|v| v.to_str().ok())
            .is_none_or(|v| v != "cross-site")
}
async fn index(h: HeaderMap) -> Response {
    if !browser_ok(&h) {
        return err(StatusCode::FORBIDDEN, "FORBIDDEN", "request not allowed");
    }
    ([
        (header::CONTENT_TYPE,"text/html; charset=utf-8"),
        (header::CACHE_CONTROL,"no-store"),
        (header::X_CONTENT_TYPE_OPTIONS,"nosniff"),
        (header::CONTENT_SECURITY_POLICY,"default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"),
    ], DASHBOARD_HTML).into_response()
}
fn dashboard_asset(h: HeaderMap, content_type: &'static str, body: &'static str) -> Response {
    if !browser_ok(&h) {
        return err(StatusCode::FORBIDDEN, "FORBIDDEN", "request not allowed");
    }
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'",
            ),
        ],
        body,
    )
        .into_response()
}
async fn dashboard_css(h: HeaderMap) -> Response {
    dashboard_asset(
        h,
        "text/css; charset=utf-8",
        include_str!("../../assets/dashboard/style.css"),
    )
}
async fn dashboard_brand_mark(h: HeaderMap) -> Response {
    dashboard_asset(
        h,
        "image/svg+xml; charset=utf-8",
        include_str!("../../assets/dashboard/brand-mark.svg"),
    )
}
async fn dashboard_core_js(h: HeaderMap) -> Response {
    dashboard_asset(
        h,
        "text/javascript; charset=utf-8",
        include_str!("../../assets/dashboard/js/core.js"),
    )
}
async fn dashboard_knowledge_js(h: HeaderMap) -> Response {
    dashboard_asset(
        h,
        "text/javascript; charset=utf-8",
        include_str!("../../assets/dashboard/js/knowledge.js"),
    )
}
async fn dashboard_notes_js(h: HeaderMap) -> Response {
    dashboard_asset(h, "text/javascript; charset=utf-8", include_str!("../../assets/dashboard/js/notes.js"))
}
async fn dashboard_notes_workflow_js(h: HeaderMap) -> Response {
    dashboard_asset(h, "text/javascript; charset=utf-8", include_str!("../../assets/dashboard/js/notes-workflow.js"))
}
async fn dashboard_project_workflow_js(h: HeaderMap) -> Response {
    dashboard_asset(h, "text/javascript; charset=utf-8", include_str!("../../assets/dashboard/js/project-workflow.js"))
}
async fn dashboard_markdown_js(h: HeaderMap) -> Response {
    dashboard_asset(h, "text/javascript; charset=utf-8", include_str!("../../assets/dashboard/js/markdown.js"))
}
async fn dashboard_preview_plugins_js(h: HeaderMap) -> Response {
    dashboard_asset(h, "text/javascript; charset=utf-8", include_str!("../../assets/dashboard/js/preview-plugins.js"))
}
async fn dashboard_katex_js(h: HeaderMap) -> Response {
    dashboard_asset(h, "text/javascript; charset=utf-8", include_str!("../../assets/dashboard/vendor/katex/katex.min.js"))
}
async fn dashboard_katex_css(h: HeaderMap) -> Response {
    dashboard_asset(h, "text/css; charset=utf-8", include_str!("../../assets/dashboard/vendor/katex/katex.min.css"))
}
async fn dashboard_katex_font(h: HeaderMap, Path(font): Path<String>) -> Response {
    if !browser_ok(&h) { return err(StatusCode::FORBIDDEN, "FORBIDDEN", "request not allowed"); }
    let bytes: &'static [u8] = match font.as_str() {
        "KaTeX_AMS-Regular.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_AMS-Regular.woff2"),
        "KaTeX_Caligraphic-Bold.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Caligraphic-Bold.woff2"),
        "KaTeX_Caligraphic-Regular.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Caligraphic-Regular.woff2"),
        "KaTeX_Fraktur-Bold.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Fraktur-Bold.woff2"),
        "KaTeX_Fraktur-Regular.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Fraktur-Regular.woff2"),
        "KaTeX_Main-Bold.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Main-Bold.woff2"),
        "KaTeX_Main-BoldItalic.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Main-BoldItalic.woff2"),
        "KaTeX_Main-Italic.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Main-Italic.woff2"),
        "KaTeX_Main-Regular.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Main-Regular.woff2"),
        "KaTeX_Math-BoldItalic.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Math-BoldItalic.woff2"),
        "KaTeX_Math-Italic.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Math-Italic.woff2"),
        "KaTeX_SansSerif-Bold.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_SansSerif-Bold.woff2"),
        "KaTeX_SansSerif-Italic.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_SansSerif-Italic.woff2"),
        "KaTeX_SansSerif-Regular.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_SansSerif-Regular.woff2"),
        "KaTeX_Script-Regular.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Script-Regular.woff2"),
        "KaTeX_Size1-Regular.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Size1-Regular.woff2"),
        "KaTeX_Size2-Regular.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Size2-Regular.woff2"),
        "KaTeX_Size3-Regular.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Size3-Regular.woff2"),
        "KaTeX_Size4-Regular.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Size4-Regular.woff2"),
        "KaTeX_Typewriter-Regular.woff2" => include_bytes!("../../assets/dashboard/vendor/katex/fonts/KaTeX_Typewriter-Regular.woff2"),
        _ => return err(StatusCode::NOT_FOUND, "NOT_FOUND", "font not found"),
    };
    ([(header::CONTENT_TYPE, "font/woff2"), (header::CACHE_CONTROL, "private, max-age=3600"),
      (header::X_CONTENT_TYPE_OPTIONS, "nosniff")], axum::body::Body::from(axum::body::Bytes::from_static(bytes))).into_response()
}
async fn dashboard_agents_chat_js(h: HeaderMap) -> Response {
    dashboard_asset(
        h,
        "text/javascript; charset=utf-8",
        include_str!("../../assets/dashboard/js/agents-chat.js"),
    )
}
async fn dashboard_reviews_js(h: HeaderMap) -> Response {
    dashboard_asset(
        h,
        "text/javascript; charset=utf-8",
        include_str!("../../assets/dashboard/js/reviews.js"),
    )
}
async fn dashboard_skills_js(h: HeaderMap) -> Response {
    dashboard_asset(
        h,
        "text/javascript; charset=utf-8",
        include_str!("../../assets/dashboard/js/skills.js"),
    )
}
async fn dashboard_maintenance_js(h: HeaderMap) -> Response {
    dashboard_asset(
        h,
        "text/javascript; charset=utf-8",
        include_str!("../../assets/dashboard/js/maintenance.js"),
    )
}
async fn dashboard_bootstrap_js(h: HeaderMap) -> Response {
    dashboard_asset(
        h,
        "text/javascript; charset=utf-8",
        include_str!("../../assets/dashboard/js/bootstrap.js"),
    )
}
async fn health(h: HeaderMap) -> Response {
    if !browser_ok(&h) {
        return err(StatusCode::FORBIDDEN, "FORBIDDEN", "request not allowed");
    }
    Json(json!({"status":"ok"})).into_response()
}
fn hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn ct(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0_u8, |x, (a, b)| x | (a ^ b)) == 0
}
fn cookie(h: &HeaderMap) -> Option<&str> {
    h.get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find_map(|(k, v)| (k == "lke_owner").then_some(v))
}
fn auth(s: &StateData, h: &HeaderMap, csrf: bool) -> Result<String, StatusCode> {
    if !browser_ok(h) {
        return Err(StatusCode::FORBIDDEN);
    }
    let raw = cookie(h).ok_or(StatusCode::UNAUTHORIZED)?;
    if raw.len() != 64 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let key = hash(raw);
    let now = Instant::now();
    let mut sessions = s
        .sessions
        .lock()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    sessions.values.retain(|_, v| now < v.expires);
    let session = sessions
        .values
        .get_mut(&key)
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if csrf {
        let supplied = h
            .get("x-lke-csrf")
            .and_then(|v| v.to_str().ok())
            .ok_or(StatusCode::FORBIDDEN)?;
        if !ct(session.csrf_hash.as_bytes(), hash(supplied).as_bytes()) {
            return Err(StatusCode::FORBIDDEN);
        }
    }
    session.expires = now + SESSION_TTL;
    Ok(key)
}
fn random_hex() -> Result<String, ()> {
    let mut b = [0_u8; 32];
    getrandom::getrandom(&mut b).map_err(|_| ())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}
async fn session(State(s): State<StateData>, h: HeaderMap) -> Response {
    if !browser_ok(&h) {
        return err(StatusCode::FORBIDDEN, "FORBIDDEN", "request not allowed");
    }
    match auth(&s, &h, false) {
        Ok(key) => {
            let sessions = match s.sessions.lock() {
                Ok(v) => v,
                Err(_) => return err500(),
            };
            if let Some(existing) = sessions.values.get(&key) {
                return session_data_response(&existing.csrf);
            }
        }
        Err(StatusCode::UNAUTHORIZED) => {}
        Err(status) => return status_error(status),
    }
    create_session(&s)
}

fn create_session(s: &StateData) -> Response {
    let token = match random_hex() {
        Ok(v) => v,
        Err(()) => return err500(),
    };
    let csrf = match random_hex() {
        Ok(v) => v,
        Err(()) => return err500(),
    };
    let key = hash(&token);
    let now = Instant::now();
    let mut sessions = match s.sessions.lock() {
        Ok(v) => v,
        Err(_) => return err500(),
    };
    sessions.values.retain(|_, v| now < v.expires);
    if sessions.values.len() >= 128
        && let Some(old) = sessions
            .values
            .iter()
            .min_by_key(|(_, v)| v.expires)
            .map(|(k, _)| k.clone())
    {
        sessions.values.remove(&old);
    }
    sessions.values.insert(
        key,
        OwnerSession {
            csrf_hash: hash(&csrf),
            csrf: csrf.clone(),
            expires: now + SESSION_TTL,
        },
    );
    drop(sessions);
    session_response(&token, &csrf)
}

fn session_response(token: &str, csrf: &str) -> Response {
    let mut r = session_data_response(csrf);
    let cookie = match HeaderValue::from_str(&format!(
        "lke_owner={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}",
        SESSION_TTL.as_secs()
    )) {
        Ok(v) => v,
        Err(_) => return err500(),
    };
    r.headers_mut().insert(header::SET_COOKIE, cookie);
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}
fn session_data_response(csrf: &str) -> Response {
    let mut response = Json(json!({
        "data": {
            "authenticated": true,
            "csrf_token": csrf,
            "expires_in_seconds": SESSION_TTL.as_secs()
        }
    }))
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
async fn projects(State(s): State<StateData>, h: HeaderMap) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    match storage::project_list(&s.paths){Ok(v)=>Json(json!({"data":v.into_iter().map(|p|json!({"project_id":p.id,"scope_id":p.scope,"name":p.name})).collect::<Vec<Value>>()})).into_response(),Err(e)=>store_error(e)}
}
async fn stats(State(s): State<StateData>, h: HeaderMap) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    match storage::dashboard_stats(&s.paths) {
        Ok(v) => Json(json!({"data":v})).into_response(),
        Err(e) => store_error(e),
    }
}
async fn audit_events(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<AuditQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    match storage::dashboard_audit_events(&s.paths, q.scope_id.as_deref(), q.limit.unwrap_or(50)) {
        Ok(events) => Json(json!({"data":events})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn graph(State(s): State<StateData>, h: HeaderMap, Query(q): Query<ScopeQuery>) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    match storage::dashboard_graph_page(
        &s.paths,
        &q.scope_id,
        q.offset.unwrap_or(0),
        q.limit.unwrap_or(50),
    ) {
        Ok(v) => Json(json!({"data":v})).into_response(),
        Err(e) => store_error(e),
    }
}
async fn node(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<ScopeQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    let n = match storage::get(&s.paths, &q.scope_id, &id) {
        Ok(v) => v,
        Err(e) => return store_error(e),
    };
    let d = match storage::memory_details(&s.paths, &q.scope_id, &n.id, n.revision) {
        Ok(v) => v,
        Err(e) => return store_error(e),
    };
    let history=match storage::node_revisions(&s.paths,&q.scope_id,&n.id,5){Ok(v)=>v.into_iter().map(|r|json!({"revision":r.revision,"title":r.title,"content":r.content,"status":r.status,"verification":r.verification,"created_at":r.created_at,"sources":r.sources.into_iter().take(3).map(|s|s.chars().take(200).collect::<String>()).collect::<Vec<_>>()})).collect::<Vec<Value>>(),Err(e)=>return store_error(e)};
    let pinned = match storage::is_pinned(&s.paths, &q.scope_id, &n.id) {
        Ok(value) => value,
        Err(error) => return store_error(error),
    };
    let relations = match storage::owner_node_relations(&s.paths, &q.scope_id, &n.id, 20) {
        Ok(value) => value,
        Err(error) => return store_error(error),
    };
    let sources = d
        .sources
        .into_iter()
        .take(5)
        .map(|v| v.chars().take(200).collect::<String>())
        .collect::<Vec<_>>();
    Json(json!({"data":{"node":n,"kind":d.node_type,"verification":d.verification,"sources":sources,"revisions":history,"pinned":pinned,"relations":relations}})).into_response()
}
async fn compactions(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<CompactionQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    let limit = q.limit.unwrap_or(20);
    let plans = match storage::list_compaction_plans(&s.paths, &q.scope_id, limit) {
        Ok(values) => values,
        Err(error) => return store_error(error),
    };
    let operations = match storage::list_compaction_operations(&s.paths, &q.scope_id, limit) {
        Ok(values) => values,
        Err(error) => return store_error(error),
    };
    Json(json!({"data":{"plans":plans,"operations":operations}})).into_response()
}
async fn apply_compaction(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<CompactionDecisionInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::apply_compaction_after_dashboard_auth(
        &s.paths,
        &input.scope_id,
        &id,
        &input.expected_hash,
    ) {
        Ok(operation) => Json(json!({"data":{"operation":operation}})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn reject_compaction(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<CompactionDecisionInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::reject_compaction_after_dashboard_auth(
        &s.paths,
        &input.scope_id,
        &id,
        &input.expected_hash,
    ) {
        Ok(()) => Json(json!({"data":{"plan_id":id,"state":"rejected"}})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn undo_compaction(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<CompactionQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::undo_compaction_after_dashboard_auth(&s.paths, &q.scope_id, &id) {
        Ok(node) => Json(json!({"data":{"node":node,"undone":true}})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn skills(State(s): State<StateData>, h: HeaderMap, Query(q): Query<SkillQuery>) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    match storage::master_skill_inventory_page(
        &s.paths,
        q.offset.unwrap_or(0),
        q.limit.unwrap_or(50),
        q.query.as_deref(),
    ) {
        Ok(inventory) => Json(json!({"data":inventory})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn skill_evaluation(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<CompactionQuery>,
) -> Response {
    if let Err(error) = auth(&s, &h, false) {
        return status_error(error);
    }
    match storage::project_skill_evaluation(&s.paths, &q.scope_id, q.limit.unwrap_or(50)) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn create_skill_exception(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<SkillExceptionInput>,
) -> Response {
    if let Err(error) = auth(&s, &h, true) {
        return status_error(error);
    }
    match storage::create_project_skill_exception_after_dashboard_auth(
        &s.paths,
        &input.scope_id,
        &input.skill_id,
        &input.version,
        &input.evidence_ref,
        &input.reason,
    ) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn retract_skill_exception(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(link_id): Path<String>,
    Json(input): Json<SkillExceptionRetractInput>,
) -> Response {
    if let Err(error) = auth(&s, &h, true) {
        return status_error(error);
    }
    match storage::retract_project_skill_exception_after_dashboard_auth(
        &s.paths,
        &input.scope_id,
        &link_id,
    ) {
        Ok(retracted) => Json(json!({"data":{"id":link_id,"retracted":retracted}})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn activate_skills(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<SkillActivationInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::approve_bundled_skills_after_dashboard_auth(
        &s.paths,
        &input.expected_manifest_sha256,
    ) {
        Ok(inventory) => Json(json!({"data":inventory})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn skill_imports(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<SkillImportQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    match storage::list_master_imports(&s.paths, q.limit.unwrap_or(20)) {
        Ok(imports) => Json(json!({"data":imports})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn skill_import_detail(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(import_id): Path<String>,
) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    match storage::get_master_import_after_dashboard_auth(&s.paths, &import_id) {
        Ok(import) => Json(json!({"data":import})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn skill_import_diff(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(import_id): Path<String>,
) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    match storage::master_import_diff_after_dashboard_auth(&s.paths, &import_id) {
        Ok(diff) => Json(json!({"data":diff})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn preview_skill_import(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<storage::MasterImportInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::preview_master_import(&s.paths, &input) {
        Ok(preview) => Json(json!({"data":preview})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn stage_skill_import(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<storage::MasterImportInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::stage_master_import_after_dashboard_auth(&s.paths, &input) {
        Ok(import) => Json(json!({"data":import})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn revise_skill_import(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(import_id): Path<String>,
    Json(input): Json<SkillImportRevisionInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::revise_master_import_after_dashboard_auth(
        &s.paths,
        &import_id,
        &input.expected_manifest_sha256,
        &input.manifest,
    ) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn review_skill_import(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(import_id): Path<String>,
    Json(input): Json<SkillImportReviewInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::review_master_import_after_dashboard_auth(
        &s.paths,
        &import_id,
        &input.expected_manifest_sha256,
        &input.decision,
        input.license_reviewed,
        input.notes.as_deref(),
    ) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn activate_skill_import(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(import_id): Path<String>,
    Json(input): Json<SkillImportLifecycleInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::activate_master_import_after_dashboard_auth(
        &s.paths,
        &import_id,
        &input.expected_manifest_sha256,
    ) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn revoke_skill_import(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(import_id): Path<String>,
    Json(input): Json<SkillImportLifecycleInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::revoke_master_import_after_dashboard_auth(
        &s.paths,
        &import_id,
        &input.expected_manifest_sha256,
    ) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn rollback_skill_import(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(import_id): Path<String>,
    Json(input): Json<SkillImportLifecycleInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::rollback_master_import_after_dashboard_auth(
        &s.paths,
        &import_id,
        &input.expected_manifest_sha256,
    ) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn scope_purge_preview(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<ScopePurgePreviewInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::scope_purge_preview(&s.paths, &input.scope_id) {
        Ok(plan) => Json(json!({"data":plan})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn purge_scope(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<ScopePurgeApplyInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::purge_scope_after_dashboard_auth(
        &s.paths,
        &input.scope_id,
        &input.expected_hash,
        &input.confirmation,
    ) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn merge_candidates(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<CompactionQuery>,
) -> Response {
    if let Err(error) = auth(&s, &h, false) {
        return status_error(error);
    }
    match storage::exact_duplicate_merge_candidates(&s.paths, &q.scope_id, q.limit.unwrap_or(20)) {
        Ok(candidates) => Json(json!({"data":{"candidates":candidates}})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn merge_exact_duplicate(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(source_id): Path<String>,
    Json(input): Json<GraphMergeInput>,
) -> Response {
    if let Err(error) = auth(&s, &h, true) {
        return status_error(error);
    }
    match storage::merge_exact_duplicate_after_dashboard_auth(
        &s.paths,
        &input.scope_id,
        &source_id,
        &input.target_id,
        &input.expected_hash,
        &input.confirmation,
    ) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn similarity_candidates(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<CompactionQuery>,
) -> Response {
    if let Err(error) = auth(&s, &h, false) {
        return status_error(error);
    }
    match storage::text_similarity_candidates(&s.paths, &q.scope_id, q.limit.unwrap_or(20)) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn semantic_reviews(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<CompactionQuery>,
) -> Response {
    if let Err(error) = auth(&s, &h, false) {
        return status_error(error);
    }
    match storage::list_semantic_reviews(&s.paths, &q.scope_id, q.limit.unwrap_or(20)) {
        Ok(reviews) => Json(json!({"data":{"reviews":reviews,"auto_merge":false}})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn open_semantic_review(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<storage::SemanticReviewOpenRequest>,
) -> Response {
    if let Err(error) = auth(&s, &h, true) {
        return status_error(error);
    }
    match storage::open_semantic_review_after_dashboard_auth(&s.paths, input) {
        Ok(review) => Json(json!({"data":review})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn resolve_semantic_review(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(review_id): Path<String>,
    Json(input): Json<storage::SemanticReviewResolveRequest>,
) -> Response {
    if let Err(error) = auth(&s, &h, true) {
        return status_error(error);
    }
    match storage::resolve_semantic_review_after_dashboard_auth(&s.paths, &review_id, input) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn maintenance_limits(State(s): State<StateData>, h: HeaderMap) -> Response {
    if let Err(error) = auth(&s, &h, false) {
        return status_error(error);
    }
    let _ = s;
    Json(json!({"data":storage::inventory_maintenance_limits()})).into_response()
}
async fn maintenance_resource_policy(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<ResourcePolicyQuery>,
) -> Response {
    if let Err(error) = auth(&s, &h, false) {
        return status_error(error);
    }
    match storage::probe_resource_policy(&s.paths, q.resource_override.unwrap_or(false)) {
        Ok(policy) => Json(json!({"data":policy})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn maintenance_jobs(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<CompactionQuery>,
) -> Response {
    if let Err(error) = auth(&s, &h, false) {
        return status_error(error);
    }
    match storage::list_maintenance_jobs(&s.paths, &q.scope_id, q.limit.unwrap_or(20)) {
        Ok(jobs) => Json(json!({"data":{"jobs":jobs}})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn create_maintenance_job(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<storage::MaintenanceJobCreateRequest>,
) -> Response {
    if let Err(error) = auth(&s, &h, true) {
        return status_error(error);
    }
    match storage::create_maintenance_job_after_dashboard_auth(&s.paths, input) {
        Ok(job) => Json(json!({"data":job})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn run_maintenance_job(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(job_id): Path<String>,
    Json(input): Json<MaintenanceJobActionInput>,
) -> Response {
    if let Err(error) = auth(&s, &h, true) {
        return status_error(error);
    }
    match storage::run_maintenance_job_after_dashboard_auth(
        &s.paths,
        &input.scope_id,
        &job_id,
        input.resource_override.unwrap_or(false),
    ) {
        Ok(job) => Json(json!({"data":job})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn cancel_maintenance_job(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(job_id): Path<String>,
    Json(input): Json<MaintenanceJobActionInput>,
) -> Response {
    if let Err(error) = auth(&s, &h, true) {
        return status_error(error);
    }
    match storage::cancel_maintenance_job_after_dashboard_auth(&s.paths, &input.scope_id, &job_id) {
        Ok(job) => Json(json!({"data":job})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn embedding_models(State(s): State<StateData>, h: HeaderMap) -> Response {
    if let Err(error) = auth(&s, &h, false) {
        return status_error(error);
    }
    match storage::embedding_model_status(&s.paths) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn activate_embedding_model(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<EmbeddingActivateInput>,
) -> Response {
    if let Err(error) = auth(&s, &h, true) {
        return status_error(error);
    }
    match storage::embedding_model_activate(&s.paths, &input.model_key) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn deactivate_embedding_model(State(s): State<StateData>, h: HeaderMap) -> Response {
    if let Err(error) = auth(&s, &h, true) {
        return status_error(error);
    }
    match storage::embedding_model_deactivate(&s.paths) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn merge_undos(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<CompactionQuery>,
) -> Response {
    if let Err(error) = auth(&s, &h, false) {
        return status_error(error);
    }
    match storage::list_graph_merge_undos(&s.paths, &q.scope_id, q.limit.unwrap_or(20)) {
        Ok(undos) => Json(json!({"data":{"undos":undos}})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn undo_graph_merge(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(merge_id): Path<String>,
    Json(input): Json<GraphMergeUndoInput>,
) -> Response {
    if let Err(error) = auth(&s, &h, true) {
        return status_error(error);
    }
    match storage::undo_exact_duplicate_merge_after_dashboard_auth(
        &s.paths,
        &input.scope_id,
        &merge_id,
        &input.expected_hash,
        &input.confirmation,
    ) {
        Ok(result) => Json(json!({"data":result})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn retention_plans(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<CompactionQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    let limit = q.limit.unwrap_or(10);
    match storage::list_retention_plans(&s.paths, &q.scope_id, limit) {
        Ok(plans) => Json(json!({"data":{"plans":plans}})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn retention_preview(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<RetentionPreviewInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::propose_retention_plan_after_dashboard_auth(
        &s.paths,
        &input.scope_id,
        input.older_than_days,
        input.keep_revisions,
    ) {
        Ok(plan) => Json(json!({"data":{"plan":plan}})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn apply_retention(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<RetentionApplyInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::apply_retention_plan_after_dashboard_auth(
        &s.paths,
        &input.scope_id,
        &id,
        &input.expected_hash,
    ) {
        Ok(result) => Json(json!({"data":{"result":result}})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn pin(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<PinInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::pin_node_after_dashboard_auth(
        &s.paths,
        &input.scope_id,
        &id,
        input.reason.as_deref().unwrap_or(""),
    ) {
        Ok(()) => Json(json!({"data":{"pinned":true,"node_id":id}})).into_response(),
        Err(error) => store_error(error),
    }
}
async fn unpin(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<ScopeQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    match storage::unpin_node_after_dashboard_auth(&s.paths, &q.scope_id, &id) {
        Ok(removed) => {
            Json(json!({"data":{"pinned":false,"removed":removed,"node_id":id}})).into_response()
        }
        Err(error) => store_error(error),
    }
}
async fn conflicts(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<ConflictQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    match storage::list_conflicts(&s.paths, &q.scope_id, q.limit.unwrap_or(20)) {
        Ok(items) => Json(json!({"data":items})).into_response(),
        Err(e) => store_error(e),
    }
}
async fn resolve_conflict(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<ConflictQuery>,
    Json(input): Json<ConflictResolutionInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    if q.scope_id != input.scope_id {
        return err(
            StatusCode::BAD_REQUEST,
            "INVALID_ARGUMENT",
            "scope mismatch",
        );
    }
    match storage::resolve_conflict_after_dashboard_auth(
        &s.paths,
        &q.scope_id,
        &id,
        input.expected_revision,
        &input.decision,
    ) {
        Ok(node) => Json(json!({"data":{"node":node}})).into_response(),
        Err(e) => store_error(e),
    }
}

async fn review(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<ScopeQuery>,
    Json(input): Json<Review>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    if q.scope_id != input.scope_id {
        return err(
            StatusCode::BAD_REQUEST,
            "INVALID_ARGUMENT",
            "scope mismatch",
        );
    }
    match storage::review_after_dashboard_auth(&s.paths, &q.scope_id, &id, input.expected_revision)
    {
        Ok(v) => Json(json!({"data":{"node":v}})).into_response(),
        Err(e) => store_error(e),
    }
}
fn data<T: serde::Serialize>(result: Result<T, LkeError>) -> Response {
    match result {
        Ok(value) => Json(json!({"data":value})).into_response(),
        Err(error) => store_error(error),
    }
}

async fn memories(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<MemoryQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    data(storage::owner_list_memories(
        &s.paths,
        &q.scope_id,
        q.query.as_deref().unwrap_or(""),
        q.state.as_deref().unwrap_or(""),
        q.offset.unwrap_or(0),
        q.limit.unwrap_or(25),
    ))
}
async fn scope_memory_stats(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    data(storage::memory_stats(&s.paths, &q.scope_id))
}
async fn drafts(State(s): State<StateData>, h: HeaderMap, Query(q): Query<ScopeQuery>) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    data(storage::owner_list_drafts(
        &s.paths,
        &q.scope_id,
        q.offset.unwrap_or(0),
        q.limit.unwrap_or(10),
    ))
}
async fn workspace_notes(State(s): State<StateData>, h: HeaderMap, Query(q): Query<NoteQuery>) -> Response {
    if let Err(v) = auth(&s, &h, false) { return status_error(v); }
    data(storage::list_notes_filtered(&s.paths, &q.scope_id, q.query.as_deref().unwrap_or(""),
        q.property_key.as_deref(), q.property_value.as_deref(), q.offset.unwrap_or(0), q.limit.unwrap_or(30)))
}

async fn workflow_inbox(State(s): State<StateData>, h: HeaderMap, Query(q): Query<ScopeQuery>) -> Response {
    if let Err(v)=auth(&s,&h,false){return status_error(v)}
    data(storage::list_inbox(&s.paths,&q.scope_id))
}
async fn workflow_capture(State(s): State<StateData>, h: HeaderMap, Json(input): Json<InboxInput>) -> Response {
    if let Err(v)=auth(&s,&h,true){return status_error(v)}
    data(storage::capture_inbox(&s.paths,&input.scope_id,&input.title,&input.body,&input.source_ref))
}
async fn workflow_promote(State(s): State<StateData>, h: HeaderMap, Path(id): Path<String>, Json(input): Json<InboxActionInput>) -> Response {
    if let Err(v)=auth(&s,&h,true){return status_error(v)}
    data(storage::promote_inbox(&s.paths,&input.scope_id,&id,input.kind.as_deref().unwrap_or("")))
}
async fn workflow_dismiss(State(s): State<StateData>, h: HeaderMap, Path(id): Path<String>, Json(input): Json<InboxActionInput>) -> Response {
    if let Err(v)=auth(&s,&h,true){return status_error(v)}
    data(storage::dismiss_inbox(&s.paths,&input.scope_id,&id).map(|()|json!({"dismissed":true})))
}
async fn workflow_items(State(s): State<StateData>, h: HeaderMap, Query(q): Query<ScopeQuery>) -> Response {
    if let Err(v)=auth(&s,&h,false){return status_error(v)}
    data(storage::list_work_items(&s.paths,&q.scope_id))
}
async fn workflow_update_item(State(s): State<StateData>, h: HeaderMap, Path(id): Path<String>, Json(input): Json<WorkUpdateInput>) -> Response {
    if let Err(v)=auth(&s,&h,true){return status_error(v)}
    data(storage::update_work_item(&s.paths,&input.scope_id,&id,input.expected_revision,&input.title,&input.body,&input.status))
}
async fn workflow_task_from_decision(State(s): State<StateData>, h: HeaderMap, Path(id): Path<String>, Json(input): Json<TaskFromDecisionInput>) -> Response {
    if let Err(v)=auth(&s,&h,true){return status_error(v)}
    data(storage::create_task_for_decision(&s.paths,&input.scope_id,&id,&input.title,&input.body))
}
async fn workflow_context_candidates(State(s): State<StateData>, h: HeaderMap, Query(q): Query<ScopeQuery>) -> Response {
    if let Err(v)=auth(&s,&h,false){return status_error(v)}
    data(storage::context_candidates(&s.paths,&q.scope_id))
}
async fn workflow_context(State(s): State<StateData>, h: HeaderMap, Query(q): Query<ScopeQuery>) -> Response {
    if let Err(v)=auth(&s,&h,false){return status_error(v)}
    data(storage::get_active_context_pack(&s.paths,&q.scope_id).and_then(|pack| {
        let prior_revision=if pack.is_none(){storage::context_pack_invalidation(&s.paths,&q.scope_id)?}else{None};
        Ok(json!({"pack":pack,"invalidated_revision":prior_revision}))
    }))
}
async fn workflow_preview_context(State(s): State<StateData>, h: HeaderMap, Json(input): Json<ContextInput>) -> Response {
    if let Err(v)=auth(&s,&h,true){return status_error(v)}
    data(storage::preview_context_pack(&s.paths,&input.scope_id,&input.title,&input.items))
}
async fn workflow_publish_context(State(s): State<StateData>, h: HeaderMap, Json(input): Json<ContextInput>) -> Response {
    if let Err(v)=auth(&s,&h,true){return status_error(v)}
    let Some(hash)=input.expected_hash else{return store_error(LkeError::Input("preview hash required".into()))};
    data(storage::publish_context_pack(&s.paths,&input.scope_id,&input.title,&input.items,&hash))
}
async fn workflow_revoke_context(State(s): State<StateData>, h: HeaderMap, Json(input): Json<ContextRevokeInput>) -> Response {
    if let Err(v)=auth(&s,&h,true){return status_error(v)}
    data(storage::revoke_context_pack(&s.paths,&input.scope_id,input.expected_revision).map(|()|json!({"revoked":true})))
}

async fn workspace_templates(State(s): State<StateData>, h: HeaderMap, Query(q): Query<ScopeQuery>) -> Response {
    if let Err(v) = auth(&s, &h, false) { return status_error(v); }
    data(storage::list_note_templates(&s.paths, &q.scope_id))
}
async fn workspace_by_title(State(s): State<StateData>, h: HeaderMap, Query(q): Query<NoteTitleQuery>) -> Response {
    if let Err(v) = auth(&s, &h, false) { return status_error(v); }
    data(storage::note_by_title(&s.paths, &q.scope_id, &q.title).map(|note| json!({"note":note})))
}

async fn workspace_recovery(State(s): State<StateData>, h: HeaderMap, Query(q): Query<NoteRecoveryQuery>) -> Response {
    if let Err(v) = auth(&s, &h, false) { return status_error(v); }
    data(storage::get_note_recovery(&s.paths, &q.scope_id, &q.note_id).map(|recovery| json!({"recovery":recovery})))
}
async fn save_workspace_recovery(State(s): State<StateData>, h: HeaderMap, Json(input): Json<NoteRecoveryInput>) -> Response {
    if let Err(v) = auth(&s, &h, true) { return status_error(v); }
    data(storage::save_note_recovery(&s.paths, &input.scope_id, &input.note_id, input.base_revision,
        &input.title, &input.body, &input.tags).map(|()| json!({"saved":true})))
}
async fn clear_workspace_recovery(State(s): State<StateData>, h: HeaderMap, Json(input): Json<NoteRecoveryClearInput>) -> Response {
    if let Err(v) = auth(&s, &h, true) { return status_error(v); }
    if input.expected_body.is_some() != input.expected_title.is_some() || input.expected_body.is_some() != input.expected_tags.is_some() {
        return store_error(crate::error::LkeError::Input("complete recovery match required".into()));
    }
    data(storage::clear_note_recovery(&s.paths, &input.scope_id, &input.note_id,
        input.expected_title.as_deref().zip(input.expected_body.as_deref()).zip(input.expected_tags.as_deref())
            .map(|((title,body),tags)| (title,body,tags.as_slice()))).map(|()| json!({"cleared":true})))
}

async fn workspace_note(State(s): State<StateData>, h: HeaderMap, Path(id): Path<String>, Query(q): Query<ScopeQuery>) -> Response {
    if let Err(v) = auth(&s, &h, false) { return status_error(v); }
    data(storage::note_detail(&s.paths, &q.scope_id, &id))
}

async fn workspace_suggest(State(s): State<StateData>, h: HeaderMap, Query(q): Query<NoteQuery>) -> Response {
    if let Err(v) = auth(&s, &h, false) { return status_error(v); }
    data(storage::note_suggestions(&s.paths, &q.scope_id, q.query.as_deref().unwrap_or("")))
}

async fn workspace_graph(State(s): State<StateData>, h: HeaderMap, Query(q): Query<NoteGraphQuery>) -> Response {
    if let Err(v) = auth(&s, &h, false) { return status_error(v); }
    data(storage::note_graph(&s.paths, &q.scope_id, q.center.as_deref()))
}

async fn workspace_vault(State(s): State<StateData>, h: HeaderMap, Query(q): Query<ScopeQuery>) -> Response {
    if let Err(v) = auth(&s, &h, false) { return status_error(v); }
    data(storage::vault_status(&s.paths, &q.scope_id))
}
async fn attach_workspace_vault(State(s): State<StateData>, h: HeaderMap, Json(input): Json<VaultAttachInput>) -> Response {
    if let Err(v) = auth(&s, &h, true) { return status_error(v); }
    data(storage::attach_note_vault(&s.paths, &input.scope_id, std::path::Path::new(&input.path)))
}
async fn detach_workspace_vault(State(s): State<StateData>, h: HeaderMap, Query(q): Query<ScopeQuery>) -> Response {
    if let Err(v) = auth(&s, &h, true) { return status_error(v); }
    data(storage::detach_note_vault(&s.paths, &q.scope_id).map(|()| json!({"detached":true})))
}
async fn resolve_workspace_vault(State(s): State<StateData>, h: HeaderMap, Json(input): Json<VaultResolveInput>) -> Response {
    if let Err(v) = auth(&s, &h, true) { return status_error(v); }
    data(storage::resolve_vault_conflict(&s.paths, &input.scope_id, &input.note_id,
        &input.action, input.expected_revision, input.expected_disk_sha.as_deref())
        .map(|()| json!({"resolved":true})))
}
async fn scan_workspace_vault(State(s): State<StateData>, h: HeaderMap, Json(input): Json<VaultScanInput>) -> Response {
    if let Err(v) = auth(&s, &h, true) { return status_error(v); }
    // A manual scan is still bounded by the same scope/path constraints as the worker.
    data(storage::sync_one_vault(&s.paths, &input.scope_id).and_then(|()| storage::vault_status(&s.paths, &input.scope_id)))
}
async fn workspace_vault_media(State(s): State<StateData>, h: HeaderMap, Query(q): Query<VaultMediaQuery>) -> Response {
    if let Err(v) = auth(&s, &h, false) { return status_error(v); }
    let paths = s.paths.clone();
    match tokio::task::spawn_blocking(move || storage::read_vault_media(&paths, &q.scope_id, &q.note_id, &q.path)).await {
        Ok(Ok((bytes, mime))) => (
            [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, no-store"),
             (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
             (header::CONTENT_SECURITY_POLICY, "sandbox; default-src 'none'; frame-ancestors 'self'")],
            axum::body::Body::from(bytes),
        ).into_response(),
        Ok(Err(e)) => store_error(e),
        Err(_) => err500(),
    }
}
async fn workspace_vault_upload(State(s): State<StateData>, Query(q): Query<VaultUploadQuery>, request: axum::extract::Request) -> Response {
    if let Err(v) = auth(&s, request.headers(), true) { return status_error(v); }
    let bytes = match axum::body::to_bytes(request.into_body(), 8 * 1024 * 1024).await {
        Ok(bytes) => bytes,
        Err(_) => return store_error(LkeError::Quota("media upload exceeds 8 MiB".into())),
    };
    let paths = s.paths.clone();
    match tokio::task::spawn_blocking(move ||
        storage::upload_vault_media(&paths, &q.scope_id, &q.note_id, &q.filename, &bytes)).await {
        Ok(result) => data(result.map(|path| json!({"path":path}))),
        Err(_) => err500(),
    }
}

async fn create_workspace_note(State(s): State<StateData>, h: HeaderMap, Json(input): Json<NoteInput>) -> Response {
    if let Err(v) = auth(&s, &h, true) { return status_error(v); }
    if input.expected_revision.is_some() { return store_error(crate::error::LkeError::Input("revision is only for an existing note".into())); }
    data(storage::create_note(&s.paths, &input.scope_id, &input.title, &input.body, &input.tags))
}

async fn save_workspace_note(State(s): State<StateData>, h: HeaderMap, Path(id): Path<String>, Json(input): Json<NoteInput>) -> Response {
    if let Err(v) = auth(&s, &h, true) { return status_error(v); }
    let Some(expected) = input.expected_revision else { return store_error(crate::error::LkeError::Input("expected revision required".into())); };
    data(storage::save_note(&s.paths, &input.scope_id, &id, expected, &input.title, &input.body, &input.tags))
}

async fn publish_workspace_note(State(s): State<StateData>, h: HeaderMap, Path(id): Path<String>, Json(input): Json<NoteStateInput>) -> Response {
    if let Err(v) = auth(&s, &h, true) { return status_error(v); }
    data(storage::set_note_published(&s.paths, &input.scope_id, &id, input.expected_revision, true))
}

async fn unpublish_workspace_note(State(s): State<StateData>, h: HeaderMap, Path(id): Path<String>, Json(input): Json<NoteStateInput>) -> Response {
    if let Err(v) = auth(&s, &h, true) { return status_error(v); }
    data(storage::set_note_published(&s.paths, &input.scope_id, &id, input.expected_revision, false))
}

async fn archive_workspace_note(State(s): State<StateData>, h: HeaderMap, Path(id): Path<String>, Json(input): Json<NoteStateInput>) -> Response {
    if let Err(v) = auth(&s, &h, true) { return status_error(v); }
    data(storage::set_note_archived(&s.paths, &input.scope_id, &id, input.expected_revision, true))
}

async fn restore_workspace_note(State(s): State<StateData>, h: HeaderMap, Path(id): Path<String>, Json(input): Json<NoteStateInput>) -> Response {
    if let Err(v) = auth(&s, &h, true) { return status_error(v); }
    data(storage::set_note_archived(&s.paths, &input.scope_id, &id, input.expected_revision, false))
}

async fn create_memory(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<NewMemoryInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    data(
        storage::create_memory_after_dashboard_auth(
            &s.paths,
            &input.scope_id,
            &input.kind,
            &input.title,
            &input.content,
            input.source_ref.as_deref(),
        )
        .map(|node| json!({"node":node})),
    )
}
async fn correct_memory(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<CorrectionInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    data(
        storage::correct_memory_after_dashboard_auth(
            &s.paths,
            &input.scope_id,
            &id,
            input.expected_revision,
            &input.title,
            &input.content,
            input.source_ref.as_deref(),
        )
        .map(|node| json!({"node":node})),
    )
}
async fn archive_memory(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<ArchiveInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    data(
        storage::archive_memory_after_dashboard_auth(
            &s.paths,
            &input.scope_id,
            &id,
            input.expected_revision,
            &input.reason,
        )
        .map(|()| json!({"archived":true,"node_id":id})),
    )
}
async fn restore_memory(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<Review>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    data(
        storage::restore_memory_after_dashboard_auth(
            &s.paths,
            &input.scope_id,
            &id,
            input.expected_revision,
        )
        .map(|()| json!({"restored":true,"node_id":id})),
    )
}
async fn agents(State(s): State<StateData>, h: HeaderMap) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    data(storage::owner_list_agents(&s.paths, 100))
}
async fn register_project(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<ProjectInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    data(
        storage::project_register_after_dashboard_auth(&s.paths, &input.path, input.name.as_deref())
            .map(|(p, created)| {
                json!({"project_id":p.id,"scope_id":p.scope,"name":p.name,"root":p.root,"created":created})
            }),
    )
}
/// The credential is returned once, in a response that must not be cached. It is never logged.
async fn create_agent(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<AgentInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    let mut response = data(
        storage::agent_issue_after_dashboard_auth(
            &s.paths,
            &input.scope_id,
            &input.name,
            input.skills,
        )
        .map(|issued| {
            json!({"agent_id":issued.agent_id,"credential":issued.token,"scope_id":input.scope_id,"skills":input.skills})
        }),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
async fn set_agent_skills(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<AgentSkillsInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    let result = if input.enabled {
        storage::agent_grant_master_read(&s.paths, &id)
    } else {
        storage::agent_revoke_master_read(&s.paths, &id)
    };
    data(result.map(|()| json!({"agent_id":id,"skills":input.enabled})))
}
async fn revoke_agent(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    data(storage::agent_revoke(&s.paths, &id).map(|()| json!({"revoked":true,"agent_id":id})))
}
async fn backups(State(s): State<StateData>, h: HeaderMap) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    data(storage::owner_list_backups(&s.paths))
}
async fn create_backup(State(s): State<StateData>, h: HeaderMap) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    data(storage::backup_after_dashboard_auth(&s.paths).map(|name| json!({"name":name})))
}
/// Read-only routing explanation. Nothing is stored and the task text is not logged.
async fn route_preview(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<RoutePreviewInput>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    data(storage::route_skills(
        &s.paths,
        &input.scope_id,
        &input.task,
        None,
        input.task_type.as_deref(),
        5,
        8192,
    ))
}

async fn chat_threads(
    State(s): State<StateData>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    data(storage::list_chat_threads(&s.paths, &q.scope_id))
}
async fn chat_thread(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<ScopeQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    data(storage::chat_thread_messages(&s.paths, &q.scope_id, &id))
}
async fn delete_chat_thread(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<ScopeQuery>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    data(
        storage::delete_chat_after_dashboard_auth(&s.paths, &q.scope_id, &id)
            .map(|()| json!({"deleted":true,"thread_id":id})),
    )
}
struct ChatSlot(Arc<AtomicBool>);
impl Drop for ChatSlot {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
async fn chat_providers(State(s): State<StateData>, h: HeaderMap) -> Response {
    if let Err(v) = auth(&s, &h, false) {
        return status_error(v);
    }
    let codex = chat::status(chat::Provider::Codex).await;
    Json(json!({"data":[codex]})).into_response()
}
async fn chat_login(
    State(s): State<StateData>,
    h: HeaderMap,
    Path(provider): Path<String>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    let Some(provider) = chat::parse_provider(&provider) else {
        return store_error(LkeError::Input("unknown chat provider".into()));
    };
    if s.login_busy.swap(true, Ordering::AcqRel) {
        return err(
            StatusCode::TOO_MANY_REQUESTS,
            "LOGIN_BUSY",
            "another sign-in is still open",
        );
    }
    let slot = ChatSlot(s.login_busy.clone());
    match chat::start_login(provider).await {
        Ok(child) => {
            tokio::spawn(async move {
                let _slot = slot;
                chat::finish_login(child).await;
            });
            Json(json!({"data":{"started":true}})).into_response()
        }
        Err(_) => err(
            StatusCode::BAD_GATEWAY,
            "LOGIN_FAILED",
            "sign-in could not start; use the terminal command instead",
        ),
    }
}
async fn chat_message(
    State(s): State<StateData>,
    h: HeaderMap,
    Json(input): Json<chat::ChatRequest>,
) -> Response {
    if let Err(v) = auth(&s, &h, true) {
        return status_error(v);
    }
    if s.chat_busy.swap(true, Ordering::AcqRel) {
        return err(
            StatusCode::TOO_MANY_REQUESTS,
            "CHAT_BUSY",
            "another chat request is still running",
        );
    }
    // Released when the request finishes or the browser disconnects.
    let _slot = ChatSlot(s.chat_busy.clone());
    let error = match chat::chat(&s.paths, input).await {
        Ok(reply) => return Json(json!({"data":reply})).into_response(),
        Err(error) => error,
    };
    let (status, code, message) = match error {
        chat::ChatError::Storage(error) => return store_error(error),
        chat::ChatError::ConsentRequired => (
            StatusCode::BAD_REQUEST,
            "CONSENT_REQUIRED",
            "agree to send this scope to the agent first",
        ),
        chat::ChatError::Unavailable => (
            StatusCode::SERVICE_UNAVAILABLE,
            "AGENT_UNAVAILABLE",
            "the agent program was not found or could not start",
        ),
        chat::ChatError::Timeout => (
            StatusCode::GATEWAY_TIMEOUT,
            "AGENT_TIMEOUT",
            "the agent did not answer in time",
        ),
        chat::ChatError::Failed => (
            StatusCode::BAD_GATEWAY,
            "AGENT_FAILED",
            "the agent failed; check that it is logged in and has quota left",
        ),
        chat::ChatError::TooLarge => (
            StatusCode::BAD_GATEWAY,
            "AGENT_OUTPUT_TOO_LARGE",
            "the agent answer was too large",
        ),
        chat::ChatError::NotSubscribed => (
            StatusCode::SERVICE_UNAVAILABLE,
            "AGENT_NOT_SUBSCRIBED",
            "sign in to this agent with a subscription first",
        ),
        chat::ChatError::UnexpectedTool => (
            StatusCode::BAD_GATEWAY,
            "AGENT_USED_TOOL",
            "the answer was discarded because the agent tried to use a tool",
        ),
    };
    err(status, code, message)
}

fn store_error(e: LkeError) -> Response {
    match e {
        LkeError::Input(_) => err(
            StatusCode::BAD_REQUEST,
            "INVALID_ARGUMENT",
            "request is invalid",
        ),
        LkeError::NotFound(_) => err(StatusCode::NOT_FOUND, "NOT_FOUND", "resource not found"),
        LkeError::Conflict(_) => err(
            StatusCode::CONFLICT,
            "VERSION_CONFLICT",
            "record changed; refresh and retry",
        ),
        LkeError::Forbidden(_) => err(StatusCode::FORBIDDEN, "FORBIDDEN", "access denied"),
        LkeError::Quota(_) => err(
            StatusCode::INSUFFICIENT_STORAGE,
            "QUOTA_EXCEEDED",
            "storage quota reached",
        ),
        _ => err500(),
    }
}
fn err500() -> Response {
    err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "STORAGE_ERROR",
        "request could not be completed",
    )
}
fn status_error(s: StatusCode) -> Response {
    let (c, m) = match s {
        StatusCode::UNAUTHORIZED => ("UNAUTHENTICATED", "browser session required"),
        StatusCode::FORBIDDEN => ("FORBIDDEN", "request not allowed"),
        StatusCode::TOO_MANY_REQUESTS => ("RATE_LIMITED", "retry after a short delay"),
        _ => ("STORAGE_ERROR", "request could not be completed"),
    };
    err(s, c, m)
}
fn err(s: StatusCode, c: &str, m: &str) -> Response {
    (s, Json(json!({"error":{"code":c,"message":m}}))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    async fn call(
        app: &Router,
        method: &str,
        uri: &str,
        session: Option<(&str, &str)>,
        body: Value,
    ) -> (StatusCode, axum::http::HeaderMap, Value) {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, HOST)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some((cookie, csrf)) = session {
            request = request.header(header::COOKIE, cookie);
            if !csrf.is_empty() {
                request = request.header("x-lke-csrf", csrf);
            }
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::from(body.to_string())).expect("request"))
            .await
            .expect("response");
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), 262_144)
            .await
            .expect("bounded body");
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, headers, value)
    }

    #[tokio::test]
    async fn dashboard_pages_and_modular_assets_are_served_from_loopback() {
        let root =
            std::env::temp_dir().join(format!("lke-dashboard-assets-{}", uuid::Uuid::new_v4()));
        let app = router(DataPaths::from_root(&root));
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header(header::HOST, HOST)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("dashboard response");
        assert_eq!(response.status(), StatusCode::OK);
        let csp = response.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .expect("CSP header");
        assert!(csp.contains("script-src 'self'"));
        assert!(!csp.contains("script-src 'self' 'unsafe-inline'"));
        let html = axum::body::to_bytes(response.into_body(), 262_144)
            .await
            .expect("bounded HTML");
        let html = String::from_utf8(html.to_vec()).expect("UTF-8 HTML");
        for view in [
            "overview",
            "knowledge",
            "reviews",
            "skills",
            "chat",
            "agents",
            "maintenance",
        ] {
            assert!(
                html.contains(&format!("data-view=\"{view}\"")),
                "missing {view} view"
            );
        }
        assert!(html.contains("/assets/dashboard/style.css"));
        for module in [
            "core",
            "knowledge",
            "notes",
            "notes-workflow",
            "project-workflow",
            "markdown",
            "preview-plugins",
            "agents-chat",
            "reviews",
            "skills",
            "maintenance",
            "bootstrap",
        ] {
            let path = format!("/assets/dashboard/js/{module}.js");
            assert!(
                html.contains(&path),
                "missing script reference for {module}"
            );
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(&path)
                        .header(header::HOST, HOST)
                        .body(Body::empty())
                        .expect("asset request"),
                )
                .await
                .expect("asset response");
            assert_eq!(response.status(), StatusCode::OK, "asset {module}");
            assert!(
                response.headers()[header::CONTENT_TYPE]
                    .to_str()
                    .expect("asset content type")
                    .starts_with("text/javascript")
            );
            let body = axum::body::to_bytes(response.into_body(), 262_144)
                .await
                .expect("bounded script");
            assert!(!body.is_empty(), "empty asset {module}");
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn cross_site_request_cannot_bootstrap_an_owner_session() {
        let root = std::env::temp_dir().join(format!("lke-cross-site-{}", uuid::Uuid::new_v4()));
        let paths = DataPaths::from_root(&root);
        storage::init(&paths).expect("initialize isolated store");
        let response = router(paths.clone())
            .oneshot(
                Request::builder()
                    .uri("/api/v1/session")
                    .header(header::HOST, HOST)
                    .header(header::ORIGIN, "https://example.invalid")
                    .header("sec-fetch-site", "cross-site")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn local_session_bootstrap_removes_token_entry_but_keeps_csrf_for_changes() {
        let root = std::env::temp_dir().join(format!("lke-connect-{}", uuid::Uuid::new_v4()));
        let paths = DataPaths::from_root(&root);
        storage::init(&paths).expect("initialize isolated store");
        let folder = root.join("connected-project");
        std::fs::create_dir_all(&folder).expect("project folder");
        let folder = folder.to_str().expect("utf-8").to_string();
        let app = router(paths.clone());
        let project_body = json!({"path":folder,"name":"Connected"});

        let (status, _, _) =
            call(&app, "POST", "/api/v1/projects", None, project_body.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let (status, headers, body) = call(&app, "GET", "/api/v1/session", None, Value::Null).await;
        assert_eq!(status, StatusCode::OK);
        let cookie = headers[header::SET_COOKIE]
            .to_str()
            .expect("cookie")
            .split(';')
            .next()
            .expect("cookie pair")
            .to_string();
        let csrf = body["data"]["csrf_token"]
            .as_str()
            .expect("csrf")
            .to_string();
        let owner_session = Some((cookie.as_str(), csrf.as_str()));
        let no_csrf = Some((cookie.as_str(), ""));

        for (uri, input) in [
            ("/api/v1/projects", project_body.clone()),
            (
                "/api/v1/agents",
                json!({"scope_id":"personal","name":"x","skills":false}),
            ),
            ("/api/v1/agents/any/skills", json!({"enabled":true})),
            (
                "/api/v1/memories",
                json!({"scope_id":"personal","kind":"fact","title":"t","content":"c"}),
            ),
        ] {
            let (status, _, _) = call(&app, "POST", uri, no_csrf, input).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{uri} without CSRF");
        }

        let (status, _, body) = call(
            &app,
            "POST",
            "/api/v1/projects",
            owner_session,
            project_body.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["created"], true);
        let scope = body["data"]["scope_id"]
            .as_str()
            .expect("scope")
            .to_string();
        let (_, _, again) = call(
            &app,
            "POST",
            "/api/v1/projects",
            owner_session,
            project_body,
        )
        .await;
        assert_eq!(again["data"]["created"], false);
        assert_eq!(again["data"]["scope_id"], scope.as_str());
        let (status, _, _) = call(
            &app,
            "POST",
            "/api/v1/projects",
            owner_session,
            json!({"path":"relative/folder"}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        for input in [
            json!({"scope_id":"master","name":"x","skills":false}),
            json!({"scope_id":scope,"name":"bad\nname","skills":false}),
        ] {
            let (status, _, _) = call(&app, "POST", "/api/v1/agents", owner_session, input).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
        }

        let (status, headers, body) = call(
            &app,
            "POST",
            "/api/v1/agents",
            owner_session,
            json!({"scope_id":scope,"name":"Claude Code","skills":true}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        let agent_id = body["data"]["agent_id"]
            .as_str()
            .expect("agent")
            .to_string();
        let credential = body["data"]["credential"].as_str().expect("credential");
        let auth = storage::authorize_agent(&paths, credential).expect("usable credential");
        assert!(storage::agent_has_scope(&auth, &scope, true));
        assert!(storage::agent_has_scope(&auth, "master", false));
        assert!(!storage::agent_has_scope(&auth, "master", true));

        let (_, _, listed) = call(&app, "GET", "/api/v1/agents", owner_session, Value::Null).await;
        assert!(!listed.to_string().contains(credential));

        let skills = format!("/api/v1/agents/{agent_id}/skills");
        let (status, _, _) = call(
            &app,
            "POST",
            &skills,
            owner_session,
            json!({"enabled":false}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let auth = storage::authorize_agent(&paths, credential).expect("still usable");
        assert!(!storage::agent_has_scope(&auth, "master", false));

        for _ in 1..100 {
            storage::agent_issue(&paths, &scope, "filler").expect("filler agent");
        }
        let (status, _, _) = call(
            &app,
            "POST",
            "/api/v1/agents",
            owner_session,
            json!({"scope_id":scope,"name":"one too many","skills":false}),
        )
        .await;
        assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
        let _ = std::fs::remove_dir_all(root);
    }
}
