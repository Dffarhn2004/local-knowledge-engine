use crate::{
    error::LkeError,
    paths::DataPaths,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use std::{
    path::Path,
    time::Duration,
};
use super::db::{
    migrate, now, open, sha, LATEST_SCHEMA_VERSION, MIGRATIONS,
};
use super::types::*;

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
pub(crate) fn validate_database(path: &Path) -> Result<(), LkeError> {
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

