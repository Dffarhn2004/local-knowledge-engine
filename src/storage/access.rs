use super::db::{audit, canonical_root, now, open, sensitive, sha};
use super::types::*;
use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{OptionalExtension, TransactionBehavior};
use std::path::Path;
use uuid::Uuid;

pub(crate) const MAX_DASHBOARD_AGENTS: i64 = 100;

pub fn agent_issue(p: &DataPaths, scope: &str, name: &str) -> Result<IssuedAgent, LkeError> {
    issue_agent(p, scope, name, false, None)
}

/// Dashboard issuance: Personal or project scope only, bounded active agents, and an
/// optional read-only Master grant written in the same transaction.
pub fn agent_issue_after_dashboard_auth(
    p: &DataPaths,
    scope: &str,
    name: &str,
    master_read: bool,
) -> Result<IssuedAgent, LkeError> {
    if scope == "master" {
        return Err(LkeError::Input("choose a personal or project scope".into()));
    }
    if name.chars().any(char::is_control) || sensitive(name) {
        return Err(LkeError::Input("agent name is not allowed".into()));
    }
    issue_agent(p, scope, name, master_read, Some(MAX_DASHBOARD_AGENTS))
}

/// Registers a folder from the dashboard, or returns the project that already owns it.
pub fn project_register_after_dashboard_auth(
    p: &DataPaths,
    path: &str,
    name: Option<&str>,
) -> Result<(Project, bool), LkeError> {
    let name = name.map(str::trim).filter(|value| !value.is_empty());
    if path.trim().is_empty()
        || path.len() > 1024
        || path.contains('\0')
        || name.is_some_and(|value| {
            value.len() > 100 || value.chars().any(char::is_control) || sensitive(value)
        })
    {
        return Err(LkeError::Input("invalid project folder or name".into()));
    }
    let path = path.trim();
    if !Path::new(path).is_absolute() {
        return Err(LkeError::Input("project folder must be absolute".into()));
    }
    match project_resolve(p, path) {
        Ok(existing) => Ok((existing, false)),
        Err(LkeError::NotFound(_)) => project(p, path, name).map(|created| (created, true)),
        Err(error) => Err(error),
    }
}

fn issue_agent(
    p: &DataPaths,
    scope: &str,
    name: &str,
    master_read: bool,
    max_active: Option<i64>,
) -> Result<IssuedAgent, LkeError> {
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
    if let Some(max) = max_active {
        let active: i64 = t.query_row(
            "SELECT count(*) FROM agents WHERE revoked_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        if active >= max {
            return Err(LkeError::Quota(
                "active agent limit reached; revoke an unused agent".into(),
            ));
        }
    }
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
    if master_read && plane != "master" {
        t.execute(
            "INSERT INTO agent_grants(agent_id,scope_id,can_read,can_write,created_at)
             VALUES(?1,'master',1,0,?2)",
            rusqlite::params![id, created_at],
        )?;
        audit(&t, "master", "agent.grant_master", &id, created_at, "{}")?;
    }
    t.commit()?;
    Ok(IssuedAgent {
        agent_id: id,
        token,
    })
}

fn require_live_agent(t: &rusqlite::Transaction<'_>, agent_id: &str) -> Result<(), LkeError> {
    let revoked: Option<Option<i64>> = t
        .query_row(
            "SELECT revoked_at FROM agents WHERE agent_id=?1",
            [agent_id],
            |r| r.get(0),
        )
        .optional()?;
    match revoked {
        None => Err(LkeError::NotFound("agent not found".into())),
        Some(Some(_)) => Err(LkeError::Conflict("agent is revoked".into())),
        Some(None) => Ok(()),
    }
}

/// Owner-only: lets an existing agent read approved Master skills. Never grants Master write.
pub fn agent_grant_master_read(p: &DataPaths, agent_id: &str) -> Result<(), LkeError> {
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    require_live_agent(&t, agent_id)?;
    let created_at = now()?;
    let changed = t.execute(
        "INSERT OR IGNORE INTO agent_grants(agent_id,scope_id,can_read,can_write,created_at)
         VALUES(?1,'master',1,0,?2)",
        rusqlite::params![agent_id, created_at],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "agent already has a Master grant".into(),
        ));
    }
    audit(
        &t,
        "master",
        "agent.grant_master",
        agent_id,
        created_at,
        "{}",
    )?;
    t.commit()?;
    Ok(())
}

/// Owner-only: removes Master read while keeping the agent's other grants.
pub fn agent_revoke_master_read(p: &DataPaths, agent_id: &str) -> Result<(), LkeError> {
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    require_live_agent(&t, agent_id)?;
    let others: i64 = t.query_row(
        "SELECT count(*) FROM agent_grants WHERE agent_id=?1 AND scope_id<>'master'",
        [agent_id],
        |r| r.get(0),
    )?;
    if others == 0 {
        return Err(LkeError::Conflict(
            "Master is this agent's only grant; revoke the agent instead".into(),
        ));
    }
    let changed = t.execute(
        "DELETE FROM agent_grants WHERE agent_id=?1 AND scope_id='master'",
        [agent_id],
    )?;
    if changed != 1 {
        return Err(LkeError::NotFound("agent has no Master grant".into()));
    }
    audit(&t, "master", "agent.revoke_master", agent_id, now()?, "{}")?;
    t.commit()?;
    Ok(())
}

pub fn agent_revoke(p: &DataPaths, agent_id: &str) -> Result<(), LkeError> {
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let scope: Option<String> = t
        .query_row(
            "SELECT scope_id FROM agent_grants WHERE agent_id=?1
             ORDER BY scope_id='master',scope_id LIMIT 1",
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
