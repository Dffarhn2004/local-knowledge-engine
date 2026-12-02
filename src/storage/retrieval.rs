use super::db::{audit, now, open, sha};
use super::types::*;
use crate::{
    error::LkeError,
    paths::DataPaths,
    retrieval::embedding::{self, LocalEncoder},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub(crate) fn lexical_search(
    connection: &Connection,
    scope: &str,
    query: &str,
    include_drafts: bool,
    limit: usize,
) -> Result<Vec<(Memory, f32)>, LkeError> {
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
    let sql = format!("SELECT n.id,n.scope_id,n.canonical_key,r.revision,r.title,snippet(node_fts,2,'[',']','…',12),r.state,bm25(node_fts)
        FROM node_fts JOIN nodes n ON n.scope_id=node_fts.scope_id AND n.id=node_fts.node_id
        JOIN node_revisions r ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
        WHERE node_fts MATCH ?1 AND n.scope_id=?2 AND r.state IN {states}
        ORDER BY bm25(node_fts),n.canonical_key LIMIT ?3");
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map(rusqlite::params![terms, scope, limit as i64], |r| {
        Ok((
            Memory {
                id: r.get(0)?,
                scope: r.get(1)?,
                key: r.get(2)?,
                revision: r.get(3)?,
                title: r.get(4)?,
                content: r.get(5)?,
                state: r.get(6)?,
            },
            r.get::<_, f64>(7)? as f32,
        ))
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn search(
    p: &DataPaths,
    scope: &str,
    query: &str,
    include_drafts: bool,
    limit: usize,
) -> Result<Vec<Memory>, LkeError> {
    let result = search_hybrid(p, scope, query, include_drafts, limit)?;
    Ok(result.hits.into_iter().map(|hit| hit.memory).collect())
}

pub fn search_hybrid(
    p: &DataPaths,
    scope: &str,
    query: &str,
    include_drafts: bool,
    limit: usize,
) -> Result<SearchResult, LkeError> {
    if scope.trim().is_empty() || scope.len() > 128 {
        return Err(LkeError::Input("invalid search scope".into()));
    }
    let connection = open(&p.database())?;
    let plane: Option<String> = connection
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope], |row| {
            row.get(0)
        })
        .optional()?;
    if plane.as_deref() == Some("master") {
        return Err(LkeError::Forbidden(
            "project memory search is unavailable for Master".into(),
        ));
    }
    if plane.is_none() && scope != "personal" {
        // personal may be created at init; still allow FTS against scope id
    }
    let lexical_limit = limit.saturating_mul(3).clamp(limit, 200);
    let lexical = lexical_search(&connection, scope, query, include_drafts, lexical_limit)?;
    let (encoder, fallback) = match active_encoder(&connection, p) {
        Ok(Some(encoder)) => (Some(encoder), None),
        Ok(None) => (None, None),
        Err(error) => (
            None,
            Some(format!("embedding unavailable; lexical fallback ({error})")),
        ),
    };
    let Some(encoder) = encoder else {
        let hits = lexical
            .into_iter()
            .enumerate()
            .take(limit)
            .map(|(index, (memory, _bm25))| SearchHit {
                memory,
                lexical_rank: Some((index + 1) as u32),
                vector_score: None,
                fused_score: 1.0 / (index as f32 + 1.0),
            })
            .collect();
        return Ok(SearchResult {
            hits,
            mode: "lexical".into(),
            embedding_model: None,
            embedding_fallback_reason: fallback,
        });
    };
    let query_vector = encoder.embed_text(query, "")?;
    let states = if include_drafts {
        "('draft','active','disputed')"
    } else {
        "('active')"
    };
    let sql = format!(
        "SELECT v.node_id,v.revision,v.vector,n.canonical_key,r.title,r.content,r.state
         FROM embedding_vectors v
         JOIN nodes n ON n.scope_id=v.scope_id AND n.id=v.node_id
         JOIN node_revisions r ON r.scope_id=v.scope_id AND r.node_id=v.node_id
           AND r.revision=v.revision AND r.is_current=1
         WHERE v.scope_id=?1 AND v.model_key=?2 AND r.state IN {states}
         ORDER BY v.updated_at DESC,v.node_id LIMIT ?3"
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map(
        rusqlite::params![scope, encoder.model_key, embedding::MAX_VECTOR_SCAN as i64],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Vec<u8>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        },
    )?;
    let mut vector_hits = Vec::<(Memory, f32)>::new();
    for row in rows {
        let (id, revision, blob, key, title, content, state) = row?;
        let stored = embedding::bytes_to_vector(&blob, encoder.dimensions)?;
        let score = embedding::cosine_similarity(&query_vector, &stored);
        if score < 0.12 {
            continue;
        }
        vector_hits.push((
            Memory {
                id,
                scope: scope.into(),
                key,
                revision,
                title,
                content: content.chars().take(320).collect(),
                state,
            },
            score,
        ));
    }
    vector_hits.sort_by(|left, right| {
        right
            .1
            .total_cmp(&left.1)
            .then_with(|| left.0.id.cmp(&right.0.id))
    });
    vector_hits.truncate(limit.saturating_mul(2).clamp(limit, 100));

    let mut fused = BTreeMap::<String, SearchHit>::new();
    for (index, (memory, _)) in lexical.into_iter().enumerate() {
        let lexical_score = 1.0 / (index as f32 + 1.0);
        fused.insert(
            memory.id.clone(),
            SearchHit {
                memory,
                lexical_rank: Some((index + 1) as u32),
                vector_score: None,
                fused_score: 0.55 * lexical_score,
            },
        );
    }
    for (memory, vector_score) in vector_hits {
        let entry = fused.entry(memory.id.clone()).or_insert(SearchHit {
            memory,
            lexical_rank: None,
            vector_score: None,
            fused_score: 0.0,
        });
        entry.vector_score = Some(vector_score);
        entry.fused_score += 0.45 * vector_score;
    }
    let mut hits = fused.into_values().collect::<Vec<_>>();
    hits.sort_by(|left, right| {
        right
            .fused_score
            .total_cmp(&left.fused_score)
            .then_with(|| left.memory.id.cmp(&right.memory.id))
    });
    hits.truncate(limit);
    Ok(SearchResult {
        hits,
        mode: "hybrid".into(),
        embedding_model: Some(encoder.model_key),
        embedding_fallback_reason: None,
    })
}

pub(crate) fn active_encoder(
    connection: &Connection,
    paths: &DataPaths,
) -> Result<Option<LocalEncoder>, LkeError> {
    let row: Option<(String, String, String, String, i64, String)> = connection
        .query_row(
            "SELECT model_key,model_id,version,algorithm,dimensions,install_path
             FROM embedding_models WHERE state='active' LIMIT 1",
            [],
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
    let Some((model_key, model_id, version, algorithm, dimensions, install_path)) = row else {
        return Ok(None);
    };
    if algorithm != embedding::ALGORITHM_HASHED_NGRAM_V1 {
        return Err(LkeError::Conflict(
            "active embedding algorithm is unsupported by this binary".into(),
        ));
    }
    let pack_dir = PathBuf::from(install_path);
    if !pack_dir.starts_with(&paths.models) {
        return Err(LkeError::Integrity(
            "active embedding install path escaped models directory".into(),
        ));
    }
    let (manifest, weights) = embedding::load_pack_from_dir(&pack_dir)?;
    if model_key != embedding::model_key(&manifest.model_id, &manifest.version)
        || manifest.model_id != model_id
        || manifest.version != version
        || manifest.dimensions != dimensions as usize
    {
        return Err(LkeError::Conflict(
            "active embedding metadata does not match installed pack".into(),
        ));
    }
    Ok(Some(embedding::encoder_from_weights(&manifest, &weights)?))
}

pub fn embedding_model_status(p: &DataPaths) -> Result<serde_json::Value, LkeError> {
    let connection = open(&p.database())?;
    let mut statement = connection.prepare(
        "SELECT model_key,model_id,version,algorithm,dimensions,license,license_note,
                weights_sha256,install_path,approx_disk_bytes,approx_memory_bytes,state,
                installed_at,activated_at
         FROM embedding_models ORDER BY model_id,version",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(serde_json::json!({
            "model_key":row.get::<_,String>(0)?,
            "model_id":row.get::<_,String>(1)?,
            "version":row.get::<_,String>(2)?,
            "algorithm":row.get::<_,String>(3)?,
            "dimensions":row.get::<_,i64>(4)?,
            "license":row.get::<_,String>(5)?,
            "license_note":row.get::<_,String>(6)?,
            "weights_sha256":row.get::<_,String>(7)?,
            "install_path":row.get::<_,String>(8)?,
            "approx_disk_bytes":row.get::<_,i64>(9)?,
            "approx_memory_bytes":row.get::<_,i64>(10)?,
            "state":row.get::<_,String>(11)?,
            "installed_at":row.get::<_,i64>(12)?,
            "activated_at":row.get::<_,Option<i64>>(13)?,
        }))
    })?;
    let models = rows.collect::<Result<Vec<_>, _>>()?;
    let indexed: i64 =
        connection.query_row("SELECT count(*) FROM embedding_vectors", [], |r| r.get(0))?;
    Ok(serde_json::json!({
        "models":models,
        "indexed_vectors":indexed,
        "models_directory":p.models,
        "network_download":false,
        "default_mode": if models.iter().any(|m| m["state"]=="active") {"hybrid"} else {"lexical"}
    }))
}

