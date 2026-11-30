//! Owner-triggered, resource-aware maintenance jobs.
//! No background service or boot task starts work automatically.

use crate::{
    error::LkeError,
    paths::DataPaths,
};
use rusqlite::{OptionalExtension, TransactionBehavior};
use uuid::Uuid;

use super::db::{audit, now, open};
use super::lifecycle::{
    apply_retention_plan_after_dashboard_auth, propose_retention_plan_after_dashboard_auth,
};

pub const MAX_MAINTENANCE_HISTORY: i64 = 40;
pub const MAX_JOB_QUEUE: i64 = 8;
pub const DEFAULT_BATCH_SIZE: i64 = 50;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MaintenanceJob {
    pub id: String,
    pub scope_id: String,
    pub kind: String,
    pub state: String,
    pub batch_size: i64,
    pub progress_done: i64,
    pub progress_total: i64,
    pub cancel_requested: bool,
    pub resource_override: bool,
    pub defer_reason: Option<String>,
    pub params: serde_json::Value,
    pub result: Option<serde_json::Value>,
    pub created_at: i64,
    pub updated_at: i64,
    pub completed_at: Option<i64>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaintenanceJobCreateRequest {
    pub scope_id: String,
    pub kind: String,
    pub batch_size: Option<i64>,
    pub resource_override: Option<bool>,
    pub older_than_days: Option<i64>,
    pub keep_revisions: Option<i64>,
    pub retention_plan_id: Option<String>,
    pub expected_hash: Option<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct ResourcePolicySnapshot {
    pub allow_heavy_work: bool,
    pub reasons: Vec<String>,
    pub battery_on_battery: Option<bool>,
    pub low_memory: Option<bool>,
    pub high_load: Option<bool>,
    pub database_busy: bool,
    pub override_available: bool,
}

pub fn inventory_maintenance_limits() -> serde_json::Value {
    serde_json::json!({
        "owner_triggered_only":true,
        "background_service":false,
        "boot_task":false,
        "existing_manual_limits":{
            "retention_candidates_per_preview":200,
            "retention_older_than_days":{"min":30,"max":3650},
            "retention_keep_revisions":{"min":1,"max":50},
            "compaction_pending_per_scope":"bounded by lifecycle module",
            "exact_merge_undo_active_per_scope":100,
            "exact_merge_snapshot_bytes":4194304,
            "graph_import_bundle_bytes":"MAX_GRAPH_BUNDLE_BYTES",
            "similarity_scan_nodes":250,
            "similarity_candidates":50,
            "semantic_open_reviews":50
        },
        "job_contract":{
            "max_queue_per_scope":MAX_JOB_QUEUE,
            "max_history_returned":MAX_MAINTENANCE_HISTORY,
            "batch_size":{"min":1,"max":200,"default":DEFAULT_BATCH_SIZE},
            "kinds":["inventory","noop_probe","retention_apply"],
            "cancel_between_batches":true,
            "resource_override_one_shot":true
        }
    })
}

pub fn probe_resource_policy(p: &DataPaths, force_override: bool) -> Result<ResourcePolicySnapshot, LkeError> {
    let mut reasons = Vec::new();
    let battery_on_battery = probe_on_battery();
    let low_memory = probe_low_memory();
    let high_load = probe_high_load();
    let database_busy = probe_database_busy(p)?;

    if battery_on_battery == Some(true) {
        reasons.push("device appears to be on battery".into());
    }
    if low_memory == Some(true) {
        reasons.push("available memory appears low".into());
    }
    if high_load == Some(true) {
        reasons.push("system load appears high".into());
    }
    if database_busy {
        reasons.push("database is busy with another writer".into());
    }
    // Owner/test hook: LKE_RESOURCE_DEFER=battery|low_memory|high_load|busy
    if let Ok(forced) = std::env::var("LKE_RESOURCE_DEFER") {
        for part in forced.split('|') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            reasons.push(format!("LKE_RESOURCE_DEFER requests deferral for {part}"));
        }
    }
    let allow = force_override || reasons.is_empty();
    Ok(ResourcePolicySnapshot {
        allow_heavy_work: allow,
        reasons,
        battery_on_battery,
        low_memory,
        high_load,
        database_busy,
        override_available: true,
    })
}

fn probe_database_busy(p: &DataPaths) -> Result<bool, LkeError> {
    let path = p.database();
    if !path.is_file() {
        return Ok(false);
    }
    let mut connection = rusqlite::Connection::open(&path)?;
    connection.busy_timeout(std::time::Duration::from_millis(0))?;
    match connection.transaction_with_behavior(TransactionBehavior::Immediate) {
        Ok(tx) => {
            drop(tx);
            Ok(false)
        }
        Err(rusqlite::Error::SqliteFailure(error, _))
            if error.code == rusqlite::ErrorCode::DatabaseBusy
                || error.code == rusqlite::ErrorCode::DatabaseLocked =>
        {
            Ok(true)
        }
        Err(error) => Err(LkeError::Sqlite(error)),
    }
}

fn probe_on_battery() -> Option<bool> {
    #[cfg(target_os = "windows")]
    {
        // Best-effort: SYSTEM_POWER_STATUS via a tiny PowerShell probe is too heavy.
        // Prefer an owner-supplied marker file under the run directory when available.
        if let Ok(root) = DataPaths::resolve() {
            let marker = root.run.join("resource-on-battery");
            if marker.is_file() {
                return Some(true);
            }
            let ac = root.run.join("resource-on-ac");
            if ac.is_file() {
                return Some(false);
            }
        }
        None
    }
    #[cfg(target_os = "linux")]
    {
        let sys = std::path::Path::new("/sys/class/power_supply");
        if !sys.is_dir() {
            return None;
        }
        let mut saw_battery = false;
        let mut discharging = false;
        if let Ok(entries) = std::fs::read_dir(sys) {
            for entry in entries.flatten() {
                let path = entry.path();
                let typ = std::fs::read_to_string(path.join("type")).unwrap_or_default();
                if !typ.to_ascii_lowercase().contains("battery") {
                    continue;
                }
                saw_battery = true;
                let status = std::fs::read_to_string(path.join("status")).unwrap_or_default();
                if status.to_ascii_lowercase().contains("discharg") {
                    discharging = true;
                }
            }
        }
        if saw_battery {
            Some(discharging)
        } else {
            None
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        None
    }
}

fn probe_low_memory() -> Option<bool> {
    if let Ok(root) = DataPaths::resolve() {
        if root.run.join("resource-low-memory").is_file() {
            return Some(true);
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") {
            let mut available_kb = None;
            for line in meminfo.lines() {
                if let Some(rest) = line.strip_prefix("MemAvailable:") {
                    available_kb = rest
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse::<u64>().ok());
                    break;
                }
            }
            if let Some(available_kb) = available_kb {
                // Defer when under ~512 MiB available.
                return Some(available_kb < 512 * 1024);
            }
        }
    }
    None
}

fn probe_high_load() -> Option<bool> {
    if let Ok(root) = DataPaths::resolve() {
        if root.run.join("resource-high-load").is_file() {
            return Some(true);
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(loadavg) = std::fs::read_to_string("/proc/loadavg") {
            if let Some(one) = loadavg.split_whitespace().next() {
                if let Ok(load) = one.parse::<f64>() {
                    let cpus = std::thread::available_parallelism()
                        .map(|value| value.get() as f64)
                        .unwrap_or(1.0);
                    return Some(load > cpus * 1.5);
                }
            }
        }
    }
    None
}

pub fn create_maintenance_job_after_dashboard_auth(
    p: &DataPaths,
    request: MaintenanceJobCreateRequest,
) -> Result<MaintenanceJob, LkeError> {
    let kind = request.kind.trim();
    if !matches!(kind, "inventory" | "noop_probe" | "retention_apply") {
        return Err(LkeError::Input(
            "maintenance kind must be inventory, noop_probe, or retention_apply".into(),
        ));
    }
    if request.scope_id.trim().is_empty() || request.scope_id.len() > 128 {
        return Err(LkeError::Input("invalid maintenance scope".into()));
    }
    let batch_size = request.batch_size.unwrap_or(DEFAULT_BATCH_SIZE);
    if !(1..=200).contains(&batch_size) {
        return Err(LkeError::Input("batch_size must be 1–200".into()));
    }
    let resource_override = request.resource_override.unwrap_or(false);
    let params = serde_json::json!({
        "older_than_days":request.older_than_days,
        "keep_revisions":request.keep_revisions,
        "retention_plan_id":request.retention_plan_id,
        "expected_hash":request.expected_hash
    });
    let policy = probe_resource_policy(p, resource_override)?;
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let plane: Option<String> = transaction
        .query_row(
            "SELECT plane FROM scopes WHERE id=?1",
            [&request.scope_id],
            |row| row.get(0),
        )
        .optional()?;
    let plane = plane.ok_or_else(|| LkeError::NotFound("scope not found".into()))?;
    if plane == "master" && kind == "retention_apply" {
        return Err(LkeError::Forbidden(
            "retention maintenance is unavailable for Master".into(),
        ));
    }
    let active: i64 = transaction.query_row(
        "SELECT count(*) FROM maintenance_jobs
         WHERE scope_id=?1 AND state IN('queued','running','paused','deferred')",
        [&request.scope_id],
        |row| row.get(0),
    )?;
    if active >= MAX_JOB_QUEUE {
        return Err(LkeError::Quota(
            "maintenance queue is full for this scope".into(),
        ));
    }
    let created_at = now()?;
    let id = Uuid::new_v4().to_string();
    let (state, defer_reason) = if kind != "inventory" && !policy.allow_heavy_work {
        (
            "deferred",
            Some(policy.reasons.join("; ")),
        )
    } else {
        ("queued", None)
    };
    transaction.execute(
        "INSERT INTO maintenance_jobs(
            job_id,scope_id,kind,state,batch_size,progress_done,progress_total,
            cancel_requested,resource_override,defer_reason,params_json,result_json,
            created_at,updated_at,completed_at
         ) VALUES(?1,?2,?3,?4,?5,0,0,0,?6,?7,?8,NULL,?9,?9,NULL)",
        rusqlite::params![
            id,
            request.scope_id,
            kind,
            state,
            batch_size,
            resource_override as i64,
            defer_reason,
            params.to_string(),
            created_at
        ],
    )?;
    // Bound retained history per scope.
    transaction.execute(
        "DELETE FROM maintenance_jobs
         WHERE scope_id=?1 AND job_id NOT IN(
           SELECT job_id FROM maintenance_jobs WHERE scope_id=?1
           ORDER BY created_at DESC,job_id DESC LIMIT ?2
         )",
        rusqlite::params![request.scope_id, MAX_MAINTENANCE_HISTORY],
    )?;
    audit(
        &transaction,
        &request.scope_id,
        "maintenance.job.create",
        &id,
        created_at,
        &serde_json::json!({
            "kind":kind,
            "state":state,
            "resource_override":resource_override,
            "defer_reason":defer_reason
        })
        .to_string(),
    )?;
    transaction.commit()?;
    get_maintenance_job(p, &request.scope_id, &id)
}

pub fn list_maintenance_jobs(
    p: &DataPaths,
    scope_id: &str,
    limit: usize,
) -> Result<Vec<MaintenanceJob>, LkeError> {
    if scope_id.trim().is_empty() || !(1..=40).contains(&limit) {
        return Err(LkeError::Input("maintenance job limit must be 1–40".into()));
    }
    let connection = open(&p.database())?;
    let mut statement = connection.prepare(
        "SELECT job_id,scope_id,kind,state,batch_size,progress_done,progress_total,
                cancel_requested,resource_override,defer_reason,params_json,result_json,
                created_at,updated_at,completed_at
         FROM maintenance_jobs WHERE scope_id=?1
         ORDER BY created_at DESC,job_id DESC LIMIT ?2",
    )?;
    let rows = statement.query_map(rusqlite::params![scope_id, limit as i64], |row| {
        Ok(raw_job_row(row))
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row??);
    }
    Ok(out)
}

fn raw_job_row(row: &rusqlite::Row<'_>) -> Result<MaintenanceJob, LkeError> {
    let params_json: String = row.get(10)?;
    let result_json: Option<String> = row.get(11)?;
    Ok(MaintenanceJob {
        id: row.get(0)?,
        scope_id: row.get(1)?,
        kind: row.get(2)?,
        state: row.get(3)?,
        batch_size: row.get(4)?,
        progress_done: row.get(5)?,
        progress_total: row.get(6)?,
        cancel_requested: row.get::<_, i64>(7)? != 0,
        resource_override: row.get::<_, i64>(8)? != 0,
        defer_reason: row.get(9)?,
        params: serde_json::from_str(&params_json)?,
        result: match result_json {
            Some(text) => Some(serde_json::from_str(&text)?),
            None => None,
        },
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
        completed_at: row.get(14)?,
    })
}

pub fn get_maintenance_job(
    p: &DataPaths,
    scope_id: &str,
    job_id: &str,
) -> Result<MaintenanceJob, LkeError> {
    let connection = open(&p.database())?;
    let row = connection
        .query_row(
            "SELECT job_id,scope_id,kind,state,batch_size,progress_done,progress_total,
                    cancel_requested,resource_override,defer_reason,params_json,result_json,
                    created_at,updated_at,completed_at
             FROM maintenance_jobs WHERE scope_id=?1 AND job_id=?2",
            rusqlite::params![scope_id, job_id],
            |row| Ok(raw_job_row(row)),
        )
        .optional()?
        .ok_or_else(|| LkeError::NotFound("maintenance job not found".into()))??;
    Ok(row)
}

pub fn cancel_maintenance_job_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    job_id: &str,
) -> Result<MaintenanceJob, LkeError> {
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let state: Option<String> = transaction
        .query_row(
            "SELECT state FROM maintenance_jobs WHERE scope_id=?1 AND job_id=?2",
            rusqlite::params![scope_id, job_id],
            |row| row.get(0),
        )
        .optional()?;
    let state = state.ok_or_else(|| LkeError::NotFound("maintenance job not found".into()))?;
    if matches!(state.as_str(), "completed" | "cancelled" | "failed") {
        return Err(LkeError::Conflict(
            "maintenance job is already finished".into(),
        ));
    }
    let at = now()?;
    if state == "queued" || state == "deferred" || state == "paused" {
        transaction.execute(
            "UPDATE maintenance_jobs
             SET state='cancelled',cancel_requested=1,updated_at=?3,completed_at=?3
             WHERE scope_id=?1 AND job_id=?2",
            rusqlite::params![scope_id, job_id, at],
        )?;
    } else {
        transaction.execute(
            "UPDATE maintenance_jobs
             SET cancel_requested=1,updated_at=?3
             WHERE scope_id=?1 AND job_id=?2",
            rusqlite::params![scope_id, job_id, at],
        )?;
    }
    audit(
        &transaction,
        scope_id,
        "maintenance.job.cancel",
        job_id,
        at,
        &serde_json::json!({"previous_state":state}).to_string(),
    )?;
    transaction.commit()?;
    get_maintenance_job(p, scope_id, job_id)
}

