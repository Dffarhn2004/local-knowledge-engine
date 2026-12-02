//! Owner chat history, bounded and scope-bound. Proposals are not stored, only their count.

use super::db::{audit, check_quota, now, open, sensitive};
use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{OptionalExtension, TransactionBehavior};
use serde::Serialize;
use uuid::Uuid;

pub(crate) const MAX_CHAT_THREADS: i64 = 50;
pub(crate) const MAX_CHAT_MESSAGES: i64 = 200;
const MAX_TITLE_CHARS: usize = 40;
const MAX_BODY_CHARS: usize = 8000;
const HISTORY_TURNS: i64 = 8;
const HISTORY_CHARS: usize = 1000;
const REDACTED: &str = "[Tidak disimpan karena berisi teks mirip rahasia.]";

#[derive(Debug, Clone, Serialize)]
pub struct ChatThread {
    pub thread_id: String,
    pub title: String,
    pub messages: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub body: String,
    pub provider: Option<String>,
    pub proposals: i64,
    pub created_at: i64,
}

/// A thread ready for one more exchange.
#[derive(Debug, Clone)]
pub struct ChatSlot {
    pub thread_id: String,
    /// Oldest first, shortened, at most eight messages.
    pub history: Vec<(String, String)>,
}

fn valid_id(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 128
}

fn stored_body(text: &str) -> String {
    if sensitive(text) || text.trim().is_empty() {
        return REDACTED.into();
    }
    text.replace('\0', "")
        .chars()
        .take(MAX_BODY_CHARS)
        .collect()
}