pub fn embedding_model_pack_create(
    output_dir: &str,
    dimensions: usize,
) -> Result<serde_json::Value, LkeError> {
    let path = embedding::create_hashed_ngram_pack(Path::new(output_dir), dimensions)?;
    let (manifest, _) = embedding::load_pack_from_dir(&path)?;
    Ok(serde_json::json!({
        "pack_directory":path,
        "cost":embedding::cost_report(&manifest),
        "manifest":manifest
    }))
}

pub fn embedding_model_install(
    p: &DataPaths,
    source_dir: &str,
) -> Result<serde_json::Value, LkeError> {
    p.create()?;
    let (manifest, target, cost) =
        embedding::install_pack_into_models(&p.models, Path::new(source_dir))?;
    let key = embedding::model_key(&manifest.model_id, &manifest.version);
    let install_path = target
        .to_str()
        .ok_or_else(|| LkeError::Input("install path is not valid Unicode".into()))?
        .to_string();
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let at = now()?;
    transaction.execute(
        "INSERT INTO embedding_models(
            model_key,model_id,version,algorithm,dimensions,license,license_note,
            weights_sha256,install_path,approx_disk_bytes,approx_memory_bytes,state,
            installed_at,activated_at
         ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,'installed',?12,NULL)",
        rusqlite::params![
            key,
            manifest.model_id,
            manifest.version,
            manifest.algorithm,
            manifest.dimensions as i64,
            manifest.license,
            manifest.license_note,
            manifest.weights_sha256,
            install_path,
            cost.approx_disk_bytes as i64,
            cost.approx_memory_bytes as i64,
            at
        ],
    )?;
    audit(
        &transaction,
        "master",
        "embedding.model_install",
        &key,
        at,
        &serde_json::json!({"cost":cost,"network_download":false}).to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "model_key":key,
        "state":"installed",
        "cost":cost,
        "install_path":target,
        "activation_required":true,
        "notice":"Review disk and memory cost before activation. No network download was performed."
    }))
}