pub fn run_maintenance_job_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    job_id: &str,
    resource_override: bool,
) -> Result<MaintenanceJob, LkeError> {
    let mut job = get_maintenance_job(p, scope_id, job_id)?;
    if !matches!(job.state.as_str(), "queued" | "paused" | "deferred") {
        return Err(LkeError::Conflict(
            "maintenance job is not runnable from its current state".into(),
        ));
    }
    let policy = probe_resource_policy(p, resource_override || job.resource_override)?;
    if !policy.allow_heavy_work && job.kind != "inventory" {
        let at = now()?;
        let connection = open(&p.database())?;
        connection.execute(
            "UPDATE maintenance_jobs
             SET state='deferred',defer_reason=?3,updated_at=?4,resource_override=?5
             WHERE scope_id=?1 AND job_id=?2",
            rusqlite::params![
                scope_id,
                job_id,
                policy.reasons.join("; "),
                at,
                (resource_override || job.resource_override) as i64
            ],
        )?;
        return get_maintenance_job(p, scope_id, job_id);
    }

    let at = now()?;
    {
        let connection = open(&p.database())?;
        connection.execute(
            "UPDATE maintenance_jobs
             SET state='running',defer_reason=NULL,updated_at=?3,resource_override=?4
             WHERE scope_id=?1 AND job_id=?2",
            rusqlite::params![
                scope_id,
                job_id,
                at,
                (resource_override || job.resource_override) as i64
            ],
        )?;
    }

    let result = match job.kind.as_str() {
        "inventory" => Ok(serde_json::json!({
            "limits":inventory_maintenance_limits(),
            "resource_policy":policy
        })),
        "noop_probe" => {
            // Bounded no-op batches with cancel checks.
            let total = job.batch_size.min(20);
            for done in 1..=total {
                if cancel_requested(p, scope_id, job_id)? {
                    mark_cancelled(p, scope_id, job_id, done, total)?;
                    return get_maintenance_job(p, scope_id, job_id);
                }
                update_progress(p, scope_id, job_id, done, total)?;
            }
            Ok(serde_json::json!({
                "probed_batches":total,
                "resource_policy":policy
            }))
        }
        "retention_apply" => run_retention_batches(p, &mut job, &policy),
        other => Err(LkeError::Input(format!("unsupported job kind {other}"))),
    };

    match result {
        Ok(value) => {
            let completed_at = now()?;
            let connection = open(&p.database())?;
            connection.execute(
                "UPDATE maintenance_jobs
                 SET state='completed',result_json=?3,progress_done=CASE WHEN progress_total>0 THEN progress_total ELSE progress_done END,
                     updated_at=?4,completed_at=?4
                 WHERE scope_id=?1 AND job_id=?2",
                rusqlite::params![scope_id, job_id, value.to_string(), completed_at],
            )?;
            let mut connection = open(&p.database())?;
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            audit(
                &tx,
                scope_id,
                "maintenance.job.complete",
                job_id,
                completed_at,
                &serde_json::json!({"kind":job.kind}).to_string(),
            )?;
            tx.commit()?;
        }
        Err(error) => {
            let failed_at = now()?;
            let connection = open(&p.database())?;
            connection.execute(
                "UPDATE maintenance_jobs
                 SET state='failed',result_json=?3,updated_at=?4,completed_at=?4
                 WHERE scope_id=?1 AND job_id=?2",
                rusqlite::params![
                    scope_id,
                    job_id,
                    serde_json::json!({"error":error.to_string()}).to_string(),
                    failed_at
                ],
            )?;
        }
    }
    get_maintenance_job(p, scope_id, job_id)
}

