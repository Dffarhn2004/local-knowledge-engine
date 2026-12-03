//! Owner-only Markdown workspace. Notes are not agent memories and never enter MCP retrieval.
use super::db::{audit, check_quota, now, open, sensitive, sha};
use super::ops::backup;
use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const MAX_NOTES: i64 = 20_000;
const MAX_LINKS: usize = 64;

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceNote {
    pub id: String,
    pub scope_id: String,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub state: String,
    pub revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Serialize)]
pub struct NotePage {
    pub notes: Vec<NoteSummary>,
    pub total: i64,
    pub next_offset: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct NoteSummary {
    pub id: String,
    pub title: String,
    pub state: String,
    pub revision: i64,
    pub updated_at: i64,
}

#[derive(Debug, Serialize)]
pub struct WorkspaceLink {
    pub raw_target: String,
    pub target_kind: Option<String>,
    pub target_id: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct NoteBacklink {
    pub id: String,
    pub title: String,
    pub raw_target: String,
}

#[derive(Debug, Serialize)]
pub struct NoteDetail {
    pub note: WorkspaceNote,
    pub links: Vec<WorkspaceLink>,
    pub backlinks: Vec<NoteBacklink>,
    pub revisions: Vec<(i64, String, i64)>,
}

#[derive(Debug, Serialize)]
pub struct NoteGraph {
    pub nodes: Vec<(String, String, String)>,
    pub edges: Vec<(String, String)>,
    pub total: i64,
    pub truncated: bool,
}

pub(super) fn check_scope(connection: &Connection, scope: &str) -> Result<(), LkeError> {
    if scope.is_empty() || scope.len() > 128 {
        return Err(LkeError::Input("invalid note scope".into()));
    }
    let plane: Option<String> = connection.query_row(
        "SELECT plane FROM scopes WHERE id=?1", [scope], |r| r.get(0),
    ).optional()?;
    match plane.as_deref() {
        Some("personal" | "project") => Ok(()),
        _ => Err(LkeError::NotFound("scope not found".into())),
    }
}

fn validate(title: &str, body: &str, tags: &[String]) -> Result<(), LkeError> {
    if title.trim().is_empty() || title.len() > 512 || title.chars().any(|c| c.is_control() || matches!(c, '[' | ']'))
        || body.len() > 16_384 || body.contains('\0') || sensitive(title) || sensitive(body)
        || tags.len() > 16 || tags.iter().any(|t| t.trim().is_empty() || t.len() > 40
            || t.chars().any(|c| c.is_control() || matches!(c, ',' | '[' | ']')) || sensitive(t))
    {
        return Err(LkeError::Input("invalid or sensitive note content".into()));
    }
    Ok(())
}

fn note_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<WorkspaceNote> {
    let tags: String = r.get(4)?;
    let tags = serde_json::from_str(&tags).map_err(|e| rusqlite::Error::FromSqlConversionFailure(
        4, rusqlite::types::Type::Text, Box::new(e)
    ))?;
    Ok(WorkspaceNote {
        id: r.get(0)?, scope_id: r.get(1)?, title: r.get(2)?, body: r.get(3)?,
        tags, state: r.get(5)?, revision: r.get(6)?, created_at: r.get(7)?, updated_at: r.get(8)?,
    })
}

const NOTE_COLUMNS: &str = "id,scope_id,title,body,tags_json,state,revision,created_at,updated_at";

pub(super) fn read_note(connection: &Connection, scope: &str, id: &str) -> Result<WorkspaceNote, LkeError> {
    connection.query_row(
        &format!("SELECT {NOTE_COLUMNS} FROM workspace_notes WHERE scope_id=?1 AND id=?2"),
        params![scope, id], note_row,
    ).optional()?.ok_or_else(|| LkeError::NotFound("note not found in scope".into()))
}

fn link_tokens(body: &str) -> Result<BTreeSet<String>, LkeError> {
    let mut found = BTreeSet::new();
    let mut rest = body;
    while let Some(start) = rest.find("[[") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find("]]") else { break };
        if let Some(inner) = rest[..end].find("[[") {
            rest = &rest[inner..];
            continue;
        }
        let target = rest[..end].split('|').next().unwrap_or("").trim();
        if target.len() > 200 || target.chars().any(|c| c.is_control() || matches!(c, '[' | ']')) {
            return Err(LkeError::Input("invalid internal note link".into()));
        }
        if !target.is_empty() {
            found.insert(target.to_owned());
            if found.len() > MAX_LINKS { return Err(LkeError::Quota("note link limit reached".into())); }
        }
        rest = &rest[end + 2..];
    }
    Ok(found)
}

fn resolve_link(t: &Transaction<'_>, scope: &str, raw: &str, source: &str) -> Result<(Option<String>, Option<String>), LkeError> {
    // Existing link IDs survive a target rename when the source text is otherwise unchanged.
    let old: Option<(Option<String>, Option<String>)> = t.query_row(
        "SELECT target_kind,target_id FROM workspace_links WHERE scope_id=?1 AND source_id=?2 AND raw_target=?3",
        params![scope, source, raw], |r| Ok((r.get(0)?, r.get(1)?)),
    ).optional()?;
    if let Some((Some(kind), Some(id))) = old {
        if target_exists(t, scope, &kind, &id)? { return Ok((Some(kind), Some(id))); }
    }
    let base = raw.split(['#', '^']).next().unwrap_or(raw);
    if base.is_empty() && (raw.starts_with('#') || raw.starts_with('^')) {
        return Ok((Some("note".into()), Some(source.into())));
    }
    for (prefix, kind) in [("note:", "note"), ("memory:", "memory")] {
        if let Some(id) = base.strip_prefix(prefix) {
            if target_exists(t, scope, kind, id)? { return Ok((Some(kind.into()), Some(id.into()))); }
            return Ok((None, None));
        }
    }
    let filename = base.rsplit('/').next().unwrap_or(base);
    let title = filename.strip_suffix(".md").unwrap_or(filename);
    let note: Option<String> = t.query_row(
        "SELECT id FROM workspace_notes WHERE scope_id=?1 AND title=?2 COLLATE NOCASE AND state='draft'",
        params![scope, title], |r| r.get(0),
    ).optional()?;
    let mut memory_stmt = t.prepare(
        "SELECT n.id FROM nodes n JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
         WHERE n.scope_id=?1 AND r.title=?2 COLLATE NOCASE AND r.state IN('active','draft','disputed') LIMIT 2")?;
    let memories = memory_stmt.query_map(params![scope, title], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    if memories.len() > 1 { return Ok((None, None)); }
    let memory = memories.into_iter().next();
    match (note, memory) {
        (Some(id), None) => Ok((Some("note".into()), Some(id))),
        (None, Some(id)) => Ok((Some("memory".into()), Some(id))),
        _ => Ok((None, None)), // missing or ambiguous; show as unresolved
    }
}

fn target_exists(t: &Transaction<'_>, scope: &str, kind: &str, id: &str) -> Result<bool, LkeError> {
    let sql = match kind {
        "note" => "SELECT EXISTS(SELECT 1 FROM workspace_notes WHERE scope_id=?1 AND id=?2)",
        "memory" => "SELECT EXISTS(SELECT 1 FROM nodes WHERE scope_id=?1 AND id=?2)",
        _ => return Ok(false),
    };
    Ok(t.query_row(sql, params![scope, id], |r| r.get::<_, i64>(0))? == 1)
}

fn refresh_links(t: &Transaction<'_>, scope: &str, id: &str, body: &str) -> Result<(), LkeError> {
    let mut resolved = Vec::new();
    for raw in link_tokens(body)? {
        let (kind, target) = resolve_link(t, scope, &raw, id)?;
        resolved.push((raw, kind, target));
    }
    t.execute("DELETE FROM workspace_links WHERE scope_id=?1 AND source_id=?2", params![scope, id])?;
    for (raw, kind, target) in resolved {
        t.execute("INSERT INTO workspace_links(scope_id,source_id,raw_target,target_kind,target_id) VALUES(?1,?2,?3,?4,?5)",
            params![scope, id, raw, kind, target])?;
    }
    Ok(())
}

fn resolve_new_note_mentions(t: &Transaction<'_>, scope: &str, id: &str, title: &str) -> Result<(), LkeError> {
    let memory: i64 = t.query_row(
        "SELECT count(*) FROM nodes n JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
         WHERE n.scope_id=?1 AND r.title=?2 COLLATE NOCASE AND r.state IN('active','draft','disputed')",
        params![scope, title], |r| r.get(0),
    )?;
    if memory == 0 {
        t.execute("UPDATE workspace_links SET target_kind='note',target_id=?3 WHERE scope_id=?1 AND target_kind IS NULL AND raw_target=?2 COLLATE NOCASE",
            params![scope, title, id])?;
    }
    Ok(())
}

pub fn create_note(p: &DataPaths, scope: &str, title: &str, body: &str, tags: &[String]) -> Result<WorkspaceNote, LkeError> {
    validate(title, body, tags)?;
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_scope(&t, scope)?;
    let count: i64 = t.query_row("SELECT count(*) FROM workspace_notes WHERE scope_id=?1", [scope], |r| r.get(0))?;
    if count >= MAX_NOTES { return Err(LkeError::Quota("scope note limit reached".into())); }
    check_quota(&t, scope, title.len() + body.len() + 1024, false)?;
    let exists: i64 = t.query_row("SELECT EXISTS(SELECT 1 FROM workspace_notes WHERE scope_id=?1 AND title=?2 COLLATE NOCASE)",
        params![scope, title.trim()], |r| r.get(0))?;
    if exists != 0 { return Err(LkeError::Conflict("note title already exists in scope".into())); }
    let id = Uuid::new_v4().to_string();
    let at = now()?;
    let tags_json = serde_json::to_string(tags)?;
    t.execute("INSERT INTO workspace_notes VALUES(?1,?2,?3,?4,?5,'draft',1,?6,?6)",
        params![id, scope, title.trim(), body, tags_json, at])?;
    t.execute("INSERT INTO workspace_note_revisions VALUES(?1,?2,1,?3,?4,?5,'draft',?6)",
        params![scope, id, title.trim(), body, tags_json, at])?;
    refresh_links(&t, scope, &id, body)?;
    resolve_new_note_mentions(&t, scope, &id, title.trim())?;
    audit(&t, scope, "workspace_note_created", &id, at, "{}")?;
    t.commit()?;
    read_note(&c, scope, &id)
}

pub fn save_note(p: &DataPaths, scope: &str, id: &str, expected: i64, title: &str, body: &str, tags: &[String]) -> Result<WorkspaceNote, LkeError> {
    validate(title, body, tags)?;
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_scope(&t, scope)?;
    let previous = read_note(&t, scope, id)?;
    if previous.revision != expected { return Err(LkeError::Conflict("note changed; reload before saving".into())); }
    if previous.state == "archived" { return Err(LkeError::Conflict("restore note before editing".into())); }
    check_quota(&t, scope, title.len() + body.len() + 1024, false)?;
    let duplicate: i64 = t.query_row("SELECT EXISTS(SELECT 1 FROM workspace_notes WHERE scope_id=?1 AND title=?2 COLLATE NOCASE AND id<>?3)",
        params![scope, title.trim(), id], |r| r.get(0))?;
    if duplicate != 0 { return Err(LkeError::Conflict("note title already exists in scope".into())); }
    let at = now()?;
    let tags_json = serde_json::to_string(tags)?;
    t.execute("UPDATE workspace_notes SET title=?3,body=?4,tags_json=?5,revision=revision+1,updated_at=?6 WHERE scope_id=?1 AND id=?2",
        params![scope, id, title.trim(), body, tags_json, at])?;
    t.execute("INSERT INTO workspace_note_revisions VALUES(?1,?2,?3,?4,?5,?6,'draft',?7)",
        params![scope, id, expected + 1, title.trim(), body, tags_json, at])?;
    refresh_links(&t, scope, id, body)?;
    resolve_new_note_mentions(&t, scope, id, title.trim())?;
    audit(&t, scope, "workspace_note_saved", id, at, "{}")?;
    t.commit()?;
    read_note(&c, scope, id)
}

pub fn set_note_archived(p: &DataPaths, scope: &str, id: &str, expected: i64, archived: bool) -> Result<WorkspaceNote, LkeError> {
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_scope(&t, scope)?;
    let old = read_note(&t, scope, id)?;
    if old.revision != expected { return Err(LkeError::Conflict("note changed; reload before updating".into())); }
    let state = if archived { "archived" } else { "draft" };
    if old.state == state { return Err(LkeError::Conflict("note already has this state".into())); }
    check_quota(&t, scope, old.title.len() + old.body.len() + 1024, false)?;
    let at = now()?;
    t.execute("UPDATE workspace_notes SET state=?3,revision=revision+1,updated_at=?4 WHERE scope_id=?1 AND id=?2",
        params![scope, id, state, at])?;
    t.execute("INSERT INTO workspace_note_revisions VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![scope, id, expected + 1, old.title, old.body, serde_json::to_string(&old.tags)?, state, at])?;
    audit(&t, scope, if archived { "workspace_note_archived" } else { "workspace_note_restored" }, id, at, "{}")?;
    t.commit()?;
    read_note(&c, scope, id)
}

pub fn list_notes(p: &DataPaths, scope: &str, query: &str, offset: usize, limit: usize) -> Result<NotePage, LkeError> {
    if query.len() > 200 || query.contains('\0') || offset > 1_000_000 || !(1..=50).contains(&limit) {
        return Err(LkeError::Input("invalid note list request".into()));
    }
    let c = open(&p.database())?;
    check_scope(&c, scope)?;
    let pattern = format!("%{}%", query.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let total: i64 = c.query_row("SELECT count(*) FROM workspace_notes WHERE scope_id=?1 AND (?2='' OR title LIKE ?3 ESCAPE '\\' OR body LIKE ?3 ESCAPE '\\' OR tags_json LIKE ?3 ESCAPE '\\')",
        params![scope, query.trim(), pattern], |r| r.get(0))?;
    let mut stmt = c.prepare("SELECT id,title,state,revision,updated_at FROM workspace_notes WHERE scope_id=?1 AND (?2='' OR title LIKE ?3 ESCAPE '\\' OR body LIKE ?3 ESCAPE '\\' OR tags_json LIKE ?3 ESCAPE '\\') ORDER BY updated_at DESC,id LIMIT ?4 OFFSET ?5")?;
    let notes = stmt.query_map(params![scope, query.trim(), pattern, limit as i64, offset as i64], |r| Ok(NoteSummary {
        id: r.get(0)?, title: r.get(1)?, state: r.get(2)?, revision: r.get(3)?, updated_at: r.get(4)?,
    }))?.collect::<Result<Vec<_>, _>>()?;
    let end = offset.saturating_add(notes.len());
    Ok(NotePage { notes, total, next_offset: ((end as i64) < total).then_some(end) })
}

pub fn note_detail(p: &DataPaths, scope: &str, id: &str) -> Result<NoteDetail, LkeError> {
    let c = open(&p.database())?;
    check_scope(&c, scope)?;
    let note = read_note(&c, scope, id)?;
    let mut stmt = c.prepare(
        "SELECT l.raw_target,l.target_kind,l.target_id,
          CASE l.target_kind WHEN 'note' THEN (SELECT title FROM workspace_notes WHERE scope_id=l.scope_id AND id=l.target_id)
          WHEN 'memory' THEN (SELECT title FROM node_revisions WHERE scope_id=l.scope_id AND node_id=l.target_id AND is_current=1) END
         FROM workspace_links l WHERE l.scope_id=?1 AND l.source_id=?2 ORDER BY l.raw_target LIMIT 64")?;
    let links = stmt.query_map(params![scope, id], |r| Ok(WorkspaceLink {
        raw_target: r.get(0)?, target_kind: r.get(1)?, target_id: r.get(2)?, title: r.get(3)?,
    }))?.collect::<Result<Vec<_>, _>>()?;
    let mut stmt = c.prepare("SELECT n.id,n.title,l.raw_target FROM workspace_links l JOIN workspace_notes n
        ON n.scope_id=l.scope_id AND n.id=l.source_id WHERE l.scope_id=?1 AND l.target_kind='note' AND l.target_id=?2 ORDER BY n.title LIMIT 100")?;
    let backlinks = stmt.query_map(params![scope, id], |r| Ok(NoteBacklink {
        id: r.get(0)?, title: r.get(1)?, raw_target: r.get(2)?,
    }))?.collect::<Result<Vec<_>, _>>()?;
    let mut stmt = c.prepare("SELECT revision,title,created_at FROM workspace_note_revisions WHERE scope_id=?1 AND note_id=?2 ORDER BY revision DESC LIMIT 10")?;
    let revisions = stmt.query_map(params![scope, id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?;
    Ok(NoteDetail { note, links, backlinks, revisions })
}

pub fn note_suggestions(p: &DataPaths, scope: &str, query: &str) -> Result<Vec<(String, String, String)>, LkeError> {
    if query.len() > 100 || query.contains('\0') { return Err(LkeError::Input("invalid link query".into())); }
    let c = open(&p.database())?;
    check_scope(&c, scope)?;
    let pattern = format!("%{}%", query.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let mut stmt = c.prepare("SELECT 'note',id,title FROM workspace_notes WHERE scope_id=?1 AND state='draft' AND title LIKE ?2 ESCAPE '\\'
        UNION ALL SELECT 'memory',n.id,r.title FROM nodes n JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
        WHERE n.scope_id=?1 AND r.state='active' AND r.title LIKE ?2 ESCAPE '\\' ORDER BY 3 LIMIT 20")?;
    let matches = stmt.query_map(params![scope, pattern], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(matches)
}

pub fn note_graph(p: &DataPaths, scope: &str, center: Option<&str>) -> Result<NoteGraph, LkeError> {
    let c = open(&p.database())?;
    check_scope(&c, scope)?;
    if let Some(id) = center { read_note(&c, scope, id)?; }
    let total: i64 = c.query_row("SELECT count(*) FROM workspace_notes WHERE scope_id=?1 AND state='draft'", [scope], |r| r.get(0))?;
    let mut stmt = c.prepare("SELECT id,title,state FROM workspace_notes WHERE scope_id=?1 AND state='draft'
        AND (?2 IS NULL OR id=?2 OR id IN (SELECT source_id FROM workspace_links WHERE scope_id=?1 AND target_kind='note' AND target_id=?2)
         OR id IN (SELECT target_id FROM workspace_links WHERE scope_id=?1 AND source_id=?2 AND target_kind='note'))
        ORDER BY CASE WHEN id=?2 THEN 0 ELSE 1 END,updated_at DESC,id LIMIT 200")?;
    let nodes: Vec<(String, String, String)> = stmt.query_map(params![scope, center], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    let by_id: BTreeMap<_, _> = nodes.iter().map(|(id, title, _)| (id.clone(), title)).collect();
    let mut stmt = c.prepare("SELECT source_id,target_id FROM workspace_links WHERE scope_id=?1 AND target_kind='note' AND target_id IS NOT NULL LIMIT 2001")?;
    let mut edges = Vec::new();
    let mut edge_count = 0usize;
    let mut scanned = 0usize;
    for row in stmt.query_map([scope], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (source, target) = row?;
        scanned += 1;
        if by_id.contains_key(&source) && by_id.contains_key(&target) {
            edge_count += 1;
            if edges.len() < 400 { edges.push((source, target)); }
        }
    }
    let truncated = nodes.len() >= 200 || (center.is_none() && total > nodes.len() as i64)
        || edge_count > edges.len() || scanned >= 2001;
    Ok(NoteGraph { nodes, edges, total, truncated })
}

pub(super) fn export_filename(note: &WorkspaceNote) -> String {
    let title = note.title.trim();
    let reserved = ["CON", "PRN", "AUX", "NUL"];
    let first = title.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = (first.starts_with("COM") || first.starts_with("LPT"))
        && first.len() == 4 && first.as_bytes()[3].is_ascii_digit() && first.as_bytes()[3] != b'0';
    let safe = title.len() <= 100 && !title.starts_with('.') && !title.ends_with('.') && !title.ends_with(' ')
        && !title.chars().any(|c| c.is_control() || "<>:\"/\\|?*#^".contains(c))
        && !reserved.contains(&first.as_str()) && !device;
    if safe { return title.to_owned(); }
    let slug: String = title.chars().take(60).map(|c| if c.is_alphanumeric() || c == '-' { c } else { '-' }).collect();
    format!("note-{slug}-{}", note.id)
}

pub(super) fn export_links(body: &str, links: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(start) = rest.find("[[") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]" ) else { out.push_str(&rest[start..]); return out };
        let token = &after[..end];
        let (raw, alias) = token.split_once('|').map_or((token, None), |(a, b)| (a, Some(b)));
        if let Some(file) = links.get(raw.trim()) {
            out.push_str("[["); out.push_str(file); out.push('|'); out.push_str(alias.unwrap_or(raw.trim())); out.push_str("]]");
        } else {
            out.push_str("[["); out.push_str(token); out.push_str("]]");
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

/// Explicit, one-way export to a new directory under an existing, real parent folder.
/// SQLite stays authoritative; this never touches an existing vault or source file.
pub fn export_note_vault(p: &DataPaths, scope: &str, parent: &Path) -> Result<(PathBuf, usize), LkeError> {
    let metadata = std::fs::symlink_metadata(parent)?;
    if !metadata.file_type().is_dir() {
        return Err(LkeError::Input("export parent must be a real directory".into()));
    }
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Deferred)?;
    check_scope(&t, scope)?;
    let mut stmt = t.prepare(&format!("SELECT {NOTE_COLUMNS} FROM workspace_notes WHERE scope_id=?1 AND state='draft' ORDER BY id LIMIT 501"))?;
    let notes = stmt.query_map([scope], note_row)?.collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    if notes.len() > 500 { return Err(LkeError::Quota("export limited to 500 notes at a time".into())); }
    let mut names = BTreeMap::new();
    let mut used = BTreeSet::new();
    for note in &notes {
        let base = export_filename(note);
        let name = if used.insert(base.to_lowercase()) { base } else { format!("{base}-{}", note.id) };
        names.insert(note.id.clone(), name);
    }
    let mut files = Vec::new();
    let mut total_bytes = 0usize;
    for note in &notes {
        let mut links = BTreeMap::new();
        let mut stmt = t.prepare("SELECT raw_target,target_id FROM workspace_links WHERE scope_id=?1 AND source_id=?2 AND target_kind='note'")?;
        let rows = stmt.query_map(params![scope, note.id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (raw, target) = row?;
            if let Some(name) = names.get(&target) { links.insert(raw, name.clone()); }
        }
        let body = export_links(&note.body, &links);
        let content = format!("---\nlke_id: {}\nlke_scope: {}\naliases: [{}]\ntags: {}\n---\n\n{}\n",
            serde_json::to_string(&note.id)?, serde_json::to_string(scope)?,
            serde_json::to_string(&note.title)?, serde_json::to_string(&note.tags)?, body);
        total_bytes = total_bytes.saturating_add(content.len());
        if total_bytes > 8 * 1024 * 1024 { return Err(LkeError::Quota("export exceeds 8 MiB".into())); }
        files.push((format!("{}.md", names[&note.id]), content));
    }
    t.commit()?;
    let dest = parent.join(format!("LKE-vault-{}", Uuid::new_v4()));
    std::fs::create_dir(&dest)?;
    for (name, content) in &files {
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(dest.join(name))?;
        use std::io::Write;
        let mut file = file;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
    }
    Ok((dest, files.len()))
}

pub(super) struct ImportNote {
    pub path: String,
    pub filename: String,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct NoteImportPreview {
    pub count: usize,
    pub bytes: usize,
    pub conflicts: Vec<String>,
    pub expected_hash: String,
}

pub(super) fn collect_import_files(root: &Path, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> Result<(), LkeError> {
    if depth > 4 { return Err(LkeError::Quota("vault folder depth exceeds four".into())); }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == ".obsidian" { continue; }
        let kind = entry.file_type()?;
        if kind.is_symlink() { return Err(LkeError::Input("vault contains a symbolic link".into())); }
        if kind.is_dir() {
            collect_import_files(root, &path, depth + 1, out)?;
        } else if kind.is_file() && path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("md")) {
            if path.strip_prefix(root).map_or(true, |p| p.to_string_lossy().len() > 240) {
                return Err(LkeError::Input("vault file path too long".into()));
            }
            out.push(path);
            if out.len() > 500 { return Err(LkeError::Quota("vault import limited to 500 Markdown files".into())); }
        }
    }
    Ok(())
}

pub(super) fn parse_import_file(path: &Path, root: &Path, text: &str) -> Result<ImportNote, LkeError> {
    let relative = path.strip_prefix(root).map_err(|_| LkeError::Input("invalid vault path".into()))?;
    let filename = path.file_stem().and_then(|s| s.to_str())
        .ok_or_else(|| LkeError::Input("vault filename is not UTF-8".into()))?.to_owned();
    let mut title = filename.clone();
    let mut body = text.to_owned();
    let mut tags = Vec::new();
    // Recognize only LKE's bounded export profile. Other YAML remains inert Markdown text.
    if text.starts_with("---\nlke_id: ") {
        let end = text[4..].find("\n---\n").map(|v| v + 4)
            .ok_or_else(|| LkeError::Input("invalid LKE note frontmatter".into()))?;
        if end > 2048 { return Err(LkeError::Input("note frontmatter too long".into())); }
        for line in text[4..end].lines() {
            if let Some(v) = line.strip_prefix("aliases: ") {
                let aliases: Vec<String> = serde_json::from_str(v).map_err(|_| LkeError::Input("invalid note aliases".into()))?;
                if let Some(first) = aliases.into_iter().next() { title = first; }
            }
            if let Some(v) = line.strip_prefix("tags: ") {
                tags = serde_json::from_str(v).map_err(|_| LkeError::Input("invalid note tags".into()))?;
            }
        }
        body = text[end + 5..].trim_start_matches('\n').trim_end_matches('\n').to_owned();
    }
    validate(&title, &body, &tags)?;
    Ok(ImportNote { path: relative.to_string_lossy().replace('\\', "/"), filename, title, body, tags })
}

fn read_import(root: &Path) -> Result<(Vec<ImportNote>, usize, String), LkeError> {
    if !std::fs::symlink_metadata(root)?.file_type().is_dir() {
        return Err(LkeError::Input("vault root must be a real directory".into()));
    }
    let mut paths = Vec::new();
    collect_import_files(root, root, 0, &mut paths)?;
    paths.sort();
    let mut notes = Vec::new();
    let mut total = 0usize;
    let mut hash_input = Vec::new();
    for path in paths {
        let bytes = std::fs::read(&path)?;
        total = total.saturating_add(bytes.len());
        if bytes.len() > 20 * 1024 || total > 8 * 1024 * 1024 {
            return Err(LkeError::Quota("vault import exceeds note or total byte limit".into()));
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| LkeError::Input("vault note must be UTF-8".into()))?;
        let note = parse_import_file(&path, root, text)?;
        hash_input.extend_from_slice(note.path.as_bytes());
        hash_input.push(0);
        hash_input.extend_from_slice(&bytes);
        hash_input.push(0);
        notes.push(note);
    }
    Ok((notes, total, sha(&hash_input)))
}

fn import_conflicts(c: &Connection, scope: &str, notes: &[ImportNote]) -> Result<Vec<String>, LkeError> {
    let mut conflicts = Vec::new();
    let mut titles = BTreeSet::new();
    let mut filenames = BTreeSet::new();
    for note in notes {
        let key = note.title.to_lowercase();
        let existing: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM workspace_notes WHERE scope_id=?1 AND title=?2 COLLATE NOCASE)",
            params![scope, note.title], |r| r.get(0),
        )?;
        let unique_title = titles.insert(key);
        let unique_filename = filenames.insert(note.filename.to_lowercase());
        if existing || !unique_title || !unique_filename {
            conflicts.push(note.path.clone());
        }
    }
    Ok(conflicts)
}

pub fn preview_note_import(p: &DataPaths, scope: &str, root: &Path) -> Result<NoteImportPreview, LkeError> {
    let (notes, bytes, expected_hash) = read_import(root)?;
    let c = open(&p.database())?;
    check_scope(&c, scope)?;
    let conflicts = import_conflicts(&c, scope, &notes)?;
    Ok(NoteImportPreview { count: notes.len(), bytes, conflicts, expected_hash })
}

pub fn apply_note_import(p: &DataPaths, scope: &str, root: &Path, expected_hash: &str) -> Result<(usize, PathBuf), LkeError> {
    let (mut notes, _bytes, hash) = read_import(root)?;
    if hash != expected_hash || expected_hash.len() != 64 {
        return Err(LkeError::Conflict("vault changed since preview".into()));
    }
    if notes.is_empty() { return Err(LkeError::Input("vault contains no Markdown notes".into())); }
    let c = open(&p.database())?;
    check_scope(&c, scope)?;
    if !import_conflicts(&c, scope, &notes)?.is_empty() {
        return Err(LkeError::Conflict("vault titles conflict with existing notes; re-run preview".into()));
    }
    drop(c);
    let backup_target = p.backups.join(format!("lke-before-note-import-{}.sqlite3", Uuid::new_v4()));
    let backup_name = backup_target.to_str().ok_or_else(|| LkeError::Input("invalid backup path".into()))?;
    let backup_path = backup(p, Some(backup_name))?;
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_scope(&t, scope)?;
    let current_count: i64 = t.query_row("SELECT count(*) FROM workspace_notes WHERE scope_id=?1", [scope], |r| r.get(0))?;
    if current_count + notes.len() as i64 > MAX_NOTES { return Err(LkeError::Quota("scope note limit reached".into())); }
    if !import_conflicts(&t, scope, &notes)?.is_empty() {
        return Err(LkeError::Conflict("scope changed after import preview; retry".into()));
    }
    let mut names = BTreeMap::new();
    for note in &notes {
        let id = Uuid::new_v4().to_string();
        names.insert(note.filename.clone(), id.clone());
        if let Some((relative, _)) = note.path.rsplit_once('.') {
            names.insert(relative.to_owned(), id);
        }
    }
    let map: BTreeMap<_, _> = names.iter().map(|(file, id)| (file.clone(), format!("note:{id}"))).collect();
    for note in &mut notes {
        note.body = export_links(&note.body, &map);
        validate(&note.title, &note.body, &note.tags)?;
    }
    let estimated = notes.iter().map(|note| 2 * (note.title.len() + note.body.len() + note.tags.iter().map(String::len).sum::<usize>() + 512))
        .sum::<usize>();
    check_quota(&t, scope, estimated, false)?;
    let at = now()?;
    for note in &mut notes {
        let id = names[&note.filename].clone();
        let tags_json = serde_json::to_string(&note.tags)?;
        t.execute("INSERT INTO workspace_notes VALUES(?1,?2,?3,?4,?5,'draft',1,?6,?6)",
            params![id, scope, note.title, note.body, tags_json, at])?;
        t.execute("INSERT INTO workspace_note_revisions VALUES(?1,?2,1,?3,?4,?5,'draft',?6)",
            params![scope, id, note.title, note.body, tags_json, at])?;
    }
    for note in &notes {
        refresh_links(&t, scope, &names[&note.filename], &note.body)?;
    }
    for note in &notes {
        resolve_new_note_mentions(&t, scope, &names[&note.filename], &note.title)?;
    }
    audit(&t, scope, "workspace_vault_imported", scope, at,
        &serde_json::json!({"count":notes.len(),"expected_hash":hash}).to_string())?;
    t.commit()?;
    Ok((notes.len(), backup_path))
}