pub fn embedding_model_activate(
    p: &DataPaths,
    model_key: &str,
) -> Result<serde_json::Value, LkeError> {
    if model_key.trim().is_empty() || model_key.len() > 200 {
        return Err(LkeError::Input("invalid embedding model key".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, i64, i64, String)> = transaction
        .query_row(
            "SELECT state,approx_disk_bytes,approx_memory_bytes,install_path
             FROM embedding_models WHERE model_key=?1",
            [model_key],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let (state, disk, memory, install_path) =
        row.ok_or_else(|| LkeError::NotFound("embedding model not found".into()))?;
    if state == "active" {
        return Ok(serde_json::json!({
            "model_key":model_key,"state":"active",
            "approx_disk_bytes":disk,"approx_memory_bytes":memory
        }));
    }
    let pack_dir = PathBuf::from(&install_path);
    if !pack_dir.starts_with(&p.models) {
        return Err(LkeError::Integrity(
            "embedding install path escaped models directory".into(),
        ));
    }
    let (_manifest, _weights) = embedding::load_pack_from_dir(&pack_dir)?;
    let at = now()?;
    transaction.execute(
        "UPDATE embedding_models SET state='installed',activated_at=NULL
         WHERE state='active'",
        [],
    )?;
    let changed = transaction.execute(
        "UPDATE embedding_models SET state='active',activated_at=?2
         WHERE model_key=?1 AND state IN('installed','disabled')",
        rusqlite::params![model_key, at],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "embedding model could not be activated".into(),
        ));
    }
    audit(
        &transaction,
        "master",
        "embedding.model_activate",
        model_key,
        at,
        &serde_json::json!({"approx_disk_bytes":disk,"approx_memory_bytes":memory}).to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "model_key":model_key,
        "state":"active",
        "approx_disk_bytes":disk,
        "approx_memory_bytes":memory,
        "notice":"Hybrid search is available after indexing. Lexical search remains the fallback."
    }))
}