fn run_retention_batches(
    p: &DataPaths,
    job: &mut MaintenanceJob,
    policy: &ResourcePolicySnapshot,
) -> Result<serde_json::Value, LkeError> {
    let plan_id = job
        .params
        .get("retention_plan_id")
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty());
    let expected_hash = job
        .params
        .get("expected_hash")
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty());
    if let (Some(plan_id), Some(expected_hash)) = (plan_id, expected_hash) {
        if cancel_requested(p, &job.scope_id, &job.id)? {
            mark_cancelled(p, &job.scope_id, &job.id, 0, 1)?;
            return Err(LkeError::Conflict("maintenance job cancelled".into()));
        }
        update_progress(p, &job.scope_id, &job.id, 0, 1)?;
        let applied =
            apply_retention_plan_after_dashboard_auth(p, &job.scope_id, plan_id, expected_hash)?;
        update_progress(p, &job.scope_id, &job.id, 1, 1)?;
        return Ok(serde_json::json!({
            "mode":"apply_existing_plan",
            "result":applied,
            "resource_policy":policy
        }));
    }
    let older_than_days = job
        .params
        .get("older_than_days")
        .and_then(|v| v.as_i64())
        .unwrap_or(365);
    let keep_revisions = job
        .params
        .get("keep_revisions")
        .and_then(|v| v.as_i64())
        .unwrap_or(5);
    let mut batches = Vec::new();
    let mut batch_index = 0_i64;
    loop {
        if cancel_requested(p, &job.scope_id, &job.id)? {
            mark_cancelled(
                p,
                &job.scope_id,
                &job.id,
                batch_index,
                batch_index.saturating_add(1),
            )?;
            return Ok(serde_json::json!({
                "mode":"preview_and_apply_loop",
                "cancelled":true,
                "batches":batches,
                "resource_policy":policy
            }));
        }
        let plan =
            propose_retention_plan_after_dashboard_auth(p, &job.scope_id, older_than_days, keep_revisions)?;
        if plan.candidate_count == 0 {
            update_progress(p, &job.scope_id, &job.id, batch_index, batch_index)?;
            break;
        }
        batch_index += 1;
        update_progress(
            p,
            &job.scope_id,
            &job.id,
            batch_index.saturating_sub(1),
            batch_index,
        )?;
        let applied = apply_retention_plan_after_dashboard_auth(
            p,
            &job.scope_id,
            &plan.id,
            &plan.expected_hash,
        )?;
        batches.push(serde_json::json!({
            "plan_id":plan.id,
            "deleted_revisions":applied.deleted_revisions,
            "deleted_evidence":applied.deleted_evidence,
            "backup_file":applied.backup_file
        }));
        update_progress(p, &job.scope_id, &job.id, batch_index, batch_index)?;
        // Bound automatic looping; owner restarts for more.
        if !plan.truncated || batch_index >= 5 {
            break;
        }
        // Re-check resources between batches unless override was set.
        let refreshed = probe_resource_policy(p, job.resource_override)?;
        if !refreshed.allow_heavy_work {
            return Ok(serde_json::json!({
                "mode":"preview_and_apply_loop",
                "paused_for_resources":true,
                "defer_reason":refreshed.reasons,
                "batches":batches,
                "resource_policy":refreshed
            }));
        }
    }
    Ok(serde_json::json!({
        "mode":"preview_and_apply_loop",
        "batches":batches,
        "resource_policy":policy
    }))
}

