//! Owner-curated intake and project context. Inbox content never enters MCP retrieval.
use super::db::{audit, check_quota, now, open, sensitive, sha};
use super::notes::check_scope;
use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Serialize)]
pub struct InboxEntry {
    pub id: String,
    pub scope_id: String,
    pub title: String,
    pub body: String,
    pub source_ref: String,
    pub state: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Serialize)]
pub struct WorkItem {
    pub id: String,
    pub scope_id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub source_ref: String,
    pub source_inbox_id: Option<String>,
    pub linked_decision_id: Option<String>,
    pub status: String,
    pub revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ContextSelection {
    pub kind: String,
    pub id: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct ContextItem {
    pub kind: String,
    pub id: String,
    pub revision: i64,
    pub title: String,
    pub body: String,
    pub source_ref: String,
    pub status: String,
    pub trust: String,
    pub related_decision_id: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct ContextPreview {
    pub title: String,
    pub items: Vec<ContextItem>,
    pub expected_hash: String,
    pub bytes: usize,
}

#[derive(Clone, Serialize)]
pub struct ContextPack {
    pub id: String,
    pub scope_id: String,
    pub revision: i64,
    pub published_at: i64,
    pub title: String,
    pub items: Vec<ContextItem>,
    pub trust: &'static str,
}

fn project(c: &Connection, scope: &str) -> Result<(), LkeError> {
    check_scope(c, scope)?;
    let plane: String = c.query_row("SELECT plane FROM scopes WHERE id=?1", [scope], |r| r.get(0))?;
    if plane != "project" { return Err(LkeError::Input("project scope required".into())); }
    Ok(())
}

fn valid(title: &str, body: &str, source: &str) -> Result<(), LkeError> {
    if title.trim().is_empty() || title.len() > 200 || body.len() > 8192 || source.len() > 1024
        || [title, body, source].iter().any(|v| v.contains('\0') || sensitive(v))
        || title.chars().any(char::is_control) || source.chars().any(char::is_control) {
        return Err(LkeError::Input("invalid or sensitive workflow content".into()));
    }
    Ok(())
}

fn inbox_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<InboxEntry> {
    Ok(InboxEntry { id:r.get(0)?, scope_id:r.get(1)?, title:r.get(2)?, body:r.get(3)?,
        source_ref:r.get(4)?, state:r.get(5)?, created_at:r.get(6)?, updated_at:r.get(7)? })
}
fn work_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<WorkItem> {
    Ok(WorkItem { id:r.get(0)?, scope_id:r.get(1)?, kind:r.get(2)?, title:r.get(3)?, body:r.get(4)?,
        source_ref:r.get(5)?, source_inbox_id:r.get(6)?, linked_decision_id:r.get(7)?, status:r.get(8)?, revision:r.get(9)?,
        created_at:r.get(10)?, updated_at:r.get(11)? })
}
const INBOX_SQL: &str = "SELECT id,scope_id,title,body,source_ref,state,created_at,updated_at FROM workspace_inbox";
const WORK_SQL: &str = "SELECT id,scope_id,kind,title,body,source_ref,source_inbox_id,linked_decision_id,status,revision,created_at,updated_at FROM workspace_work_items";

pub fn list_inbox(p: &DataPaths, scope: &str) -> Result<Vec<InboxEntry>, LkeError> {
    let c = open(&p.database())?; project(&c,scope)?;
    let mut stmt = c.prepare(&format!("{INBOX_SQL} WHERE scope_id=?1 AND state='inbox' ORDER BY created_at DESC,id DESC LIMIT 50"))?;
    let rows = stmt.query_map([scope], inbox_row)?.collect::<Result<Vec<_>,_>>()?;
    Ok(rows)
}

pub fn capture_inbox(p: &DataPaths, scope: &str, title: &str, body: &str, source: &str) -> Result<InboxEntry, LkeError> {
    valid(title,body,source)?;
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?; project(&t,scope)?;
    let count: i64 = t.query_row("SELECT count(*) FROM workspace_inbox WHERE scope_id=?1 AND state='inbox'", [scope], |r| r.get(0))?;
    if count >= 200 { return Err(LkeError::Quota("inbox limit reached".into())); }
    check_quota(&t,scope,title.len()+body.len()+source.len()+512,false)?;
    let id = Uuid::new_v4().to_string(); let at = now()?;
    t.execute("INSERT INTO workspace_inbox VALUES(?1,?2,?3,?4,?5,'inbox',?6,?6)", params![id,scope,title.trim(),body,source.trim(),at])?;
    audit(&t,scope,"workspace_inbox_captured",&id,at,"{}")?; t.commit()?;
    c.query_row(&format!("{INBOX_SQL} WHERE scope_id=?1 AND id=?2"),params![scope,id],inbox_row).map_err(Into::into)
}

pub fn dismiss_inbox(p: &DataPaths, scope: &str, id: &str) -> Result<(), LkeError> {
    let mut c=open(&p.database())?; let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?; project(&t,scope)?;
    let at=now()?;
    if t.execute("UPDATE workspace_inbox SET state='processed',updated_at=?3 WHERE scope_id=?1 AND id=?2 AND state='inbox'",params![scope,id,at])? != 1 {
        return Err(LkeError::Conflict("inbox entry is no longer available".into()));
    }
    audit(&t,scope,"workspace_inbox_dismissed",id,at,"{}")?; t.commit()?; Ok(())
}

pub fn list_work_items(p: &DataPaths, scope: &str) -> Result<Vec<WorkItem>, LkeError> {
    let c=open(&p.database())?; project(&c,scope)?;
    let mut stmt=c.prepare(&format!("{WORK_SQL} WHERE scope_id=?1 ORDER BY updated_at DESC,id DESC LIMIT 100"))?;
    let rows=stmt.query_map([scope],work_row)?.collect::<Result<Vec<_>,_>>()?; Ok(rows)
}

pub fn promote_inbox(p: &DataPaths, scope: &str, inbox_id: &str, kind: &str) -> Result<WorkItem,LkeError> {
    if !matches!(kind,"decision"|"task") { return Err(LkeError::Input("invalid work item kind".into())); }
    let mut c=open(&p.database())?; let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?; project(&t,scope)?;
    let entry=t.query_row(&format!("{INBOX_SQL} WHERE scope_id=?1 AND id=?2"),params![scope,inbox_id],inbox_row)
        .optional()?.ok_or_else(||LkeError::NotFound("inbox entry not found".into()))?;
    if entry.state!="inbox" { return Err(LkeError::Conflict("inbox entry already processed".into())); }
    let count:i64=t.query_row("SELECT count(*) FROM workspace_work_items WHERE scope_id=?1",[scope],|r|r.get(0))?;
    if count>=2000 { return Err(LkeError::Quota("work item limit reached".into())); }
    check_quota(&t,scope,entry.title.len()+entry.body.len()+entry.source_ref.len()+512,false)?;
    let id=Uuid::new_v4().to_string(); let at=now()?;
    t.execute("INSERT INTO workspace_work_items VALUES(?1,?2,?3,?4,?5,?6,?7,NULL,?8,1,?9,?9)",
        params![id,scope,kind,entry.title,entry.body,entry.source_ref,inbox_id,if kind=="decision"{"active"}else{"todo"},at])?;
    t.execute("UPDATE workspace_inbox SET state='processed',updated_at=?3 WHERE scope_id=?1 AND id=?2",params![scope,inbox_id,at])?;
    audit(&t,scope,"workspace_inbox_promoted",&id,at,"{}")?; t.commit()?;
    c.query_row(&format!("{WORK_SQL} WHERE scope_id=?1 AND id=?2"),params![scope,id],work_row).map_err(Into::into)
}

pub fn create_task_for_decision(p:&DataPaths,scope:&str,decision_id:&str,title:&str,body:&str)->Result<WorkItem,LkeError>{
    valid(title,body,"")?;
    let mut c=open(&p.database())?; let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?; project(&t,scope)?;
    let decision=t.query_row(&format!("{WORK_SQL} WHERE scope_id=?1 AND id=?2"),params![scope,decision_id],work_row)
        .optional()?.ok_or_else(||LkeError::NotFound("decision not found in project".into()))?;
    if decision.kind!="decision" || decision.status!="active" {return Err(LkeError::Input("active decision required".into()));}
    let count:i64=t.query_row("SELECT count(*) FROM workspace_work_items WHERE scope_id=?1",[scope],|r|r.get(0))?;
    if count>=2000{return Err(LkeError::Quota("work item limit reached".into()))}
    check_quota(&t,scope,title.len()+body.len()+decision.source_ref.len()+512,false)?;
    let id=Uuid::new_v4().to_string();let at=now()?;
    t.execute("INSERT INTO workspace_work_items VALUES(?1,?2,'task',?3,?4,?5,NULL,?6,'todo',1,?7,?7)",
        params![id,scope,title.trim(),body,decision.source_ref,decision_id,at])?;
    audit(&t,scope,"workspace_task_from_decision",&id,at,"{}")?;t.commit()?;
    c.query_row(&format!("{WORK_SQL} WHERE scope_id=?1 AND id=?2"),params![scope,id],work_row).map_err(Into::into)
}

pub fn update_work_item(p: &DataPaths, scope: &str, id: &str, expected: i64,
    title: &str, body: &str, status: &str) -> Result<WorkItem,LkeError> {
    valid(title,body,"")?;
    let mut c=open(&p.database())?; let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?; project(&t,scope)?;
    let old=t.query_row(&format!("{WORK_SQL} WHERE scope_id=?1 AND id=?2"),params![scope,id],work_row)
        .optional()?.ok_or_else(||LkeError::NotFound("work item not found".into()))?;
    if old.revision!=expected { return Err(LkeError::Conflict("work item changed; reload before saving".into())); }
    if (old.kind=="decision" && status!="active") || (old.kind=="task" && !matches!(status,"todo"|"doing"|"done")) {
        return Err(LkeError::Input("invalid work item status".into()));
    }
    check_quota(&t,scope,title.len()+body.len()+512,false)?;
    let at=now()?;
    t.execute("UPDATE workspace_work_items SET title=?3,body=?4,status=?5,revision=revision+1,updated_at=?6 WHERE scope_id=?1 AND id=?2",
        params![scope,id,title.trim(),body,status,at])?;
    audit(&t,scope,"workspace_work_item_updated",id,at,"{}")?; t.commit()?;
    c.query_row(&format!("{WORK_SQL} WHERE scope_id=?1 AND id=?2"),params![scope,id],work_row).map_err(Into::into)
}

pub fn context_candidates(p: &DataPaths, scope: &str) -> Result<Vec<(String,String,i64)>,LkeError> {
    let c=open(&p.database())?; project(&c,scope)?;
    let mut stmt=c.prepare("SELECT note_id,title,revision FROM workspace_note_publications WHERE scope_id=?1 ORDER BY published_at DESC LIMIT 50")?;
    let rows=stmt.query_map([scope],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?.collect::<Result<Vec<_>,_>>()?;
    Ok(rows)
}

fn build_preview(c:&Connection,scope:&str,title:&str,selection:&[ContextSelection])->Result<ContextPreview,LkeError>{
    project(c,scope)?;
    if title.trim().is_empty() || title.len()>120 || sensitive(title) || title.chars().any(char::is_control)
        || selection.is_empty() || selection.len()>8 { return Err(LkeError::Input("invalid context selection".into())); }
    let mut seen=std::collections::HashSet::new(); let mut items=Vec::new();
    for selected in selection {
        if !seen.insert((selected.kind.as_str(),selected.id.as_str())) { return Err(LkeError::Input("duplicate context item".into())); }
        let item=match selected.kind.as_str() {
            "work" => {
                let w=c.query_row(&format!("{WORK_SQL} WHERE scope_id=?1 AND id=?2"),params![scope,selected.id],work_row)
                    .optional()?.ok_or_else(||LkeError::NotFound("work item not found in scope".into()))?;
                ContextItem{kind:w.kind,id:w.id,revision:w.revision,title:w.title,body:w.body,source_ref:w.source_ref,
                    status:w.status,trust:"owner-curated-work-item-unverified".into(),related_decision_id:w.linked_decision_id}
            },
            "note" => {
                let n=super::notes::get_published_note_from_connection(c,scope,&selected.id)?;
                ContextItem{kind:"note".into(),id:n.id,revision:n.revision,title:n.title,body:n.body,
                    source_ref:String::new(),status:"published".into(),trust:"owner-authored-note-unverified".into(),related_decision_id:None}
            },
            _=>return Err(LkeError::Input("invalid context item kind".into()))
        };
        items.push(item);
    }
    let serialized=serde_json::to_vec(&(title.trim(),&items))?;
    if serialized.len()>16_384 { return Err(LkeError::Quota("context pack exceeds 16 KiB".into())); }
    Ok(ContextPreview{title:title.trim().into(),items,expected_hash:sha(&serialized),bytes:serialized.len()})
}

pub fn preview_context_pack(p:&DataPaths,scope:&str,title:&str,selection:&[ContextSelection])->Result<ContextPreview,LkeError>{
    let c=open(&p.database())?; build_preview(&c,scope,title,selection)
}

pub fn publish_context_pack(p:&DataPaths,scope:&str,title:&str,selection:&[ContextSelection],expected_hash:&str)->Result<ContextPack,LkeError>{
    let mut c=open(&p.database())?; let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let preview=build_preview(&t,scope,title,selection)?;
    if preview.expected_hash!=expected_hash {return Err(LkeError::Conflict("context changed since preview; preview again".into()));}
    check_quota(&t,scope,preview.bytes+512,false)?;
    let id=Uuid::new_v4().to_string(); let at=now()?;
    t.execute("INSERT INTO workspace_context_packs(scope_id,id,title,snapshot_json,snapshot_hash,state,revision,published_at)
        VALUES(?1,?2,?3,?4,?5,'published',1,?6) ON CONFLICT(scope_id) DO UPDATE SET
        id=excluded.id,title=excluded.title,snapshot_json=excluded.snapshot_json,snapshot_hash=excluded.snapshot_hash,
        state='published',revision=workspace_context_packs.revision+1,published_at=excluded.published_at",
        params![scope,id,preview.title,serde_json::to_string(&preview.items)?,preview.expected_hash,at])?;
    audit(&t,scope,"workspace_context_published",&id,at,"{}")?; t.commit()?;
    get_active_context_pack(p,scope)?.ok_or_else(||LkeError::Conflict("context publication invalidated".into()))
}

pub fn revoke_context_pack(p:&DataPaths,scope:&str,expected:i64)->Result<(),LkeError>{
    let mut c=open(&p.database())?;let t=c.transaction_with_behavior(TransactionBehavior::Immediate)?;project(&t,scope)?;
    let changed=t.execute("UPDATE workspace_context_packs SET state='revoked',revision=revision+1 WHERE scope_id=?1 AND revision=?2 AND state='published'",params![scope,expected])?;
    if changed!=1{return Err(LkeError::Conflict("context changed; reload before revoking".into()));}
    audit(&t,scope,"workspace_context_revoked",scope,now()?,"{}")?;t.commit()?;Ok(())
}

pub fn get_active_context_pack(p:&DataPaths,scope:&str)->Result<Option<ContextPack>,LkeError>{
    let c=open(&p.database())?;project(&c,scope)?;
    let row:Option<(String,i64,String,String,i64)>=c.query_row("SELECT id,revision,title,snapshot_json,published_at FROM workspace_context_packs WHERE scope_id=?1 AND state='published'",
        [scope],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
    let Some((id,revision,title,json,at))=row else{return Ok(None)};
    let items:Vec<ContextItem>=serde_json::from_str(&json)?;
    // A withdrawn/archived or replaced note publication cannot remain visible through a pack.
    for item in &items {
        if item.kind=="note" {
            let current:Option<i64>=c.query_row("SELECT p.revision FROM workspace_note_publications p JOIN workspace_notes n
                ON n.scope_id=p.scope_id AND n.id=p.note_id WHERE p.scope_id=?1 AND p.note_id=?2 AND n.state='draft'",
                params![scope,item.id],|r|r.get(0)).optional()?;
            if current!=Some(item.revision){return Ok(None)}
        }
    }
    Ok(Some(ContextPack{id,scope_id:scope.into(),revision,published_at:at,title,items,trust:"owner-curated-snapshot-unverified"}))
}

pub fn context_pack_invalidation(p:&DataPaths,scope:&str)->Result<Option<i64>,LkeError>{
    let c=open(&p.database())?;project(&c,scope)?;
    c.query_row("SELECT revision FROM workspace_context_packs WHERE scope_id=?1 AND state='published'",[scope],|r|r.get(0))
        .optional().map_err(Into::into)
}
