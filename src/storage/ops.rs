use super::bootstrap::validate_database;
use super::db::{audit, now, open};
use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, backup::Backup};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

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

pub(crate) fn scope_purge_snapshot(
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
            UNION ALL SELECT 'embedding_vectors',json_array(node_id,revision,model_key,content_sha256,updated_at)
                FROM embedding_vectors WHERE scope_id=?1
            UNION ALL SELECT 'semantic_reviews',json_array(review_id,left_node_id,right_node_id,left_revision,right_revision,score_percent,state,stale_state_hash,created_at,resolved_at)
                FROM semantic_reviews WHERE scope_id=?1
            UNION ALL SELECT 'maintenance_jobs',json_array(job_id,kind,state,batch_size,progress_done,progress_total,created_at,updated_at,completed_at)
                FROM maintenance_jobs WHERE scope_id=?1
            UNION ALL SELECT 'chat_threads',json_array(thread_id,title,created_at,updated_at)
                FROM chat_threads WHERE scope_id=?1
            UNION ALL SELECT 'chat_messages',json_array(thread_id,seq,role,body,provider,proposals,created_at)
                FROM chat_messages WHERE scope_id=?1
            UNION ALL SELECT 'workspace_notes',json_array(id,title,body,tags_json,state,revision,created_at,updated_at)
                FROM workspace_notes WHERE scope_id=?1
            UNION ALL SELECT 'workspace_inbox',json_array(id,title,body,source_ref,state,created_at,updated_at)
                FROM workspace_inbox WHERE scope_id=?1
            UNION ALL SELECT 'workspace_work_items',json_array(id,kind,title,body,source_ref,source_inbox_id,linked_decision_id,status,revision,created_at,updated_at)
                FROM workspace_work_items WHERE scope_id=?1
            UNION ALL SELECT 'workspace_context_packs',json_array(id,title,snapshot_json,snapshot_hash,state,revision,published_at)
                FROM workspace_context_packs WHERE scope_id=?1
            UNION ALL SELECT 'workspace_note_publications',json_array(note_id,revision,title,body,tags_json,published_at)
                FROM workspace_note_publications WHERE scope_id=?1
            UNION ALL SELECT 'workspace_note_properties',json_array(note_id,key,value)
                FROM workspace_note_properties WHERE scope_id=?1
            UNION ALL SELECT 'workspace_note_recoveries',json_array(note_id,base_revision,title,body,tags_json,saved_at)
                FROM workspace_note_recoveries WHERE scope_id=?1
            UNION ALL SELECT 'workspace_note_revisions',json_array(note_id,revision,title,body,tags_json,state,created_at)
                FROM workspace_note_revisions WHERE scope_id=?1
            UNION ALL SELECT 'workspace_links',json_array(source_id,raw_target,target_kind,target_id)
                FROM workspace_links WHERE scope_id=?1
            UNION ALL SELECT 'workspace_vaults',json_array(root_path,attached_at,last_scan_at,last_error)
                FROM workspace_vaults WHERE scope_id=?1
            UNION ALL SELECT 'workspace_vault_files',json_array(note_id,relative_path,last_sha256,synced_revision,state)
                FROM workspace_vault_files WHERE scope_id=?1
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
        "workspace_context_packs",
        "workspace_work_items",
        "workspace_inbox",
        "workspace_note_publications",
        "workspace_note_properties",
        "workspace_note_recoveries",
        "workspace_vault_files",
        "workspace_vaults",
        "workspace_links",
        "workspace_note_revisions",
        "workspace_notes",
        "conflicts",
        "semantic_reviews",
        "maintenance_jobs",
        "chat_messages",
        "chat_threads",
        "graph_merge_undo",
        "compaction_operations",
        "compaction_plans",
        "retention_plans",
        "project_skill_links",
        "skill_feedback",
        "memory_feedback",
        "memory_pins",
        "embedding_vectors",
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

pub(crate) fn remove_sqlite_files(path: &Path) {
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