fn cancel_requested(p: &DataPaths, scope_id: &str, job_id: &str) -> Result<bool, LkeError> {
    let connection = open(&p.database())?;
    let flag: i64 = connection.query_row(
        "SELECT cancel_requested FROM maintenance_jobs WHERE scope_id=?1 AND job_id=?2",
        rusqlite::params![scope_id, job_id],
        |row| row.get(0),
    )?;
    Ok(flag != 0)
}

fn update_progress(
    p: &DataPaths,
    scope_id: &str,
    job_id: &str,
    done: i64,
    total: i64,
) -> Result<(), LkeError> {
    let connection = open(&p.database())?;
    connection.execute(
        "UPDATE maintenance_jobs
         SET progress_done=?3,progress_total=?4,updated_at=?5
         WHERE scope_id=?1 AND job_id=?2",
        rusqlite::params![scope_id, job_id, done, total, now()?],
    )?;
    Ok(())
}

fn mark_cancelled(
    p: &DataPaths,
    scope_id: &str,
    job_id: &str,
    done: i64,
    total: i64,
) -> Result<(), LkeError> {
    let at = now()?;
    let connection = open(&p.database())?;
    connection.execute(
        "UPDATE maintenance_jobs
         SET state='cancelled',progress_done=?3,progress_total=?4,updated_at=?5,completed_at=?5
         WHERE scope_id=?1 AND job_id=?2",
        rusqlite::params![scope_id, job_id, done, total, at],
    )?;
    Ok(())
}