pub fn embedding_model_deactivate(p: &DataPaths) -> Result<serde_json::Value, LkeError> {
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let at = now()?;
    let changed = transaction.execute(
        "UPDATE embedding_models SET state='disabled',activated_at=NULL WHERE state='active'",
        [],
    )?;
    audit(
        &transaction,
        "master",
        "embedding.model_deactivate",
        "active",
        at,
        &serde_json::json!({"deactivated":changed}).to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "state":"lexical_only",
        "deactivated":changed,
        "notice":"Search now uses deterministic lexical retrieval only."
    }))
}

pub fn embedding_model_remove(
    p: &DataPaths,
    model_key: &str,
) -> Result<serde_json::Value, LkeError> {
    if model_key.trim().is_empty() || model_key.len() > 200 {
        return Err(LkeError::Input("invalid embedding model key".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, String)> = transaction
        .query_row(
            "SELECT state,install_path FROM embedding_models WHERE model_key=?1",
            [model_key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (state, install_path) =
        row.ok_or_else(|| LkeError::NotFound("embedding model not found".into()))?;
    if state == "active" {
        return Err(LkeError::Conflict(
            "deactivate the embedding model before removing it".into(),
        ));
    }
    transaction.execute(
        "DELETE FROM embedding_vectors WHERE model_key=?1",
        [model_key],
    )?;
    transaction.execute(
        "DELETE FROM embedding_models WHERE model_key=?1",
        [model_key],
    )?;
    let pack_dir = PathBuf::from(&install_path);
    if pack_dir.starts_with(&p.models) && pack_dir.exists() {
        fs_remove_dir_all_bounded(&pack_dir)?;
    }
    let at = now()?;
    audit(
        &transaction,
        "master",
        "embedding.model_remove",
        model_key,
        at,
        &serde_json::json!({"install_path":install_path}).to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "model_key":model_key,
        "state":"removed"
    }))
}

pub fn embedding_reindex(
    p: &DataPaths,
    scope_id: &str,
    limit: usize,
) -> Result<serde_json::Value, LkeError> {
    if scope_id.trim().is_empty() || scope_id.len() > 128 {
        return Err(LkeError::Input("invalid embedding reindex scope".into()));
    }
    if !(1..=embedding::MAX_REINDEX_BATCH).contains(&limit) {
        return Err(LkeError::Input(format!(
            "embedding reindex limit must be 1..={}",
            embedding::MAX_REINDEX_BATCH
        )));
    }
    let mut connection = open(&p.database())?;
    let encoder = active_encoder(&connection, p)?
        .ok_or_else(|| LkeError::Conflict("no active embedding model".into()))?;
    let plane: Option<String> = connection
        .query_row("SELECT plane FROM scopes WHERE id=?1", [scope_id], |row| {
            row.get(0)
        })
        .optional()?;
    if plane.as_deref() == Some("master") {
        return Err(LkeError::Forbidden(
            "Master scope cannot be embedding-indexed as project memory".into(),
        ));
    }
    let rows = {
        let mut statement = connection.prepare(
            "SELECT n.id,r.revision,r.title,r.content,r.content_sha256
             FROM nodes n JOIN node_revisions r
               ON r.scope_id=n.scope_id AND r.node_id=n.id AND r.is_current=1
             WHERE n.scope_id=?1 AND r.state='active'
               AND NOT EXISTS(
                 SELECT 1 FROM embedding_vectors v
                 WHERE v.scope_id=n.scope_id AND v.node_id=n.id AND v.revision=r.revision
                   AND v.model_key=?2 AND v.content_sha256=r.content_sha256)
             ORDER BY r.created_at DESC,n.id LIMIT ?3",
        )?;
        let mapped = statement.query_map(
            rusqlite::params![scope_id, encoder.model_key, limit as i64],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )?;
        mapped.collect::<Result<Vec<_>, _>>()?
    };
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let at = now()?;
    let mut indexed = 0_i64;
    for (node_id, revision, title, content, content_sha256) in &rows {
        let vector = encoder.embed_text(title, content)?;
        let blob = embedding::vector_to_bytes(&vector);
        transaction.execute(
            "INSERT INTO embedding_vectors(scope_id,node_id,revision,model_key,content_sha256,vector,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(scope_id,node_id,revision,model_key) DO UPDATE SET
               content_sha256=excluded.content_sha256,
               vector=excluded.vector,
               updated_at=excluded.updated_at",
            rusqlite::params![
                scope_id,
                node_id,
                revision,
                encoder.model_key,
                content_sha256,
                blob,
                at
            ],
        )?;
        indexed += 1;
    }
    audit(
        &transaction,
        scope_id,
        "embedding.reindex",
        &encoder.model_key,
        at,
        &serde_json::json!({"indexed":indexed,"batch_limit":limit}).to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "scope_id":scope_id,
        "model_key":encoder.model_key,
        "indexed":indexed,
        "batch_limit":limit,
        "truncated":indexed as usize == limit
    }))
}