pub fn list_chat_threads(p: &DataPaths, scope_id: &str) -> Result<Vec<ChatThread>, LkeError> {
    if !valid_id(scope_id) {
        return Err(LkeError::Input("invalid chat scope".into()));
    }
    let connection = open(&p.database())?;
    let mut statement = connection.prepare(
        "SELECT t.thread_id,t.title,
                (SELECT count(*) FROM chat_messages m
                  WHERE m.scope_id=t.scope_id AND m.thread_id=t.thread_id),
                t.updated_at
         FROM chat_threads t WHERE t.scope_id=?1
         ORDER BY t.updated_at DESC,t.thread_id LIMIT ?2",
    )?;
    let rows = statement.query_map(rusqlite::params![scope_id, MAX_CHAT_THREADS], |row| {
        Ok(ChatThread {
            thread_id: row.get(0)?,
            title: row.get(1)?,
            messages: row.get(2)?,
            updated_at: row.get(3)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn chat_thread_messages(
    p: &DataPaths,
    scope_id: &str,
    thread_id: &str,
) -> Result<Vec<ChatMessage>, LkeError> {
    if !valid_id(scope_id) || !valid_id(thread_id) {
        return Err(LkeError::Input("invalid chat thread".into()));
    }
    let connection = open(&p.database())?;
    let found: i64 = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM chat_threads WHERE scope_id=?1 AND thread_id=?2)",
        rusqlite::params![scope_id, thread_id],
        |row| row.get(0),
    )?;
    if found != 1 {
        return Err(LkeError::NotFound("chat not found in scope".into()));
    }
    let mut statement = connection.prepare(
        "SELECT role,body,provider,proposals,created_at FROM chat_messages
         WHERE scope_id=?1 AND thread_id=?2 ORDER BY seq LIMIT ?3",
    )?;
    let rows = statement.query_map(
        rusqlite::params![scope_id, thread_id, MAX_CHAT_MESSAGES],
        |row| {
            Ok(ChatMessage {
                role: row.get(0)?,
                body: row.get(1)?,
                provider: row.get(2)?,
                proposals: row.get(3)?,
                created_at: row.get(4)?,
            })
        },
    )?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

/// Opens an existing thread or creates one. Full limits refuse; nothing is deleted automatically.
pub fn begin_chat_exchange(
    p: &DataPaths,
    scope_id: &str,
    thread_id: Option<&str>,
    first_message: &str,
) -> Result<ChatSlot, LkeError> {
    if !valid_id(scope_id) || thread_id.is_some_and(|id| !valid_id(id)) {
        return Err(LkeError::Input("invalid chat thread".into()));
    }
    let mut connection = open(&p.database())?;
    let t = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_quota(&t, scope_id, MAX_BODY_CHARS * 2, false)?;
    let slot = match thread_id {
        Some(id) => {
            let count: Option<i64> = t
                .query_row(
                    "SELECT (SELECT count(*) FROM chat_messages m
                              WHERE m.scope_id=c.scope_id AND m.thread_id=c.thread_id)
                     FROM chat_threads c WHERE c.scope_id=?1 AND c.thread_id=?2",
                    rusqlite::params![scope_id, id],
                    |row| row.get(0),
                )
                .optional()?;
            let count =
                count.ok_or_else(|| LkeError::NotFound("chat not found in scope".into()))?;
            if count + 2 > MAX_CHAT_MESSAGES {
                return Err(LkeError::Quota("this chat is full; start a new one".into()));
            }
            let mut statement = t.prepare(
                "SELECT role,body FROM chat_messages WHERE scope_id=?1 AND thread_id=?2
                 ORDER BY seq DESC LIMIT ?3",
            )?;
            let mut history = statement
                .query_map(rusqlite::params![scope_id, id, HISTORY_TURNS], |row| {
                    let body: String = row.get(1)?;
                    Ok((
                        row.get::<_, String>(0)?,
                        body.chars().take(HISTORY_CHARS).collect::<String>(),
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            history.reverse();
            ChatSlot {
                thread_id: id.into(),
                history,
            }
        }
        None => {
            let count: i64 = t.query_row(
                "SELECT count(*) FROM chat_threads WHERE scope_id=?1",
                [scope_id],
                |row| row.get(0),
            )?;
            if count >= MAX_CHAT_THREADS {
                return Err(LkeError::Quota(
                    "chat limit reached; delete an old chat first".into(),
                ));
            }
            let line = stored_body(first_message)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let title: String = line.chars().take(MAX_TITLE_CHARS).collect();
            let id = Uuid::new_v4().to_string();
            let at = now()?;
            t.execute(
                "INSERT INTO chat_threads(thread_id,scope_id,title,created_at,updated_at)
                 VALUES(?1,?2,?3,?4,?4)",
                rusqlite::params![id, scope_id, title, at],
            )?;
            ChatSlot {
                thread_id: id,
                history: Vec::new(),
            }
        }
    };
    t.commit()?;
    Ok(slot)
}

/// Stores one question and answer. Fails if the thread was deleted or purged meanwhile.
pub fn append_chat_exchange(
    p: &DataPaths,
    scope_id: &str,
    thread_id: &str,
    owner_text: &str,
    agent_text: &str,
    provider: &str,
    proposals: usize,
) -> Result<(), LkeError> {
    let mut connection = open(&p.database())?;
    let t = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let at = now()?;
    let changed = t.execute(
        "UPDATE chat_threads SET updated_at=?3 WHERE scope_id=?1 AND thread_id=?2",
        rusqlite::params![scope_id, thread_id, at],
    )?;
    if changed != 1 {
        return Err(LkeError::NotFound("chat not found in scope".into()));
    }
    let last: i64 = t.query_row(
        "SELECT COALESCE(max(seq),0) FROM chat_messages WHERE scope_id=?1 AND thread_id=?2",
        rusqlite::params![scope_id, thread_id],
        |row| row.get(0),
    )?;
    if last + 2 > MAX_CHAT_MESSAGES {
        return Err(LkeError::Quota("this chat is full; start a new one".into()));
    }
    for (seq, role, body, count) in [
        (last + 1, "owner", stored_body(owner_text), 0),
        (last + 2, "agent", stored_body(agent_text), proposals.min(5)),
    ] {
        t.execute(
            "INSERT INTO chat_messages(
                scope_id,thread_id,seq,role,body,provider,proposals,created_at
             ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            rusqlite::params![
                scope_id,
                thread_id,
                seq,
                role,
                body,
                provider,
                count as i64,
                at
            ],
        )?;
    }
    t.commit()?;
    Ok(())
}

/// Removes a thread that was opened for a request which then failed.
pub fn discard_empty_chat(p: &DataPaths, scope_id: &str, thread_id: &str) -> Result<(), LkeError> {
    let connection = open(&p.database())?;
    connection.execute(
        "DELETE FROM chat_threads WHERE scope_id=?1 AND thread_id=?2
           AND NOT EXISTS(SELECT 1 FROM chat_messages m
                           WHERE m.scope_id=?1 AND m.thread_id=?2)",
        rusqlite::params![scope_id, thread_id],
    )?;
    Ok(())
}

pub fn delete_chat_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    thread_id: &str,
) -> Result<(), LkeError> {
    if !valid_id(scope_id) || !valid_id(thread_id) {
        return Err(LkeError::Input("invalid chat thread".into()));
    }
    let mut connection = open(&p.database())?;
    let t = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Messages are removed by the foreign key cascade.
    let removed = t.execute(
        "DELETE FROM chat_threads WHERE scope_id=?1 AND thread_id=?2",
        rusqlite::params![scope_id, thread_id],
    )?;
    if removed != 1 {
        return Err(LkeError::NotFound("chat not found in scope".into()));
    }
    audit(&t, scope_id, "chat.delete", thread_id, now()?, "{}")?;
    t.commit()?;
    Ok(())
}