pub(crate) fn fs_remove_dir_all_bounded(path: &Path) -> Result<(), LkeError> {
    // Only used for owner-removed model packs under the models directory.
    std::fs::remove_dir_all(path)?;
    Ok(())
}

pub(crate) fn upsert_embedding_for_memory(
    transaction: &rusqlite::Transaction<'_>,
    paths: &DataPaths,
    memory: &Memory,
) -> Result<(), LkeError> {
    let Some(encoder) = active_encoder(transaction, paths)? else {
        return Ok(());
    };
    if memory.state != "active" && memory.state != "draft" && memory.state != "disputed" {
        return Ok(());
    }
    let vector = encoder.embed_text(&memory.title, &memory.content)?;
    let blob = embedding::vector_to_bytes(&vector);
    let content_sha = sha(memory.content.as_bytes());
    transaction.execute(
        "INSERT INTO embedding_vectors(scope_id,node_id,revision,model_key,content_sha256,vector,updated_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7)
         ON CONFLICT(scope_id,node_id,revision,model_key) DO UPDATE SET
           content_sha256=excluded.content_sha256,
           vector=excluded.vector,
           updated_at=excluded.updated_at",
        rusqlite::params![
            memory.scope,
            memory.id,
            memory.revision,
            encoder.model_key,
            content_sha,
            blob,
            now()?
        ],
    )?;
    Ok(())
}
