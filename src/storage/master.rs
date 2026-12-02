use super::db::{
    audit, check_idempotency_quota, check_quota, ensure_agent_grant_tx, idempotency_replay,
    idempotency_store, now, open, safe_evidence_ref, sensitive, sha, validate_idempotency_key,
    validate_session_actor_scope,
};
use super::types::*;
use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use uuid::Uuid;

pub fn master_counts(p: &DataPaths) -> Result<(i64, i64, i64, i64), LkeError> {
    let c = open(&p.database())?;
    Ok((
        c.query_row("SELECT count(*) FROM master_catalog", [], |r| r.get(0))?,
        c.query_row("SELECT count(*) FROM master_skills", [], |r| r.get(0))?,
        c.query_row("SELECT count(*) FROM master_sources", [], |r| r.get(0))?,
        c.query_row(
            "SELECT count(*) FROM master_skills WHERE active=1",
            [],
            |r| r.get(0),
        )?,
    ))
}
pub(crate) fn skill_fts_query(text: &str) -> Option<String> {
    let terms: BTreeSet<String> = text
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|term| term.len() >= 2)
        .map(str::to_ascii_lowercase)
        .take(16)
        .collect();
    if terms.is_empty() {
        return None;
    }
    Some(
        terms
            .into_iter()
            .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" OR "),
    )
}

pub(crate) fn active_skill_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ActiveSkill> {
    let content_json: String = row.get(7)?;
    let content: serde_json::Value = serde_json::from_str(&content_json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(7, rusqlite::types::Type::Text, Box::new(error))
    })?;
    Ok(ActiveSkill {
        stable_key: row.get(0)?,
        revision: row.get(1)?,
        title: row.get(2)?,
        description: row.get(3)?,
        trust_state: row.get(4)?,
        status: row.get(5)?,
        protected: row.get::<_, i64>(6)? == 1,
        content,
    })
}

pub(crate) fn active_skills_query(
    connection: &Connection,
    domain: Option<&str>,
    fts_query: Option<&str>,
    limit: usize,
    offset: usize,
) -> Result<Vec<ActiveSkill>, LkeError> {
    let mut statement = connection.prepare(
        "SELECT s.skill_id,s.version,s.title,s.description,s.trust_state,s.status,
                s.protected,s.content_json
         FROM master_skills s
         JOIN master_packs p ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE s.active=1 AND p.active=1 AND s.trust_state='owner_approved'
           AND (?1 IS NULL OR instr(s.skill_id,?1||'.')=1)
           AND (?2='__LKE_ALL_SKILLS__' OR s.skill_id IN(
                SELECT item_id FROM master_fts
                WHERE master_fts MATCH ?2 AND kind='skill'
           ))
         ORDER BY s.skill_id LIMIT ?3 OFFSET ?4",
    )?;
    let fts_query = fts_query.unwrap_or("__LKE_ALL_SKILLS__");
    let rows = statement.query_map(
        rusqlite::params![domain, fts_query, limit as i64, offset as i64],
        active_skill_from_row,
    )?;
    rows.collect::<Result<Vec<_>, _>>().map_err(LkeError::from)
}

pub(crate) fn active_skill_by_id(
    connection: &Connection,
    stable_key: &str,
) -> Result<Option<ActiveSkill>, LkeError> {
    connection
        .query_row(
            "SELECT s.skill_id,s.version,s.title,s.description,s.trust_state,s.status,
                    s.protected,s.content_json
             FROM master_skills s
             JOIN master_packs p ON p.pack_id=s.pack_id AND p.version=s.version
             WHERE s.skill_id=?1 AND s.active=1 AND p.active=1
               AND s.trust_state='owner_approved'",
            [stable_key],
            active_skill_from_row,
        )
        .optional()
        .map_err(LkeError::from)
}

pub(crate) fn skill_value(skill: &ActiveSkill, include_content: bool) -> serde_json::Value {
    let source = skill
        .content
        .get("source")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let mut content = skill.content.clone();
    content["trust"] = serde_json::json!(skill.trust_state.as_str());
    content["status"] = serde_json::json!(skill.status.as_str());
    content["protected"] = serde_json::json!(skill.protected);
    let base = serde_json::json!({
        "stable_key": skill.stable_key,
        "revision": skill.revision,
        "title": skill.title,
        "description": skill.description,
        "origin": skill.content.get("origin").and_then(|value| value.as_str()).unwrap_or("original"),
        "trust_state": skill.trust_state,
        "status": skill.status,
        "protected": skill.protected,
        "license_state": skill.content.get("license_state").and_then(|value| value.as_str()).unwrap_or("repository_license_undecided"),
        "license_identifier": skill.content.get("license_identifier").and_then(|value| value.as_str()),
        "source": source,
        "execution": skill.content.get("execution").and_then(|value| value.as_str()).unwrap_or("text_only")
    });
    if include_content {
        serde_json::json!({"metadata":base,"skill":content})
    } else {
        base
    }
}

pub(crate) const MAX_MASTER_IMPORT_BYTES: usize = 256 * 1024;
pub(crate) const MAX_SKILL_RESOURCE_BYTES: usize = 12 * 1024;

pub(crate) fn import_slug(value: &str, max_len: usize) -> bool {
    (1..=max_len).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-+".contains(&byte))
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
}

pub(crate) fn safe_import_path(value: &str) -> bool {
    value.len() <= 256
        && !value.is_empty()
        && !value.starts_with('/')
        && !value.contains('\\')
        && !value.contains(':')
        && !value.chars().any(char::is_control)
        && value.to_ascii_lowercase().ends_with(".md")
        && value
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

pub(crate) fn safe_import_resource_path(value: &str) -> bool {
    value.len() <= 256
        && ["resources/", "references/", "assets/"]
            .iter()
            .any(|prefix| value.starts_with(prefix))
        && !value.contains('\\')
        && !value.contains(':')
        && !value.chars().any(char::is_control)
        && value.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.starts_with(' ')
                && !part.ends_with(' ')
                && !part.ends_with('.')
        })
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-/".contains(&byte))
        && matches!(
            value
                .rsplit('.')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "md" | "txt" | "json" | "csv" | "yaml" | "yml" | "toml"
        )
}

pub(crate) fn expected_resource_media_type(path: &str) -> &'static str {
    match path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "md" => "text/markdown",
        "txt" => "text/plain",
        "json" => "application/json",
        "csv" => "text/csv",
        "yaml" | "yml" | "toml" => "text/plain",
        _ => "",
    }
}

pub(crate) fn valid_import_license(identifier: &str, text_sha256: Option<&str>) -> bool {
    let normalized = identifier.trim().to_ascii_uppercase();
    let known = !normalized.is_empty()
        && !matches!(normalized.as_str(), "UNKNOWN" | "NOASSERTION" | "NONE");
    let syntax = identifier.len() <= 128
        && identifier
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-+".contains(&byte));
    let text_hash_ok = text_sha256
        .is_none_or(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    known
        && syntax
        && text_hash_ok
        && (!identifier.starts_with("LicenseRef-") || text_sha256.is_some())
}

pub(crate) fn validate_master_import(input: &MasterImportInput) -> Result<String, LkeError> {
    if input.schema_version != 1
        || !import_slug(&input.pack_id, 128)
        || !import_slug(&input.version, 64)
        || input.source_url.len() > 2048
        || !input.source_url.starts_with("https://")
        || input.source_url.chars().any(char::is_whitespace)
        || input.source_url.contains('@')
        || input.upstream_revision.trim().is_empty()
        || input.upstream_revision.len() > 128
        || input.upstream_revision.chars().any(char::is_control)
        || !safe_import_path(&input.source_path)
        || input.license_identifier.trim().is_empty()
        || input.license_identifier.len() > 128
        || input.license_identifier.chars().any(char::is_control)
        || input.license_text_sha256.as_deref().is_some_and(|hash| {
            hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        || input.skills.is_empty()
        || input.skills.len() > 20
        || input.resources.len() > 100
    {
        return Err(LkeError::Input(
            "invalid or unsafe text-only skill import manifest".into(),
        ));
    }
    let host = input
        .source_url
        .strip_prefix("https://")
        .and_then(|tail| tail.split('/').next())
        .unwrap_or("");
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') {
        return Err(LkeError::Input(
            "skill source must be an HTTPS URL with a host".into(),
        ));
    }
    let mut ids = BTreeSet::new();
    let mut content_bytes = 0usize;
    for skill in &input.skills {
        if !import_slug(&skill.id, 128)
            || skill.title.trim().is_empty()
            || skill.title.len() > 200
            || skill.description.trim().is_empty()
            || skill.description.len() > 2000
            || skill.content_markdown.trim().is_empty()
            || skill.content_markdown.len() > 32 * 1024
            || !ids.insert(skill.id.clone())
            || [
                skill.title.as_str(),
                skill.description.as_str(),
                skill.content_markdown.as_str(),
            ]
            .iter()
            .any(|value| sensitive(value))
            || ["<script", "<iframe", "<object", "<embed", "javascript:"]
                .iter()
                .any(|marker| skill.content_markdown.to_ascii_lowercase().contains(marker))
        {
            return Err(LkeError::Input("skill entries must be unique, bounded, text-only, and free of secret or active HTML payloads".into()));
        }
        content_bytes = content_bytes
            .saturating_add(skill.title.len())
            .saturating_add(skill.description.len())
            .saturating_add(skill.content_markdown.len());
        if content_bytes > 220 * 1024 {
            return Err(LkeError::Quota(
                "skill import content exceeds 220 KiB".into(),
            ));
        }
    }
    let mut resource_ids = BTreeSet::new();
    let mut resource_paths = BTreeSet::new();
    for resource in &input.resources {
        let path_key = (
            resource.skill_id.clone(),
            resource.path.to_ascii_lowercase(),
        );
        let identity = (resource.skill_id.clone(), resource.resource_id.clone());
        let unsafe_control = resource
            .content_text
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'));
        let active_markup = ["<script", "<iframe", "<object", "<embed", "javascript:"]
            .iter()
            .any(|marker| resource.content_text.to_ascii_lowercase().contains(marker));
        if !ids.contains(&resource.skill_id)
            || !import_slug(&resource.resource_id, 128)
            || !safe_import_resource_path(&resource.path)
            || resource.media_type != expected_resource_media_type(&resource.path)
            || resource.content_text.trim().is_empty()
            || resource.content_text.len() > MAX_SKILL_RESOURCE_BYTES
            || unsafe_control
            || sensitive(&resource.content_text)
            || active_markup
            || !resource_ids.insert(identity)
            || !resource_paths.insert(path_key)
        {
            return Err(LkeError::Input(
                "skill resources must be unique, bounded, inline text with a safe relative path and supported media type".into(),
            ));
        }
        if resource.media_type == "application/json"
            && serde_json::from_str::<serde_json::Value>(&resource.content_text).is_err()
        {
            return Err(LkeError::Input("JSON skill resource is invalid".into()));
        }
        content_bytes = content_bytes.saturating_add(resource.content_text.len());
        if content_bytes > 220 * 1024 {
            return Err(LkeError::Quota(
                "skill import content exceeds 220 KiB".into(),
            ));
        }
    }
    let mut normalized = input.clone();
    normalized
        .skills
        .sort_by(|left, right| left.id.cmp(&right.id));
    normalized.resources.sort_by(|left, right| {
        left.skill_id
            .cmp(&right.skill_id)
            .then_with(|| left.path.cmp(&right.path))
            .then_with(|| left.resource_id.cmp(&right.resource_id))
    });
    let manifest = serde_json::to_string(&normalized)?;
    if manifest.len() > MAX_MASTER_IMPORT_BYTES {
        return Err(LkeError::Quota(
            "skill import manifest exceeds 256 KiB".into(),
        ));
    }
    Ok(manifest)
}

pub fn validate_master_import_input(input: &MasterImportInput) -> Result<(), LkeError> {
    validate_master_import(input).map(|_| ())
}

pub fn preview_master_import(
    p: &DataPaths,
    input: &MasterImportInput,
) -> Result<serde_json::Value, LkeError> {
    let manifest_json = validate_master_import(input)?;
    let manifest_sha256 = sha(manifest_json.as_bytes());
    let connection = open(&p.database())?;
    let duplicate: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_imports WHERE pack_id=?1 AND version=?2)
           OR EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND version=?2)",
        rusqlite::params![input.pack_id, input.version],
        |row| row.get(0),
    )?;
    if duplicate {
        return Err(LkeError::Conflict(
            "this pack version is already staged or installed".into(),
        ));
    }
    let reserved_pack_id: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND origin<>'external')",
        [&input.pack_id],
        |row| row.get(0),
    )?;
    if reserved_pack_id {
        return Err(LkeError::Conflict(
            "external imports cannot replace bundled or local Master packs".into(),
        ));
    }
    let (count, bytes): (i64, i64) = connection.query_row(
        "SELECT count(*),COALESCE(sum(length(CAST(manifest_json AS BLOB))),0)
         FROM master_imports",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if count >= 100 || bytes.saturating_add(manifest_json.len() as i64) > 25 * 1024 * 1024 {
        return Err(LkeError::Quota(
            "Master import quarantine is at its bounded capacity".into(),
        ));
    }
    let license_eligible = valid_import_license(
        &input.license_identifier,
        input.license_text_sha256.as_deref(),
    );
    Ok(serde_json::json!({
        "manifest_sha256":manifest_sha256,
        "pack_id":input.pack_id,
        "version":input.version,
        "source_url":input.source_url,
        "upstream_revision":input.upstream_revision,
        "source_path":input.source_path,
        "license_identifier":input.license_identifier,
        "license_candidate_eligible":license_eligible,
        "skill_count":input.skills.len(),
        "skills":input.skills.iter().map(|skill|serde_json::json!({
            "id":skill.id,"title":skill.title,"description":skill.description
        })).collect::<Vec<_>>(),
        "resource_count":input.resources.len(),
        "resources":input.resources.iter().map(|resource|serde_json::json!({
            "skill_id":resource.skill_id,"resource_id":resource.resource_id,"path":resource.path,
            "media_type":resource.media_type,"sha256":sha(resource.content_text.as_bytes()),
            "byte_len":resource.content_text.len()
        })).collect::<Vec<_>>(),
        "status":"would_be_quarantined",
        "writes_database":false,
        "executes_content":false,
        "security_notes":[
            "Manifest content is untrusted text and is never executed.",
            "The source SKILL.md path is metadata only; optional resources are supplied inline and never read from disk.",
            "Archives, binary resources, executable files, and external fetches are rejected.",
            "A separate owner review of the source, content, and license is required before activation."
        ]
    }))
}

pub fn master_import_diff_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
) -> Result<serde_json::Value, LkeError> {
    let detail = get_master_import_after_dashboard_auth(p, import_id)?;
    let manifest_value = detail
        .get("manifest")
        .cloned()
        .ok_or_else(|| LkeError::Integrity("staged import is missing its manifest".into()))?;
    let manifest: MasterImportInput = serde_json::from_value(manifest_value)?;
    let manifest_sha256 = detail
        .get("manifest_sha256")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| LkeError::Integrity("staged import is missing its manifest hash".into()))?;
    let canonical = validate_master_import(&manifest)?;
    if sha(canonical.as_bytes()) != manifest_sha256 {
        return Err(LkeError::Integrity(
            "staged import manifest does not match its stored hash".into(),
        ));
    }
    preview_master_import_diff(p, &manifest)
}

pub fn preview_master_import_diff(
    p: &DataPaths,
    input: &MasterImportInput,
) -> Result<serde_json::Value, LkeError> {
    let canonical_manifest = validate_master_import(input)?;
    let manifest_sha256 = sha(canonical_manifest.as_bytes());
    let connection = open(&p.database())?;
    let active_version: Option<String> = connection
        .query_row(
            "SELECT version FROM master_packs
             WHERE pack_id=?1 AND active=1 AND origin='external'
             LIMIT 1",
            [&input.pack_id],
            |row| row.get(0),
        )
        .optional()?;
    let current_metadata: Option<(String, String, String, String, Option<String>)> = if let Some(
        version,
    ) =
        active_version.as_deref()
    {
        connection
                .query_row(
                    "SELECT source_url,upstream_revision,source_path,license_identifier,license_text_sha256
                     FROM master_imports
                     WHERE pack_id=?1 AND version=?2 AND status='activated'",
                    rusqlite::params![input.pack_id, version],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    },
                )
                .optional()?
    } else {
        None
    };
    let metadata_diff_available = current_metadata.is_some();
    let mut metadata_changes = Vec::new();
    if let Some((source_url, revision, source_path, license, license_hash)) =
        current_metadata.as_ref()
    {
        if source_url != &input.source_url {
            metadata_changes.push("source_url");
        }
        if revision != &input.upstream_revision {
            metadata_changes.push("upstream_revision");
        }
        if source_path != &input.source_path {
            metadata_changes.push("source_path");
        }
        if license != &input.license_identifier {
            metadata_changes.push("license_identifier");
        }
        if license_hash != &input.license_text_sha256 {
            metadata_changes.push("license_text_sha256");
        }
    }

    let mut active_statement = connection.prepare(
        "SELECT s.skill_id,s.version
         FROM master_skills s
         JOIN master_packs p ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE s.pack_id=?1 AND s.active=1 AND p.active=1
           AND s.trust_state='owner_approved'
         ORDER BY s.skill_id",
    )?;
    let active_rows = active_statement
        .query_map([&input.pack_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let incoming_ids: BTreeSet<String> = input
        .skills
        .iter()
        .map(|skill| format!("{}::{}", input.pack_id, skill.id))
        .collect();
    let mut added = Vec::new();
    let mut changed = Vec::new();
    let mut unchanged = Vec::new();

    for skill in &input.skills {
        let stable_key = format!("{}::{}", input.pack_id, skill.id);
        let Some(current) = active_skill_by_id(&connection, &stable_key)? else {
            added.push(serde_json::json!({
                "id": skill.id,
                "title": skill.title,
                "status": "added"
            }));
            continue;
        };

        let mut changes = Vec::new();
        if current.title != skill.title {
            changes.push("title");
        }
        if current.description != skill.description {
            changes.push("description");
        }
        let current_instructions = current
            .content
            .get("steps")
            .and_then(serde_json::Value::as_array)
            .and_then(|steps| steps.first())
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if current_instructions != skill.content_markdown {
            changes.push("instructions");
        }

        let mut old_resources = BTreeMap::new();
        {
            let mut resource_statement = connection.prepare(
                "SELECT normalized_rel_path,content_sha256
                 FROM master_skill_resources
                 WHERE skill_id=?1 AND version=?2
                 ORDER BY normalized_rel_path",
            )?;
            let rows = resource_statement
                .query_map(rusqlite::params![stable_key, current.revision], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
            for row in rows {
                let (path, content_hash) = row?;
                old_resources.insert(path, content_hash);
            }
        }
        let mut new_resources = BTreeMap::new();
        for resource in input
            .resources
            .iter()
            .filter(|resource| resource.skill_id == skill.id)
        {
            new_resources.insert(resource.path.clone(), sha(resource.content_text.as_bytes()));
        }

        let mut resource_added = Vec::new();
        let mut resource_changed = Vec::new();
        let mut resource_removed = Vec::new();
        for (path, hash) in &new_resources {
            match old_resources.get(path) {
                None => resource_added.push(path.clone()),
                Some(old_hash) if old_hash != hash => resource_changed.push(path.clone()),
                Some(_) => {}
            }
        }
        for path in old_resources.keys() {
            if !new_resources.contains_key(path) {
                resource_removed.push(path.clone());
            }
        }
        let has_resource_changes = !resource_added.is_empty()
            || !resource_changed.is_empty()
            || !resource_removed.is_empty();
        if has_resource_changes {
            changes.push("resources");
        }

        if changes.is_empty() {
            unchanged.push(serde_json::json!({
                "id": skill.id,
                "title": skill.title,
                "status": "unchanged"
            }));
        } else {
            changed.push(serde_json::json!({
                "id": skill.id,
                "title": skill.title,
                "status": "changed",
                "changes": changes,
                "resources": {
                    "added": resource_added,
                    "changed": resource_changed,
                    "removed": resource_removed
                }
            }));
        }
    }

    let skill_prefix = format!("{}::", input.pack_id);
    let removed: Vec<serde_json::Value> = active_rows
        .into_iter()
        .filter(|(stable_key, _)| !incoming_ids.contains(stable_key))
        .map(|(stable_key, _)| {
            let skill_id = stable_key
                .strip_prefix(skill_prefix.as_str())
                .unwrap_or(stable_key.as_str());
            serde_json::json!({
                "id": skill_id,
                "stable_key": stable_key,
                "status": "removed"
            })
        })
        .collect();
    let summary = serde_json::json!({
        "added": added.len(),
        "changed": changed.len(),
        "unchanged": unchanged.len(),
        "removed": removed.len()
    });

    Ok(serde_json::json!({
        "pack_id": input.pack_id,
        "incoming_version": input.version,
        "active_version": active_version,
        "manifest_sha256": manifest_sha256,
        "metadata_diff_available": metadata_diff_available,
        "metadata_changes": metadata_changes,
        "skills": {
            "added": added,
            "changed": changed,
            "unchanged": unchanged,
            "removed": removed
        },
        "summary": summary,
        "writes_database": false,
        "executes_content": false
    }))
}

pub fn preview_master_import_batch(
    p: &DataPaths,
    inputs: &[MasterImportInput],
) -> Result<serde_json::Value, LkeError> {
    if inputs.is_empty() || inputs.len() > 20 {
        return Err(LkeError::Input(
            "skill import preview batch must contain 1–20 manifests".into(),
        ));
    }

    let mut batch_versions = BTreeSet::new();
    let mut total_bytes = 0usize;
    let mut manifests = Vec::with_capacity(inputs.len());
    for input in inputs {
        let manifest_json = validate_master_import(input)?;
        if !batch_versions.insert((input.pack_id.clone(), input.version.clone())) {
            return Err(LkeError::Conflict(
                "batch contains the same pack version more than once".into(),
            ));
        }
        total_bytes = total_bytes.saturating_add(manifest_json.len());
        if total_bytes > 25 * 1024 * 1024 {
            return Err(LkeError::Quota(
                "skill import preview batch exceeds 25 MiB".into(),
            ));
        }
        manifests.push(serde_json::json!({
            "manifest_sha256": sha(manifest_json.as_bytes()),
            "pack_id": input.pack_id,
            "version": input.version,
            "source_url": input.source_url,
            "upstream_revision": input.upstream_revision,
            "source_path": input.source_path,
            "license_identifier": input.license_identifier,
            "license_candidate_eligible": valid_import_license(
                &input.license_identifier,
                input.license_text_sha256.as_deref(),
            ),
            "skill_count": input.skills.len(),
            "resource_count": input.resources.len()
        }));
    }

    let connection = open(&p.database())?;
    let (current_count, current_bytes): (i64, i64) = connection.query_row(
        "SELECT count(*),COALESCE(sum(length(CAST(manifest_json AS BLOB))),0)
         FROM master_imports",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let batch_count = inputs.len() as i64;
    let projected_count = current_count.saturating_add(batch_count);
    let projected_bytes = current_bytes.saturating_add(total_bytes as i64);
    if projected_count > 100 || projected_bytes > 25 * 1024 * 1024 {
        return Err(LkeError::Quota(
            "the complete preview batch exceeds remaining Master quarantine capacity".into(),
        ));
    }

    for input in inputs {
        let duplicate: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM master_imports WHERE pack_id=?1 AND version=?2)
               OR EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND version=?2)",
            rusqlite::params![input.pack_id, input.version],
            |row| row.get(0),
        )?;
        if duplicate {
            return Err(LkeError::Conflict(format!(
                "pack version {}@{} is already staged or installed",
                input.pack_id, input.version
            )));
        }
        let reserved_pack_id: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND origin<>'external')",
            [&input.pack_id],
            |row| row.get(0),
        )?;
        if reserved_pack_id {
            return Err(LkeError::Conflict(format!(
                "external imports cannot replace protected Master pack {}",
                input.pack_id
            )));
        }
    }

    Ok(serde_json::json!({
        "status": "would_be_quarantined",
        "manifest_count": inputs.len(),
        "manifests": manifests,
        "quarantine_capacity": {
            "current_imports": current_count,
            "projected_imports": projected_count,
            "current_bytes": current_bytes,
            "batch_bytes": total_bytes,
            "projected_bytes": projected_bytes
        },
        "writes_database": false,
        "executes_content": false,
        "note": "Each manifest must still be staged and reviewed separately. Re-run this preview if quarantine contents change."
    }))
}

pub fn stage_master_import_after_dashboard_auth(
    p: &DataPaths,
    input: &MasterImportInput,
) -> Result<serde_json::Value, LkeError> {
    let manifest_json = validate_master_import(input)?;
    let manifest_sha256 = sha(manifest_json.as_bytes());
    let import_id = Uuid::new_v4().to_string();
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (count, bytes): (i64, i64) = transaction.query_row(
        "SELECT count(*),COALESCE(sum(length(CAST(manifest_json AS BLOB))),0)
         FROM master_imports",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if count >= 100 || bytes.saturating_add(manifest_json.len() as i64) > 25 * 1024 * 1024 {
        return Err(LkeError::Quota(
            "Master import quarantine is at its bounded capacity".into(),
        ));
    }
    let exists: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_imports WHERE pack_id=?1 AND version=?2)
           OR EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND version=?2)",
        rusqlite::params![input.pack_id, input.version],
        |row| row.get(0),
    )?;
    if exists {
        return Err(LkeError::Conflict(
            "this pack version is already staged or installed".into(),
        ));
    }
    let reserved_pack_id: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND origin<>'external')",
        [&input.pack_id],
        |row| row.get(0),
    )?;
    if reserved_pack_id {
        return Err(LkeError::Conflict(
            "external imports cannot replace bundled or local Master packs".into(),
        ));
    }
    let created_at = now()?;
    transaction.execute(
        "INSERT INTO master_imports(
            import_id,pack_id,version,source_url,upstream_revision,source_path,
            license_identifier,license_text_sha256,manifest_json,manifest_sha256,
            status,review_notes,created_at,reviewed_at
         ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'quarantined',NULL,?11,NULL)",
        rusqlite::params![
            import_id,
            input.pack_id,
            input.version,
            input.source_url,
            input.upstream_revision,
            input.source_path,
            input.license_identifier,
            input.license_text_sha256,
            manifest_json,
            manifest_sha256,
            created_at,
        ],
    )?;
    audit(
        &transaction,
        "master",
        "master_import_quarantined",
        &import_id,
        created_at,
        &serde_json::json!({
            "manifest_sha256":manifest_sha256,
            "pack_id":input.pack_id,
            "version":input.version,
            "skill_count":input.skills.len(),
            "license_identifier":input.license_identifier
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "import_id":import_id,
        "pack_id":input.pack_id,
        "version":input.version,
        "manifest_sha256":manifest_sha256,
        "skill_count":input.skills.len(),
        "license_identifier":input.license_identifier,
        "status":"quarantined",
        "execution":"disabled"
    }))
}

pub fn list_master_imports(p: &DataPaths, limit: usize) -> Result<serde_json::Value, LkeError> {
    if !(1..=50).contains(&limit) {
        return Err(LkeError::Input("import list limit must be 1–50".into()));
    }
    let connection = open(&p.database())?;
    let total: i64 =
        connection.query_row("SELECT count(*) FROM master_imports", [], |row| row.get(0))?;
    let mut statement = connection.prepare(
        "SELECT import_id,pack_id,version,source_url,upstream_revision,source_path,
                license_identifier,license_text_sha256,manifest_sha256,status,
                review_notes,created_at,reviewed_at
         FROM master_imports ORDER BY created_at DESC,import_id LIMIT ?1",
    )?;
    let rows = statement.query_map([limit as i64], |row| {
        Ok(serde_json::json!({
            "import_id":row.get::<_,String>(0)?,
            "pack_id":row.get::<_,String>(1)?,
            "version":row.get::<_,String>(2)?,
            "source_url":row.get::<_,String>(3)?,
            "upstream_revision":row.get::<_,String>(4)?,
            "source_path":row.get::<_,String>(5)?,
            "license_identifier":row.get::<_,String>(6)?,
            "license_text_sha256":row.get::<_,Option<String>>(7)?,
            "manifest_sha256":row.get::<_,String>(8)?,
            "status":row.get::<_,String>(9)?,
            "review_notes":row.get::<_,Option<String>>(10)?,
            "created_at":row.get::<_,i64>(11)?,
            "reviewed_at":row.get::<_,Option<i64>>(12)?,
        }))
    })?;
    let imports = rows.collect::<Result<Vec<_>, _>>()?;
    Ok(serde_json::json!({
        "imports":imports,
        "total":total,
        "truncated":total as usize > limit
    }))
}

pub fn get_master_import_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
) -> Result<serde_json::Value, LkeError> {
    if import_id.len() > 128 || import_id.chars().any(char::is_control) {
        return Err(LkeError::Input("invalid import ID".into()));
    }
    let connection = open(&p.database())?;
    let row: Option<MasterImportRow> = connection
        .query_row(
            "SELECT import_id,pack_id,version,source_url,upstream_revision,source_path,
                    license_identifier,license_text_sha256,manifest_json,manifest_sha256,
                    status,created_at,reviewed_at
             FROM master_imports WHERE import_id=?1",
            [import_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                    row.get(10)?,
                    row.get(11)?,
                    row.get(12)?,
                ))
            },
        )
        .optional()?;
    let (
        id,
        pack_id,
        version,
        source_url,
        upstream_revision,
        source_path,
        license_identifier,
        license_text_sha256,
        manifest_json,
        manifest_sha256,
        status,
        created_at,
        reviewed_at,
    ) = row.ok_or_else(|| LkeError::NotFound("skill import not found".into()))?;
    let manifest: serde_json::Value = serde_json::from_str(&manifest_json)?;
    Ok(serde_json::json!({
        "import_id":id,
        "pack_id":pack_id,
        "version":version,
        "source_url":source_url,
        "upstream_revision":upstream_revision,
        "source_path":source_path,
        "license_identifier":license_identifier,
        "license_text_sha256":license_text_sha256,
        "manifest_sha256":manifest_sha256,
        "status":status,
        "created_at":created_at,
        "reviewed_at":reviewed_at,
        "manifest":manifest,
        "execution":"disabled"
    }))
}

pub fn revise_master_import_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
    expected_manifest_sha256: &str,
    input: &MasterImportInput,
) -> Result<serde_json::Value, LkeError> {
    if import_id.len() > 128
        || expected_manifest_sha256.len() != 64
        || !expected_manifest_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(LkeError::Input(
            "invalid quarantined import revision request".into(),
        ));
    }
    let manifest_json = validate_master_import(input)?;
    let new_hash = sha(manifest_json.as_bytes());
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current: Option<(String, String, String, String, i64)> = transaction
        .query_row(
            "SELECT pack_id,version,manifest_sha256,status,length(CAST(manifest_json AS BLOB))
         FROM master_imports WHERE import_id=?1",
            [import_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let (pack_id, version, current_hash, status, current_bytes) =
        current.ok_or_else(|| LkeError::NotFound("skill import not found".into()))?;
    if current_hash != expected_manifest_sha256 || status != "quarantined" {
        return Err(LkeError::Conflict(
            "only the exact quarantined manifest can be revised".into(),
        ));
    }
    if input.pack_id != pack_id || input.version != version {
        return Err(LkeError::Input(
            "a quarantined correction must retain its pack ID and version".into(),
        ));
    }
    let reserved_pack_id: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND origin<>'external')",
        [&pack_id],
        |row| row.get(0),
    )?;
    if reserved_pack_id {
        return Err(LkeError::Conflict(
            "external imports cannot replace bundled or local Master packs".into(),
        ));
    }
    let total_bytes: i64 = transaction.query_row(
        "SELECT COALESCE(sum(length(CAST(manifest_json AS BLOB))),0) FROM master_imports",
        [],
        |row| row.get(0),
    )?;
    if total_bytes
        .saturating_sub(current_bytes)
        .saturating_add(manifest_json.len() as i64)
        > 25 * 1024 * 1024
    {
        return Err(LkeError::Quota(
            "Master import quarantine is at its bounded capacity".into(),
        ));
    }
    let at = now()?;
    let changed = transaction.execute(
        "UPDATE master_imports SET
             source_url=?1,upstream_revision=?2,source_path=?3,license_identifier=?4,
             license_text_sha256=?5,manifest_json=?6,manifest_sha256=?7,
             review_notes=NULL,reviewed_at=NULL
         WHERE import_id=?8 AND manifest_sha256=?9 AND status='quarantined'",
        rusqlite::params![
            input.source_url,
            input.upstream_revision,
            input.source_path,
            input.license_identifier,
            input.license_text_sha256,
            manifest_json,
            new_hash,
            import_id,
            expected_manifest_sha256
        ],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "quarantined import changed during correction".into(),
        ));
    }
    audit(
        &transaction,
        "master",
        "master_import_manifest_revised",
        import_id,
        at,
        &serde_json::json!({
            "previous_manifest_sha256":current_hash,
            "manifest_sha256":new_hash,
            "pack_id":pack_id,
            "version":version
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "import_id":import_id,
        "pack_id":pack_id,
        "version":version,
        "manifest_sha256":new_hash,
        "status":"quarantined",
        "license_candidate_eligible":valid_import_license(
            &input.license_identifier,
            input.license_text_sha256.as_deref()
        ),
        "requires_new_review":true,
        "active":false
    }))
}

pub fn review_master_import_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
    expected_manifest_sha256: &str,
    decision: &str,
    license_reviewed: bool,
    notes: Option<&str>,
) -> Result<serde_json::Value, LkeError> {
    if import_id.len() > 128
        || expected_manifest_sha256.len() != 64
        || !expected_manifest_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
        || !["approve", "reject"].contains(&decision)
        || notes.is_some_and(|value| value.len() > 1000 || sensitive(value))
    {
        return Err(LkeError::Input("invalid skill import review".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, String, Option<String>, String)> = transaction
        .query_row(
            "SELECT manifest_sha256,license_identifier,license_text_sha256,status
           FROM master_imports WHERE import_id=?1",
            [import_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let (manifest_sha256, license_identifier, license_text_sha256, status) =
        row.ok_or_else(|| LkeError::NotFound("skill import not found".into()))?;
    if manifest_sha256 != expected_manifest_sha256 || status != "quarantined" {
        return Err(LkeError::Conflict(
            "import changed or is no longer awaiting review".into(),
        ));
    }
    if decision == "approve"
        && (!license_reviewed
            || !valid_import_license(&license_identifier, license_text_sha256.as_deref()))
    {
        return Err(LkeError::Input("approval requires an owner-confirmed recognized license and any required license text hash".into()));
    }
    let next_status = if decision == "approve" {
        "approved_pending_activation"
    } else {
        "rejected"
    };
    let at = now()?;
    let notes_json = notes.map(str::to_owned);
    let changed = transaction.execute(
        "UPDATE master_imports SET status=?1,review_notes=?2,reviewed_at=?3
         WHERE import_id=?4 AND manifest_sha256=?5 AND status='quarantined'",
        rusqlite::params![
            next_status,
            notes_json,
            at,
            import_id,
            expected_manifest_sha256
        ],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "import review lost a concurrent update".into(),
        ));
    }
    audit(
        &transaction,
        "master",
        if decision == "approve" {
            "master_import_license_approved"
        } else {
            "master_import_rejected"
        },
        import_id,
        at,
        &serde_json::json!({
            "manifest_sha256":manifest_sha256,
            "license_reviewed":license_reviewed,
            "notes_present":notes.is_some(),
            "result":next_status
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "import_id":import_id,
        "manifest_sha256":manifest_sha256,
        "status":next_status,
        "active":false,
        "execution":"disabled"
    }))
}

pub(crate) fn activate_master_import_in_transaction(
    transaction: &rusqlite::Transaction<'_>,
    import_id: &str,
    expected_manifest_sha256: &str,
    at: i64,
) -> Result<serde_json::Value, LkeError> {
    let row: Option<MasterImportActivationRow> = transaction
        .query_row(
            "SELECT pack_id,version,manifest_json,manifest_sha256,status,
                        license_identifier,license_text_sha256
                 FROM master_imports WHERE import_id=?1",
            [import_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            },
        )
        .optional()?;
    let (
        pack_id,
        version,
        manifest_json,
        manifest_sha256,
        status,
        license_identifier,
        license_text_sha256,
    ) = row.ok_or_else(|| LkeError::NotFound("skill import not found".into()))?;
    if manifest_sha256 != expected_manifest_sha256
        || !["approved_pending_activation", "activated"].contains(&status.as_str())
    {
        return Err(LkeError::Conflict(
            "import is not owner-approved for this exact manifest".into(),
        ));
    }
    if !valid_import_license(&license_identifier, license_text_sha256.as_deref()) {
        return Err(LkeError::Input(
            "import license is not eligible for activation".into(),
        ));
    }
    let manifest: MasterImportInput = serde_json::from_str(&manifest_json)?;
    let canonical = validate_master_import(&manifest)?;
    if sha(canonical.as_bytes()) != manifest_sha256
        || manifest.pack_id != pack_id
        || manifest.version != version
    {
        return Err(LkeError::Integrity(
            "staged import manifest no longer matches its owner-reviewed hash".into(),
        ));
    }
    let reserved_pack_id: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND origin<>'external')",
        [&pack_id],
        |row| row.get(0),
    )?;
    if reserved_pack_id {
        return Err(LkeError::Conflict(
            "external imports cannot replace bundled or local Master packs".into(),
        ));
    }
    let existing: Option<(String, String, String, i64)> = transaction
        .query_row(
            "SELECT manifest_sha256,origin,review_state,active
             FROM master_packs WHERE pack_id=?1 AND version=?2",
            rusqlite::params![pack_id, version],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    if let Some((installed_hash, origin, review_state, active)) = &existing {
        if installed_hash != &manifest_sha256
            || origin != "external"
            || review_state != "owner_approved"
        {
            return Err(LkeError::Conflict(
                "installed pack version does not match the reviewed import".into(),
            ));
        }
        if *active == 1 && status == "activated" {
            return Ok(serde_json::json!({
                "import_id":import_id,
                "pack_id":pack_id,
                "version":version,
                "manifest_sha256":manifest_sha256,
                "status":"activated",
                "active":true,
                "execution":"disabled"
            }));
        }
    }
    transaction.execute(
        "UPDATE master_skills SET active=0,status='superseded'
         WHERE pack_id=?1 AND active=1 AND version<>?2",
        rusqlite::params![pack_id, version],
    )?;
    transaction.execute(
        "UPDATE master_packs SET active=0 WHERE pack_id=?1 AND active=1 AND version<>?2",
        rusqlite::params![pack_id, version],
    )?;
    transaction.execute(
        "UPDATE master_imports SET status='approved_pending_activation'
         WHERE pack_id=?1 AND status='activated' AND version<>?2",
        rusqlite::params![pack_id, version],
    )?;
    if existing.is_none() {
        transaction.execute(
            "INSERT INTO master_packs(pack_id,version,origin,review_state,manifest_sha256,active)
             VALUES(?1,?2,'external','owner_approved',?3,0)",
            rusqlite::params![pack_id, version, manifest_sha256],
        )?;
        for skill in &manifest.skills {
            let stable_key = format!("{}::{}", pack_id, skill.id);
            let content = serde_json::json!({
                "id":stable_key,
                "title":skill.title,
                "description":skill.description,
                "version":version,
                "origin":"external",
                "trust":"owner_approved",
                "status":"active",
                "protected":false,
                "triggers":[],
                "steps":[skill.content_markdown],
                "anti_patterns":[],
                "verification":[],
                "related":[],
                "requires":[],
                "source":{
                    "kind":"external",
                    "path":manifest.source_path,
                    "url":manifest.source_url,
                    "revision":manifest.upstream_revision
                },
                "execution":"text_only",
                "license_state":"owner_reviewed",
                "license_identifier":manifest.license_identifier,
                "content_markdown":skill.content_markdown
            });
            transaction.execute(
                "INSERT INTO master_skills(skill_id,pack_id,version,title,description,
                    content_json,trust_state,status,protected,active)
                 VALUES(?1,?2,?3,?4,?5,?6,'owner_approved','inactive',0,0)",
                rusqlite::params![
                    stable_key,
                    pack_id,
                    version,
                    skill.title,
                    skill.description,
                    serde_json::to_string(&content)?,
                ],
            )?;
            transaction.execute(
                "INSERT INTO master_fts(kind,item_id,title,description) VALUES('skill',?1,?2,?3)",
                rusqlite::params![stable_key, skill.title, skill.description],
            )?;
        }
    }
    for skill in &manifest.skills {
        let stable_key = format!("{}::{}", pack_id, skill.id);
        transaction.execute(
            "DELETE FROM master_skill_resources WHERE skill_id=?1 AND version=?2",
            rusqlite::params![stable_key, version],
        )?;
    }
    for resource in &manifest.resources {
        let stable_key = format!("{}::{}", pack_id, resource.skill_id);
        let content_sha256 = sha(resource.content_text.as_bytes());
        transaction.execute(
            "INSERT INTO master_skill_resources(
                skill_id,version,resource_id,normalized_rel_path,media_type,content_sha256,
                content_text,byte_len,execution_policy
             ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'text_only')",
            rusqlite::params![
                stable_key,
                version,
                resource.resource_id,
                resource.path,
                resource.media_type,
                content_sha256,
                resource.content_text,
                resource.content_text.len() as i64
            ],
        )?;
    }
    transaction.execute(
        "UPDATE master_packs SET active=1 WHERE pack_id=?1 AND version=?2",
        rusqlite::params![pack_id, version],
    )?;
    let active_skills = transaction.execute(
        "UPDATE master_skills SET active=1,status='active',trust_state='owner_approved'
         WHERE pack_id=?1 AND version=?2",
        rusqlite::params![pack_id, version],
    )?;
    if active_skills != manifest.skills.len() {
        return Err(LkeError::Integrity(
            "installed pack skill count does not match its reviewed manifest".into(),
        ));
    }
    let changed = transaction.execute(
        "UPDATE master_imports SET status='activated',reviewed_at=?1
         WHERE import_id=?2 AND manifest_sha256=?3
           AND status IN('approved_pending_activation','activated')",
        rusqlite::params![at, import_id, manifest_sha256],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "skill import changed during activation".into(),
        ));
    }
    transaction.execute(
        "INSERT INTO master_pack_activation_history(
            import_id,pack_id,version,manifest_sha256,event_type,created_at
         ) VALUES(?1,?2,?3,?4,'activated',?5)",
        rusqlite::params![import_id, pack_id, version, manifest_sha256, at],
    )?;
    audit(
        transaction,
        "master",
        "master_import_activated",
        import_id,
        at,
        &serde_json::json!({
            "manifest_sha256":manifest_sha256,
            "pack_id":pack_id,
            "version":version,
            "skill_count":manifest.skills.len(),
            "license_identifier":license_identifier
        })
        .to_string(),
    )?;
    Ok(serde_json::json!({
        "import_id":import_id,
        "pack_id":pack_id,
        "version":version,
        "manifest_sha256":manifest_sha256,
        "status":"activated",
        "active":true,
        "skill_count":active_skills,
        "execution":"disabled"
    }))
}

pub fn activate_master_import_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
    expected_manifest_sha256: &str,
) -> Result<serde_json::Value, LkeError> {
    if expected_manifest_sha256.len() != 64
        || !expected_manifest_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(LkeError::Input("invalid skill import manifest hash".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let result = activate_master_import_in_transaction(
        &transaction,
        import_id,
        expected_manifest_sha256,
        now()?,
    )?;
    transaction.commit()?;
    Ok(result)
}

pub fn rollback_master_import_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
    expected_manifest_sha256: &str,
) -> Result<serde_json::Value, LkeError> {
    if expected_manifest_sha256.len() != 64
        || !expected_manifest_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(LkeError::Input("invalid skill import manifest hash".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, String, String)> = transaction
        .query_row(
            "SELECT pack_id,version,status FROM master_imports
             WHERE import_id=?1 AND manifest_sha256=?2",
            rusqlite::params![import_id, expected_manifest_sha256],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let (pack_id, version, status) =
        row.ok_or_else(|| LkeError::NotFound("skill import not found".into()))?;
    if status != "activated" {
        return Err(LkeError::Conflict(
            "only the active approved pack version can be rolled back".into(),
        ));
    }
    let active: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_packs WHERE pack_id=?1 AND version=?2 AND active=1)",
        rusqlite::params![pack_id, version],
        |row| row.get(0),
    )?;
    if !active {
        return Err(LkeError::Conflict(
            "approved import is not the active pack version".into(),
        ));
    }
    let previous: Option<(String, String)> = transaction
        .query_row(
            "SELECT i.import_id,i.manifest_sha256
             FROM master_pack_activation_history h
             JOIN master_imports i ON i.import_id=h.import_id
             JOIN master_packs p ON p.pack_id=i.pack_id AND p.version=i.version
             WHERE h.pack_id=?1 AND h.import_id<>?2 AND h.event_type='activated'
               AND h.event_id=(
                   SELECT max(latest.event_id)
                   FROM master_pack_activation_history latest
                   WHERE latest.import_id=h.import_id
               )
               AND i.status='approved_pending_activation'
               AND p.origin='external' AND p.active=0
             ORDER BY h.event_id DESC LIMIT 1",
            rusqlite::params![pack_id, import_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let at = now()?;
    let result = if let Some((previous_id, previous_hash)) = previous {
        let activated =
            activate_master_import_in_transaction(&transaction, &previous_id, &previous_hash, at)?;
        transaction.execute(
            "INSERT INTO master_pack_activation_history(
                import_id,pack_id,version,manifest_sha256,event_type,created_at
             ) VALUES(?1,?2,?3,?4,'rolled_back',?5)",
            rusqlite::params![import_id, pack_id, version, expected_manifest_sha256, at],
        )?;
        audit(
            &transaction,
            "master",
            "master_import_rolled_back",
            import_id,
            at,
            &serde_json::json!({
                "from_version":version,
                "to_version":activated["version"],
                "restored_import_id":previous_id,
                "manifest_sha256":expected_manifest_sha256
            })
            .to_string(),
        )?;
        serde_json::json!({
            "import_id":import_id,
            "status":"rolled_back",
            "active_version":activated["version"],
            "restored_import_id":previous_id,
            "active":true
        })
    } else {
        transaction.execute(
            "UPDATE master_skills SET active=0,status='revoked'
             WHERE pack_id=?1 AND version=?2 AND active=1",
            rusqlite::params![pack_id, version],
        )?;
        transaction.execute(
            "UPDATE master_packs SET active=0 WHERE pack_id=?1 AND version=?2 AND active=1",
            rusqlite::params![pack_id, version],
        )?;
        transaction.execute(
            "UPDATE master_imports SET status='approved_pending_activation'
             WHERE import_id=?1 AND manifest_sha256=?2 AND status='activated'",
            rusqlite::params![import_id, expected_manifest_sha256],
        )?;
        transaction.execute(
            "INSERT INTO master_pack_activation_history(
                import_id,pack_id,version,manifest_sha256,event_type,created_at
             ) VALUES(?1,?2,?3,?4,'disabled',?5)",
            rusqlite::params![import_id, pack_id, version, expected_manifest_sha256, at],
        )?;
        audit(
            &transaction,
            "master",
            "master_import_rolled_back",
            import_id,
            at,
            &serde_json::json!({
                "from_version":version,
                "to_version":null,
                "manifest_sha256":expected_manifest_sha256
            })
            .to_string(),
        )?;
        serde_json::json!({
            "import_id":import_id,
            "status":"rolled_back",
            "active_version":null,
            "active":false
        })
    };
    transaction.commit()?;
    Ok(result)
}

pub fn revoke_master_import_after_dashboard_auth(
    p: &DataPaths,
    import_id: &str,
    expected_manifest_sha256: &str,
) -> Result<serde_json::Value, LkeError> {
    if expected_manifest_sha256.len() != 64
        || !expected_manifest_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(LkeError::Input("invalid skill import manifest hash".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, String, String, String, i64)> = transaction
        .query_row(
            "SELECT i.pack_id,i.version,i.status,p.origin,p.active
             FROM master_imports i JOIN master_packs p
               ON p.pack_id=i.pack_id AND p.version=i.version
             WHERE i.import_id=?1 AND i.manifest_sha256=?2",
            rusqlite::params![import_id, expected_manifest_sha256],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let (pack_id, version, status, origin, active) =
        row.ok_or_else(|| LkeError::NotFound("installed skill import not found".into()))?;
    if origin != "external" {
        return Err(LkeError::Conflict(
            "bundled or local Master packs cannot be revoked through external import controls"
                .into(),
        ));
    }
    if !["activated", "approved_pending_activation"].contains(&status.as_str()) {
        return Err(LkeError::Conflict(
            "only an installed, owner-reviewed external version can be revoked".into(),
        ));
    }
    let at = now()?;
    transaction.execute(
        "UPDATE master_skills SET active=0,status='revoked'
         WHERE pack_id=?1 AND version=?2",
        rusqlite::params![pack_id, version],
    )?;
    transaction.execute(
        "UPDATE master_packs SET active=0,review_state='revoked'
         WHERE pack_id=?1 AND version=?2 AND origin='external'",
        rusqlite::params![pack_id, version],
    )?;
    let changed = transaction.execute(
        "UPDATE master_imports SET status='rejected',review_notes='revoked by owner',reviewed_at=?1
         WHERE import_id=?2 AND manifest_sha256=?3
           AND status IN('activated','approved_pending_activation')",
        rusqlite::params![at, import_id, expected_manifest_sha256],
    )?;
    if changed != 1 {
        return Err(LkeError::Conflict(
            "skill import changed during revocation".into(),
        ));
    }
    transaction.execute(
        "INSERT INTO master_pack_activation_history(
            import_id,pack_id,version,manifest_sha256,event_type,created_at
         ) VALUES(?1,?2,?3,?4,'disabled',?5)",
        rusqlite::params![import_id, pack_id, version, expected_manifest_sha256, at],
    )?;
    audit(
        &transaction,
        "master",
        "master_import_revoked",
        import_id,
        at,
        &serde_json::json!({
            "pack_id":pack_id,
            "version":version,
            "manifest_sha256":expected_manifest_sha256,
            "was_active":active==1
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "import_id":import_id,
        "pack_id":pack_id,
        "version":version,
        "status":"revoked",
        "active":false,
        "execution":"disabled"
    }))
}

pub fn master_skill_inventory(p: &DataPaths, limit: usize) -> Result<serde_json::Value, LkeError> {
    master_skill_inventory_page(p, 0, limit, None)
}

pub fn master_skill_inventory_page(
    p: &DataPaths,
    offset: usize,
    limit: usize,
    query: Option<&str>,
) -> Result<serde_json::Value, LkeError> {
    if !(1..=50).contains(&limit) || offset > 100_000 {
        return Err(LkeError::Input(
            "skill inventory page is out of range".into(),
        ));
    }
    if query.is_some_and(|value| value.len() > 256 || value.chars().any(char::is_control)) {
        return Err(LkeError::Input("skill inventory query is invalid".into()));
    }
    let query = query.map(str::trim).filter(|value| !value.is_empty());
    let connection = open(&p.database())?;
    let pack_count: i64 =
        connection.query_row("SELECT count(*) FROM master_packs", [], |row| row.get(0))?;
    let active_pack_count: i64 = connection.query_row(
        "SELECT count(*) FROM master_packs WHERE active=1",
        [],
        |row| row.get(0),
    )?;
    let mut pack_statement = connection.prepare(
        "SELECT p.pack_id,p.version,p.origin,p.review_state,p.manifest_sha256,p.active,
                count(s.skill_id),coalesce(sum(CASE WHEN s.active=1 THEN 1 ELSE 0 END),0)
         FROM master_packs p LEFT JOIN master_skills s
           ON s.pack_id=p.pack_id AND s.version=p.version
         GROUP BY p.pack_id,p.version
         ORDER BY p.active DESC,p.origin,p.pack_id,p.version DESC LIMIT ?1",
    )?;
    let packs = pack_statement
        .query_map([limit as i64], |row| {
            Ok(serde_json::json!({
                "pack_id":row.get::<_,String>(0)?,
                "version":row.get::<_,String>(1)?,
                "origin":row.get::<_,String>(2)?,
                "review_state":row.get::<_,String>(3)?,
                "manifest_sha256":row.get::<_,String>(4)?,
                "active":row.get::<_,i64>(5)?==1,
                "skill_count":row.get::<_,i64>(6)?,
                "active_skills":row.get::<_,i64>(7)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let pack = packs.first().cloned();

    let skill_count: i64 = connection.query_row(
        "SELECT count(*) FROM master_skills s JOIN master_packs p
           ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE (p.active=1 OR p.origin='original')
           AND (?1 IS NULL OR instr(lower(s.title||' '||s.description),lower(?1))>0)",
        [query],
        |row| row.get(0),
    )?;
    let mut skill_statement = connection.prepare(
        "SELECT s.skill_id,s.version,s.title,s.description,s.trust_state,s.status,
                s.protected,s.active,s.content_json,s.pack_id
         FROM master_skills s JOIN master_packs p
           ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE (p.active=1 OR p.origin='original')
           AND (?1 IS NULL OR instr(lower(s.title||' '||s.description),lower(?1))>0)
         ORDER BY p.active DESC,p.origin,p.pack_id,s.version DESC,s.skill_id LIMIT ?2 OFFSET ?3",
    )?;
    let skills = skill_statement
        .query_map(rusqlite::params![query, limit as i64, offset as i64], |row| {
            let content_json: String = row.get(8)?;
            let mut content: serde_json::Value =
                serde_json::from_str(&content_json).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        8,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?;
            let trust_state: String = row.get(4)?;
            let status: String = row.get(5)?;
            let protected = row.get::<_, i64>(6)? == 1;
            content["trust"] = serde_json::json!(trust_state.as_str());
            content["status"] = serde_json::json!(status.as_str());
            content["protected"] = serde_json::json!(protected);
            Ok(serde_json::json!({
                "stable_key":row.get::<_,String>(0)?,
                "revision":row.get::<_,String>(1)?,
                "title":row.get::<_,String>(2)?,
                "description":row.get::<_,String>(3)?,
                "trust_state":trust_state,
                "status":status,
                "protected":protected,
                "license_state":content.get("license_state").and_then(|value|value.as_str()).unwrap_or("repository_license_undecided"),
                "license_identifier":content.get("license_identifier").and_then(|value|value.as_str()),
                "active":row.get::<_,i64>(7)?==1,
                "pack_id":row.get::<_,String>(9)?,
                "pack_version":row.get::<_,String>(1)?,
                "skill":content
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let planned_topics: i64 =
        connection.query_row("SELECT count(*) FROM master_catalog", [], |row| row.get(0))?;
    let next_offset = if offset.saturating_add(skills.len()) < skill_count as usize {
        Some(offset.saturating_add(skills.len()))
    } else {
        None
    };
    let truncated = next_offset.is_some();
    Ok(serde_json::json!({
        "pack":pack,
        "packs":packs,
        "packs_total":pack_count,
        "active_packs":active_pack_count,
        "packs_truncated":pack_count>limit as i64,
        "skills":skills,
        "skill_count":skill_count,
        "offset":offset,
        "query":query.unwrap_or(""),
        "next_offset":next_offset,
        "truncated":truncated,
        "planned_topics":planned_topics
    }))
}

pub(crate) fn validate_skill_dependencies(skills: &[serde_json::Value]) -> Result<(), LkeError> {
    let mut graph = BTreeMap::<String, Vec<String>>::new();
    for skill in skills {
        let key = skill
            .get("id")
            .and_then(|value| value.as_str())
            .ok_or_else(|| LkeError::Integrity("skill ID is missing".into()))?
            .to_string();
        let dependencies = skill
            .get("requires")
            .and_then(|value| value.as_array())
            .ok_or_else(|| LkeError::Integrity("skill dependencies are missing".into()))?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_string)
                    .ok_or_else(|| LkeError::Integrity("skill dependency ID is invalid".into()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        graph.insert(key, dependencies);
    }
    let mut indegree: BTreeMap<String, usize> = graph.keys().map(|key| (key.clone(), 0)).collect();
    let mut dependents = BTreeMap::<String, Vec<String>>::new();
    for (key, dependencies) in &graph {
        for dependency in dependencies {
            if !graph.contains_key(dependency) {
                return Err(LkeError::Integrity(format!(
                    "skill {key} requires missing skill {dependency}"
                )));
            }
            *indegree
                .get_mut(key)
                .ok_or_else(|| LkeError::Integrity("skill graph is incomplete".into()))? += 1;
            dependents
                .entry(dependency.clone())
                .or_default()
                .push(key.clone());
        }
    }
    let mut ready: VecDeque<String> = indegree
        .iter()
        .filter(|(_, degree)| **degree == 0)
        .map(|(key, _)| key.clone())
        .collect();
    let mut visited = 0usize;
    while let Some(key) = ready.pop_front() {
        visited += 1;
        if let Some(items) = dependents.get(&key) {
            for item in items {
                let degree = indegree
                    .get_mut(item)
                    .ok_or_else(|| LkeError::Integrity("skill graph is incomplete".into()))?;
                *degree -= 1;
                if *degree == 0 {
                    ready.push_back(item.clone());
                }
            }
        }
    }
    if visited != graph.len() {
        return Err(LkeError::Integrity(
            "skill requires graph contains a cycle".into(),
        ));
    }
    Ok(())
}

pub fn approve_bundled_skills_after_dashboard_auth(
    p: &DataPaths,
    expected_manifest_sha256: &str,
) -> Result<serde_json::Value, LkeError> {
    if expected_manifest_sha256.len() != 64 {
        return Err(LkeError::Input("invalid starter pack manifest hash".into()));
    }
    let embedded = crate::seed::validate_embedded()?.manifest_sha256;
    if embedded != expected_manifest_sha256 {
        return Err(LkeError::Conflict(
            "starter pack changed; refresh the review before activation".into(),
        ));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let pack: Option<(String, String, String, String, i64)> = transaction
        .query_row(
            "SELECT pack_id,version,origin,review_state,active FROM master_packs
             WHERE manifest_sha256=?1 ORDER BY version DESC LIMIT 1",
            [expected_manifest_sha256],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let (pack_id, version, origin, review_state, active) =
        pack.ok_or_else(|| LkeError::NotFound("starter pack not found".into()))?;
    if origin != "original" || review_state != "review_required" || active != 0 {
        return Err(LkeError::Conflict(
            "starter pack is not awaiting first owner review".into(),
        ));
    }
    let (_, embedded_pack, _) = crate::seed::embedded_values()?;
    let embedded_skills = embedded_pack["skills"]
        .as_array()
        .ok_or_else(|| LkeError::Integrity("embedded starter skills missing".into()))?;
    let expected: BTreeMap<String, serde_json::Value> = embedded_skills
        .iter()
        .map(|skill| {
            let key = skill
                .get("id")
                .and_then(|value| value.as_str())
                .ok_or_else(|| LkeError::Integrity("embedded skill ID missing".into()))?;
            Ok((key.to_string(), skill.clone()))
        })
        .collect::<Result<_, LkeError>>()?;
    let mut statement = transaction.prepare(
        "SELECT skill_id,title,description,content_json FROM master_skills
         WHERE pack_id=?1 AND version=?2 ORDER BY skill_id",
    )?;
    let rows = statement.query_map(rusqlite::params![pack_id, version], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;
    let stored_rows = rows.collect::<Result<Vec<_>, _>>()?;
    drop(statement);
    if stored_rows.is_empty() || stored_rows.len() > 1000 || stored_rows.len() != expected.len() {
        return Err(LkeError::Integrity(
            "starter skill pack count is outside bounds".into(),
        ));
    }
    let mut skills = Vec::with_capacity(stored_rows.len());
    for (key, title, description, raw) in stored_rows {
        let content: serde_json::Value = serde_json::from_str(&raw)?;
        let expected_content = expected.get(&key).ok_or_else(|| {
            LkeError::Integrity("stored starter skill is not in the manifest".into())
        })?;
        if &content != expected_content
            || content.get("id").and_then(|value| value.as_str()) != Some(key.as_str())
            || content.get("title").and_then(|value| value.as_str()) != Some(title.as_str())
            || content.get("description").and_then(|value| value.as_str())
                != Some(description.as_str())
        {
            return Err(LkeError::Integrity(
                "stored starter skill differs from its reviewed manifest".into(),
            ));
        }
        skills.push(content);
    }
    for skill in &skills {
        if skill.get("origin").and_then(|value| value.as_str()) != Some("original")
            || skill.get("execution").and_then(|value| value.as_str()) != Some("text_only")
            || skill
                .get("source")
                .and_then(|value| value.get("kind"))
                .and_then(|value| value.as_str())
                != Some("local_authored")
        {
            return Err(LkeError::Integrity(
                "starter pack contains non-original or executable guidance".into(),
            ));
        }
    }
    validate_skill_dependencies(&skills)?;
    let other_active: i64 = transaction.query_row(
        "SELECT count(*) FROM master_packs WHERE active=1 AND NOT(pack_id=?1 AND version=?2)",
        rusqlite::params![pack_id, version],
        |row| row.get(0),
    )?;
    if other_active != 0 {
        return Err(LkeError::Conflict(
            "disable the currently active pack before activating a new baseline".into(),
        ));
    }
    let at = now()?;
    let changed = transaction.execute(
        "UPDATE master_skills SET trust_state='owner_approved',status='active',active=1
         WHERE pack_id=?1 AND version=?2 AND active=0 AND trust_state='review_required'",
        rusqlite::params![pack_id, version],
    )?;
    if changed != skills.len() {
        return Err(LkeError::Conflict(
            "starter skill set changed; reload the review".into(),
        ));
    }
    transaction.execute(
        "UPDATE master_packs SET review_state='owner_approved',active=1
         WHERE pack_id=?1 AND version=?2 AND active=0",
        rusqlite::params![pack_id, version],
    )?;
    audit(
        &transaction,
        "master",
        "skill.pack.activate",
        &pack_id,
        at,
        &serde_json::json!({"version":version,"manifest_sha256":expected_manifest_sha256,"skills":changed}).to_string()
    )?;
    transaction.commit()?;
    master_skill_inventory(p, 50)
}

pub fn list_active_skills(
    p: &DataPaths,
    domain: Option<&str>,
    query: Option<&str>,
    offset: usize,
    limit: usize,
) -> Result<Vec<serde_json::Value>, LkeError> {
    if !(1..=50).contains(&limit)
        || offset > 10_000
        || domain.is_some_and(|value| {
            value.is_empty()
                || value.len() > 64
                || !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
        || query.is_some_and(|value| value.trim().is_empty() || value.len() > 512)
    {
        return Err(LkeError::Input("invalid skill list/search bounds".into()));
    }
    let fts = query.and_then(skill_fts_query);
    if query.is_some() && fts.is_none() {
        return Ok(Vec::new());
    }
    let connection = open(&p.database())?;
    let skills = active_skills_query(&connection, domain, fts.as_deref(), limit, offset)?;
    Ok(skills
        .iter()
        .map(|skill| skill_value(skill, false))
        .collect())
}

#[derive(Debug, Clone)]
pub struct AgentSkillExport {
    pub directory_name: String,
    pub skill_md: String,
    pub resources: Vec<AgentSkillExportResource>,
}

#[derive(Debug, Clone)]
pub struct AgentSkillExportResource {
    pub path: String,
    pub content_text: String,
}

pub fn export_agent_skill(p: &DataPaths, stable_key: &str) -> Result<AgentSkillExport, LkeError> {
    if stable_key.trim().is_empty() || stable_key.len() > 128 {
        return Err(LkeError::Input("invalid skill key".into()));
    }
    let connection = open(&p.database())?;
    let skill = active_skill_by_id(&connection, stable_key)?
        .ok_or_else(|| LkeError::NotFound("active skill not found or not owner-approved".into()))?;
    let directory_name = agent_skill_directory_name(&skill.stable_key);
    if skill.description.trim().is_empty() || skill.description.chars().count() > 1024 {
        return Err(LkeError::Input(
            "Agent Skills export requires a non-empty description of at most 1024 characters"
                .into(),
        ));
    }
    let body = agent_skill_body(&skill)?;
    if body.trim().is_empty() {
        return Err(LkeError::Integrity(
            "active skill has no exportable instructions".into(),
        ));
    }
    let license = skill
        .content
        .get("license_identifier")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty());
    let mut skill_md = format!(
        "---\nname: {}\ndescription: {}\n",
        directory_name,
        yaml_double_quoted(&skill.description)
    );
    if let Some(license) = license {
        if license.chars().count() > 500 {
            return Err(LkeError::Integrity(
                "stored skill license metadata exceeds export limits".into(),
            ));
        }
        skill_md.push_str(&format!("license: {}\n", yaml_double_quoted(license)));
    }
    skill_md.push_str("metadata:\n");
    for (key, value) in [
        ("lke-stable-key", skill.stable_key.as_str()),
        ("lke-version", skill.revision.as_str()),
        (
            "lke-origin",
            skill
                .content
                .get("origin")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("original"),
        ),
    ] {
        skill_md.push_str(&format!("  {key}: {}\n", yaml_double_quoted(value)));
    }
    skill_md.push_str("---\n\n");
    skill_md.push_str(&body);
    if !skill_md.ends_with('\n') {
        skill_md.push('\n');
    }
    if skill_md.len() > 40 * 1024 {
        return Err(LkeError::Quota(
            "Agent Skills SKILL.md export exceeds 40 KiB".into(),
        ));
    }

    let mut statement = connection.prepare(
        "SELECT normalized_rel_path,media_type,content_sha256,content_text,byte_len
         FROM master_skill_resources
         WHERE skill_id=?1 AND version=?2
         ORDER BY normalized_rel_path",
    )?;
    let mut rows = statement.query(rusqlite::params![skill.stable_key, skill.revision])?;
    let mut resources = Vec::new();
    let mut resource_bytes = 0usize;
    while let Some(row) = rows.next()? {
        if resources.len() >= 100 {
            return Err(LkeError::Quota(
                "Agent Skills export exceeds 100 text resources".into(),
            ));
        }
        let path: String = row.get(0)?;
        let media_type: String = row.get(1)?;
        let expected_hash: String = row.get(2)?;
        let content_text: String = row.get(3)?;
        let byte_len: i64 = row.get(4)?;
        if !safe_import_resource_path(&path)
            || expected_resource_media_type(&path) != media_type
            || byte_len < 0
            || content_text.len() as i64 != byte_len
            || content_text.len() > MAX_SKILL_RESOURCE_BYTES
            || sha(content_text.as_bytes()) != expected_hash
            || content_text
                .chars()
                .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
        {
            return Err(LkeError::Integrity(
                "stored skill resource failed export validation".into(),
            ));
        }
        resource_bytes = resource_bytes.saturating_add(content_text.len());
        if resource_bytes > 220 * 1024 {
            return Err(LkeError::Quota(
                "Agent Skills resources exceed the export size limit".into(),
            ));
        }
        resources.push(AgentSkillExportResource { path, content_text });
    }
    Ok(AgentSkillExport {
        directory_name,
        skill_md,
        resources,
    })
}

pub(crate) fn agent_skill_directory_name(stable_key: &str) -> String {
    let mut slug = String::new();
    for character in stable_key.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= 47 {
            break;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        slug.push_str("skill");
    }
    format!("{slug}-{}", &sha(stable_key.as_bytes())[..16])
}

pub(crate) fn yaml_double_quoted(value: &str) -> String {
    let mut output = String::from("\"");
    for character in value.chars() {
        match character {
            '\\' => output.push_str("\\\\"),
            '"' => output.push_str("\\\""),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character.is_control() && (character as u32) <= 0xffff => {
                output.push_str(&format!("\\u{:04X}", character as u32));
            }
            character if character.is_control() => {
                output.push_str(&format!("\\U{:08X}", character as u32));
            }
            character => output.push(character),
        }
    }
    output.push('"');
    output
}

pub(crate) fn agent_skill_body(skill: &ActiveSkill) -> Result<String, LkeError> {
    if let Some(markdown) = skill
        .content
        .get("content_markdown")
        .and_then(serde_json::Value::as_str)
        .filter(|markdown| !markdown.trim().is_empty())
    {
        return Ok(markdown.to_string());
    }
    let mut body = format!("# {}\n\n{}\n", skill.title, skill.description);
    for (key, heading) in [
        ("triggers", "When to use"),
        ("steps", "Instructions"),
        ("anti_patterns", "Avoid"),
        ("verification", "Verification"),
        ("related", "Related skills"),
    ] {
        let Some(values) = skill.content.get(key).and_then(serde_json::Value::as_array) else {
            continue;
        };
        if values.is_empty() {
            continue;
        }
        body.push_str(&format!("\n## {heading}\n\n"));
        for value in values {
            let item = value.as_str().ok_or_else(|| {
                LkeError::Integrity("stored skill contains a non-text list item".into())
            })?;
            body.push_str("- ");
            body.push_str(item);
            body.push('\n');
        }
    }
    Ok(body)
}

pub fn get_active_skill(p: &DataPaths, stable_key: &str) -> Result<serde_json::Value, LkeError> {
    if stable_key.trim().is_empty() || stable_key.len() > 128 {
        return Err(LkeError::Input("invalid skill key".into()));
    }
    let connection = open(&p.database())?;
    let skill = active_skill_by_id(&connection, stable_key)?
        .ok_or_else(|| LkeError::NotFound("active skill not found".into()))?;
    Ok(skill_value(&skill, true))
}

pub fn get_active_skill_resource(
    p: &DataPaths,
    stable_key: &str,
    version: &str,
    resource_id: &str,
) -> Result<serde_json::Value, LkeError> {
    if stable_key.trim().is_empty()
        || stable_key.len() > 128
        || version.trim().is_empty()
        || version.len() > 64
        || !import_slug(resource_id, 128)
    {
        return Err(LkeError::Input("invalid skill resource request".into()));
    }
    let connection = open(&p.database())?;
    let resource: Option<(String, String, String, String, i64)> = connection
        .query_row(
            "SELECT r.normalized_rel_path,r.media_type,r.content_sha256,r.content_text,r.byte_len
             FROM master_skill_resources r
             JOIN master_skills s ON s.skill_id=r.skill_id AND s.version=r.version
             JOIN master_packs p ON p.pack_id=s.pack_id AND p.version=s.version
             WHERE r.skill_id=?1 AND r.version=?2 AND r.resource_id=?3
               AND s.active=1 AND p.active=1 AND s.trust_state='owner_approved'",
            rusqlite::params![stable_key, version, resource_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let (path, media_type, expected_hash, content, byte_len) =
        resource.ok_or_else(|| LkeError::NotFound("active skill resource not found".into()))?;
    if content.len() as i64 != byte_len || sha(content.as_bytes()) != expected_hash {
        return Err(LkeError::Integrity(
            "skill resource hash or length check failed".into(),
        ));
    }
    if content.len() > MAX_SKILL_RESOURCE_BYTES {
        return Err(LkeError::Integrity(
            "stored skill resource exceeds the read limit".into(),
        ));
    }
    Ok(serde_json::json!({
        "stable_key":stable_key,
        "revision":version,
        "resource_id":resource_id,
        "path":path,
        "media_type":media_type,
        "sha256":expected_hash,
        "byte_len":byte_len,
        "execution":"text_only",
        "content":content
    }))
}

pub(crate) fn skill_tokens(text: &str) -> BTreeSet<String> {
    text.split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|term| term.len() >= 2)
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Filler words that must not make a skill eligible or inflate its task score.
const ROUTE_STOPWORDS: &[&str] = &[
    "about", "after", "all", "an", "and", "any", "app", "are", "as", "at", "base", "be", "before",
    "but", "by", "can", "do", "does", "for", "from", "get", "has", "have", "how", "if", "in",
    "into", "is", "it", "its", "large", "long", "make", "me", "more", "my", "new", "no", "not",
    "of", "on", "or", "our", "out", "should", "some", "starts", "task", "that", "the", "their",
    "them", "then", "there", "these", "this", "to", "up", "us", "use", "using", "was", "we",
    "what", "when", "where", "which", "will", "with", "would", "you", "your",
];
const BUNDLED_DESCRIPTION_PREFIX: &str = "Original LKE baseline guidance:";
const MAX_ROUTE_SCANNED_SKILLS: usize = 2000;
const MAX_ROUTE_CANDIDATES: usize = 200;

pub(crate) fn route_terms(text: &str) -> BTreeSet<String> {
    let mut terms = skill_tokens(text);
    terms.retain(|term| !ROUTE_STOPWORDS.contains(&term.as_str()));
    terms
}

/// Curated routing metadata: local stable key, title, description and triggers.
/// Instruction bodies, JSON field names and external pack IDs never make a skill eligible.
fn skill_route_metadata(skill: &ActiveSkill) -> BTreeSet<String> {
    let local_key = skill
        .stable_key
        .rsplit("::")
        .next()
        .unwrap_or(&skill.stable_key);
    let description = skill
        .description
        .strip_prefix(BUNDLED_DESCRIPTION_PREFIX)
        .unwrap_or(&skill.description);
    let mut terms = route_terms(&format!("{local_key} {} {description}", skill.title));
    if let Some(triggers) = skill.content.get("triggers").and_then(|v| v.as_array()) {
        for trigger in triggers.iter().filter_map(serde_json::Value::as_str) {
            terms.extend(route_terms(trigger));
        }
    }
    terms
}

/// Scans active approved skills in stable-key order and keeps the best metadata matches.
/// The boolean reports that the scan limit left skills unexamined.
fn route_candidates(
    connection: &Connection,
    signal: &BTreeSet<String>,
) -> Result<(Vec<ActiveSkill>, bool), LkeError> {
    if signal.is_empty() {
        return Ok((Vec::new(), false));
    }
    let mut statement = connection.prepare(
        "SELECT s.skill_id,s.version,s.title,s.description,s.trust_state,s.status,
                s.protected,s.content_json
         FROM master_skills s
         JOIN master_packs p ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE s.active=1 AND p.active=1 AND s.trust_state='owner_approved'
         ORDER BY s.skill_id LIMIT ?1",
    )?;
    let rows = statement.query_map([MAX_ROUTE_SCANNED_SKILLS as i64 + 1], active_skill_from_row)?;
    let mut best = BTreeMap::<(Reverse<usize>, String), ActiveSkill>::new();
    for (index, row) in rows.enumerate() {
        if index == MAX_ROUTE_SCANNED_SKILLS {
            return Ok((best.into_values().collect(), true));
        }
        let skill = row?;
        let hits = signal.intersection(&skill_route_metadata(&skill)).count();
        if hits == 0 {
            continue;
        }
        best.insert((Reverse(hits), skill.stable_key.clone()), skill);
        if best.len() > MAX_ROUTE_CANDIDATES {
            best.pop_last();
        }
    }
    Ok((best.into_values().collect(), false))
}

pub(crate) fn append_required_skill(
    connection: &Connection,
    skill: &ActiveSkill,
    depth: usize,
    visiting: &mut BTreeSet<String>,
    visited: &mut BTreeSet<String>,
    output: &mut Vec<(ActiveSkill, String)>,
) -> Result<(), LkeError> {
    if depth > 3 {
        return Err(LkeError::Integrity(
            "skill dependency depth exceeds 3".into(),
        ));
    }
    if visited.contains(&skill.stable_key) {
        return Ok(());
    }
    if !visiting.insert(skill.stable_key.clone()) {
        return Err(LkeError::Integrity("active skill dependency cycle".into()));
    }
    let requirements = skill
        .content
        .get("requires")
        .and_then(|value| value.as_array())
        .ok_or_else(|| LkeError::Integrity("skill dependency list missing".into()))?;
    for item in requirements {
        let dependency = item
            .as_str()
            .ok_or_else(|| LkeError::Integrity("skill dependency key invalid".into()))?;
        let found = active_skill_by_id(connection, dependency)?.ok_or_else(|| {
            LkeError::Integrity(format!("active skill dependency missing: {dependency}"))
        })?;
        append_required_skill(connection, &found, depth + 1, visiting, visited, output)?;
    }
    visiting.remove(&skill.stable_key);
    visited.insert(skill.stable_key.clone());
    if output.len() >= 12 {
        return Err(LkeError::Quota(
            "skill dependency output exceeds 12 entries".into(),
        ));
    }
    output.push((
        skill.clone(),
        if depth == 0 {
            String::new()
        } else {
            "required dependency".into()
        },
    ));
    Ok(())
}

pub fn route_skills(
    p: &DataPaths,
    scope_id: &str,
    task: &str,
    stack: Option<&str>,
    task_type: Option<&str>,
    max_skills: usize,
    max_bytes: usize,
) -> Result<serde_json::Value, LkeError> {
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || task.trim().is_empty()
        || task.len() > 4000
        || stack.is_some_and(|value| value.len() > 256)
        || !(1..=8).contains(&max_skills)
        || !(1024..=8192).contains(&max_bytes)
        || task_type.is_some_and(|value| {
            !["implement", "review", "debug", "design", "test", "plan"].contains(&value)
        })
    {
        return Err(LkeError::Input("invalid skill routing request".into()));
    }
    let task_text = task_type.map_or_else(|| task.to_string(), |kind| format!("{kind} {task}"));
    let stack_text = stack.unwrap_or("");
    // The task type only contributes to scoring; on its own it never makes a skill eligible.
    let signal = route_terms(&format!("{task} {stack_text}"));
    let connection = open(&p.database())?;
    let (candidates, scan_truncated) = route_candidates(&connection, &signal)?;
    let project_exceptions = {
        let mut statement = connection.prepare(
            "SELECT skill_id,version,reason FROM project_skill_links
             WHERE scope_id=?1 AND state='active' ORDER BY skill_id,version LIMIT 16",
        )?;
        let rows = statement.query_map([scope_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let exception_keys = project_exceptions
        .iter()
        .map(|(skill_id, version, _)| (skill_id.clone(), version.clone()))
        .collect::<BTreeSet<_>>();
    let exception_values = project_exceptions
        .iter()
        .map(|(skill_id, version, reason)| {
            serde_json::json!({"skill_id":skill_id,"version":version,"reason":reason})
        })
        .collect::<Vec<_>>();
    let task_terms = route_terms(&task_text);
    let stack_terms = route_terms(stack_text);
    let mut ranked = Vec::<(f64, ActiveSkill, String)>::new();
    for skill in candidates {
        if exception_keys.contains(&(skill.stable_key.clone(), skill.revision.clone())) {
            continue;
        }
        let searchable = serde_json::to_string(&skill.content)?;
        let skill_terms = skill_tokens(&format!(
            "{} {} {} {}",
            skill.stable_key, skill.title, skill.description, searchable
        ));
        let matched = task_terms
            .intersection(&skill_terms)
            .cloned()
            .collect::<Vec<_>>();
        let task_score = if task_terms.is_empty() {
            0.0
        } else {
            matched.len() as f64 / task_terms.len() as f64
        };
        let stack_matches = stack_terms.intersection(&skill_terms).count();
        let stack_score =
            if stack_terms.is_empty() || skill.content.get("applicable_stacks").is_none() {
                0.5
            } else {
                stack_matches as f64 / stack_terms.len() as f64
            };
        if task_score == 0.0 && (stack_terms.is_empty() || stack_matches == 0) {
            continue;
        }
        let useful:Option<f64>=connection.query_row(
            "SELECT avg(useful) FROM skill_feedback WHERE scope_id=?1 AND skill_id=?2 AND version=?3",
            rusqlite::params![scope_id,skill.stable_key,skill.revision],|row|row.get(0)
        )?;
        let usefulness = useful.unwrap_or(0.5);
        let trust = if skill.trust_state == "owner_approved" {
            1.0
        } else {
            0.0
        };
        let graph_relevance = 0.5;
        let score = 0.45 * task_score
            + 0.25 * stack_score
            + 0.15 * trust
            + 0.10 * graph_relevance
            + 0.05 * usefulness;
        let reason = format!(
            "task terms {}/{}; stack {}",
            matched.len(),
            task_terms.len(),
            if stack_terms.is_empty() || skill.content.get("applicable_stacks").is_none() {
                "neutral".to_string()
            } else {
                format!("{stack_matches}/{}", stack_terms.len())
            }
        );
        ranked.push((score, skill, reason));
    }
    ranked.sort_by(|left, right| {
        right
            .0
            .total_cmp(&left.0)
            .then_with(|| left.1.stable_key.cmp(&right.1.stable_key))
    });
    let mut selected = Vec::<serde_json::Value>::new();
    let mut selected_ids = BTreeSet::new();
    let mut deferred = Vec::<String>::new();
    let mut conflicts = Vec::<String>::new();
    let mut truncated = scan_truncated;
    for (score, skill, reason) in ranked.iter().take(max_skills.saturating_mul(4)) {
        if selected_ids.contains(&skill.stable_key) {
            continue;
        }
        let mut group = Vec::new();
        if let Err(error) = append_required_skill(
            &connection,
            skill,
            0,
            &mut BTreeSet::new(),
            &mut BTreeSet::new(),
            &mut group,
        ) {
            conflicts.push(format!("{}: {}", skill.stable_key, error));
            continue;
        }
        if group.iter().any(|(item, _)| {
            exception_keys.contains(&(item.stable_key.clone(), item.revision.clone()))
        }) {
            conflicts.push(format!(
                "{} skipped because a required skill has a project-specific exception",
                skill.stable_key
            ));
            continue;
        }
        let group_ids = group
            .iter()
            .map(|(item, _)| item.stable_key.clone())
            .collect::<Vec<_>>();
        if selected.len() + group.len() > max_skills {
            deferred.push(skill.stable_key.clone());
            continue;
        }
        let mut group_values = Vec::new();
        for (item, dependency_reason) in &group {
            let item_reason = if dependency_reason.is_empty() {
                format!("{reason}; score={score:.3}")
            } else {
                dependency_reason.clone()
            };
            group_values.push(serde_json::json!({
                "key":item.stable_key,
                "revision":item.revision,
                "origin":item.content.get("origin").and_then(|value|value.as_str()).unwrap_or("original"),
                "reason":item_reason,
                "steps":item.content.get("steps").cloned().unwrap_or(serde_json::json!([])),
                "anti_patterns":item.content.get("anti_patterns").cloned().unwrap_or(serde_json::json!([])),
                "verification":item.content.get("verification").cloned().unwrap_or(serde_json::json!([])),
                "source_ref":item.content.get("source").and_then(|value|value.get("path")).and_then(|value|value.as_str()).unwrap_or(""),
                "license_state":item.content.get("license_state").and_then(|value|value.as_str()).unwrap_or("repository_license_undecided"),
                "license_identifier":item.content.get("license_identifier").and_then(|value|value.as_str()).unwrap_or(""),
                "execution":item.content.get("execution").and_then(|value|value.as_str()).unwrap_or("text_only")
            }));
        }
        let next_count = selected.len() + group_values.len();
        let mut probe = selected.clone();
        probe.extend(group_values.clone());
        let serialized = serde_json::to_vec(&serde_json::json!({
            "schema_version":1,"project_id":scope_id,"master_plane":"master",
            "selected":probe,"deferred":deferred,"conflicts":conflicts,
            "exceptions":exception_values,"truncated":false
        }))?;
        if serialized.len() > max_bytes {
            deferred.push(skill.stable_key.clone());
            truncated = true;
            continue;
        }
        selected = probe;
        for key in group_ids {
            selected_ids.insert(key);
        }
        if next_count >= max_skills {
            break;
        }
    }
    for (_, skill, _) in ranked.iter().skip(max_skills.saturating_mul(4)) {
        if !selected_ids.contains(&skill.stable_key) && deferred.len() < 32 {
            deferred.push(skill.stable_key.clone());
        } else if !selected_ids.contains(&skill.stable_key) {
            truncated = true;
        }
    }
    let mut response = serde_json::json!({
        "schema_version":1,
        "project_id":scope_id,
        "master_plane":"master",
        "advisory_only":true,
        "selected":selected,
        "deferred":deferred,
        "conflicts":conflicts,
        "exceptions":exception_values,
        "exceptions_truncated":project_exceptions.len()==16,
        "truncated":truncated
    });
    response["estimated_tokens"] = serde_json::json!(0);
    loop {
        let bytes = serde_json::to_vec(&response)?.len();
        response["estimated_tokens"] = serde_json::json!(bytes.div_ceil(4));
        if serde_json::to_vec(&response)?.len() <= max_bytes {
            break;
        }
        response["truncated"] = serde_json::json!(true);
        if response["selected"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            response["selected"]
                .as_array_mut()
                .expect("selected array")
                .pop();
        } else if response["deferred"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            response["deferred"]
                .as_array_mut()
                .expect("deferred array")
                .pop();
        } else if response["conflicts"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            response["conflicts"]
                .as_array_mut()
                .expect("conflicts array")
                .pop();
        } else if response["exceptions"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            response["exceptions"]
                .as_array_mut()
                .expect("exceptions array")
                .pop();
        } else {
            return Err(LkeError::Quota(
                "skill route envelope exceeds byte budget".into(),
            ));
        }
    }
    Ok(response)
}

pub fn project_skill_evaluation(
    p: &DataPaths,
    scope_id: &str,
    limit: usize,
) -> Result<serde_json::Value, LkeError> {
    if scope_id.trim().is_empty() || scope_id.len() > 128 || !(1..=100).contains(&limit) {
        return Err(LkeError::Input(
            "invalid project skill evaluation query".into(),
        ));
    }
    let connection = open(&p.database())?;
    let project_exists: i64 = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE scope_id=?1)",
        [scope_id],
        |row| row.get(0),
    )?;
    if project_exists != 1 {
        return Err(LkeError::Conflict(
            "skill evaluation is available only for a registered project".into(),
        ));
    }
    let feedback = {
        let mut statement = connection.prepare(
            "SELECT skill_id,version,task_type,count(*),
                    sum(CASE WHEN useful=1 THEN 1 ELSE 0 END),
                    sum(CASE WHEN useful=0 THEN 1 ELSE 0 END),max(created_at)
             FROM skill_feedback WHERE scope_id=?1
             GROUP BY skill_id,version,task_type
             ORDER BY max(created_at) DESC,skill_id,version,task_type LIMIT ?2",
        )?;
        let rows = statement.query_map(rusqlite::params![scope_id, limit as i64], |row| {
            Ok(serde_json::json!({
                "skill_id":row.get::<_,String>(0)?,
                "version":row.get::<_,String>(1)?,
                "task_type":row.get::<_,String>(2)?,
                "total":row.get::<_,i64>(3)?,
                "useful":row.get::<_,i64>(4)?,
                "not_useful":row.get::<_,i64>(5)?,
                "latest_at":row.get::<_,i64>(6)?
            }))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let exceptions = {
        let mut statement = connection.prepare(
            "SELECT l.link_id,l.skill_id,l.version,e.source_ref,l.reason,l.state,l.created_at,l.updated_at
             FROM project_skill_links l JOIN evidence e
               ON e.scope_id=l.scope_id AND e.id=l.evidence_id
             WHERE l.scope_id=?1
             ORDER BY CASE WHEN l.state='active' THEN 0 ELSE 1 END,l.updated_at DESC,l.link_id LIMIT ?2",
        )?;
        let rows = statement.query_map(rusqlite::params![scope_id, limit as i64], |row| {
            Ok(serde_json::json!({
                "id":row.get::<_,String>(0)?,
                "skill_id":row.get::<_,String>(1)?,
                "version":row.get::<_,String>(2)?,
                "evidence_ref":row.get::<_,String>(3)?,
                "reason":row.get::<_,String>(4)?,
                "state":row.get::<_,String>(5)?,
                "created_at":row.get::<_,i64>(6)?,
                "updated_at":row.get::<_,i64>(7)?
            }))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let available_skills = {
        let mut statement = connection.prepare(
            "SELECT s.skill_id,s.version,s.title FROM master_skills s
             JOIN master_packs p ON p.pack_id=s.pack_id AND p.version=s.version
             WHERE s.active=1 AND p.active=1 AND s.trust_state='owner_approved'
             ORDER BY s.title,s.skill_id LIMIT 200",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(serde_json::json!({
                "skill_id":row.get::<_,String>(0)?,
                "version":row.get::<_,String>(1)?,
                "title":row.get::<_,String>(2)?
            }))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    Ok(serde_json::json!({
        "scope_id":scope_id,
        "feedback":feedback,
        "feedback_truncated":feedback.len()==limit,
        "exceptions":exceptions,
        "exceptions_truncated":exceptions.len()==limit,
        "available_skills":available_skills,
        "available_skills_truncated":available_skills.len()==200,
        "metadata_is_project_scoped":true,
        "feedback_is_not_truth_or_approval":true
    }))
}

pub fn create_project_skill_exception_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    skill_id: &str,
    version: &str,
    evidence_ref: &str,
    reason: &str,
) -> Result<serde_json::Value, LkeError> {
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || skill_id.trim().is_empty()
        || skill_id.len() > 128
        || version.trim().is_empty()
        || version.len() > 64
        || !safe_evidence_ref(evidence_ref)
        || evidence_ref.len() > 512
        || sensitive(evidence_ref)
        || reason.trim().is_empty()
        || reason.len() > 1000
        || sensitive(reason)
        || reason.chars().any(char::is_control)
        || evidence_ref.chars().any(char::is_control)
        || reason.as_bytes().contains(&0)
    {
        return Err(LkeError::Input("invalid project skill exception".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let project_exists: i64 = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE scope_id=?1)",
        [scope_id],
        |row| row.get(0),
    )?;
    if project_exists != 1 {
        return Err(LkeError::Conflict(
            "skill exceptions require a registered project scope".into(),
        ));
    }
    let active_skill: i64 = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_skills s JOIN master_packs p
           ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE s.skill_id=?1 AND s.version=?2 AND s.active=1 AND p.active=1
           AND s.trust_state='owner_approved')",
        rusqlite::params![skill_id, version],
        |row| row.get(0),
    )?;
    if active_skill != 1 {
        return Err(LkeError::NotFound(
            "active reviewed skill revision not found".into(),
        ));
    }
    let existing: i64 = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_skill_links
          WHERE scope_id=?1 AND skill_id=?2 AND version=?3 AND relation='exception' AND state='active')",
        rusqlite::params![scope_id, skill_id, version],
        |row| row.get(0),
    )?;
    if existing == 1 {
        return Err(LkeError::Conflict(
            "an active project exception already exists for this skill revision".into(),
        ));
    }
    let evidence_id: Option<String> = transaction
        .query_row(
            "SELECT id FROM evidence
             WHERE scope_id=?1 AND source_ref=?2
             ORDER BY created_at DESC,id LIMIT 1",
            rusqlite::params![scope_id, evidence_ref],
            |row| row.get(0),
        )
        .optional()?;
    let evidence_id = evidence_id.ok_or_else(|| {
        LkeError::NotFound(
            "evidence reference must match a source already recorded in this project".into(),
        )
    })?;
    check_quota(
        &transaction,
        scope_id,
        evidence_ref
            .len()
            .saturating_add(reason.len())
            .saturating_add(128),
        false,
    )?;
    let at = now()?;
    let link_id = Uuid::new_v4().to_string();
    transaction.execute(
        "INSERT INTO project_skill_links(
            link_id,scope_id,skill_id,version,relation,evidence_id,reason,state,created_at,updated_at
         ) VALUES(?1,?2,?3,?4,'exception',?5,?6,'active',?7,?7)",
        rusqlite::params![link_id, scope_id, skill_id, version, evidence_id, reason, at],
    )?;
    audit(
        &transaction,
        scope_id,
        "project_skill.exception_added",
        &link_id,
        at,
        &serde_json::json!({
            "skill_id":skill_id,
            "version":version,
            "evidence_ref_sha256":sha(evidence_ref.as_bytes())
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(serde_json::json!({
        "id":link_id,
        "scope_id":scope_id,
        "skill_id":skill_id,
        "version":version,
        "relation":"exception",
        "state":"active",
        "created_at":at
    }))
}

pub fn retract_project_skill_exception_after_dashboard_auth(
    p: &DataPaths,
    scope_id: &str,
    link_id: &str,
) -> Result<bool, LkeError> {
    if scope_id.trim().is_empty()
        || scope_id.len() > 128
        || link_id.trim().is_empty()
        || link_id.len() > 128
    {
        return Err(LkeError::Input("invalid project skill exception ID".into()));
    }
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let project_exists: i64 = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE scope_id=?1)",
        [scope_id],
        |row| row.get(0),
    )?;
    if project_exists != 1 {
        return Err(LkeError::Conflict(
            "skill exceptions require a registered project scope".into(),
        ));
    }
    let at = now()?;
    let changed = transaction.execute(
        "UPDATE project_skill_links SET state='retracted',updated_at=?3
         WHERE scope_id=?1 AND link_id=?2 AND relation='exception' AND state='active'",
        rusqlite::params![scope_id, link_id, at],
    )?;
    if changed > 0 {
        audit(
            &transaction,
            scope_id,
            "project_skill.exception_retracted",
            link_id,
            at,
            "{}",
        )?;
    }
    transaction.commit()?;
    Ok(changed > 0)
}

pub fn record_skill_feedback(
    p: &DataPaths,
    agent_id: &str,
    input: SkillFeedbackWrite,
) -> Result<SkillFeedbackRecord, LkeError> {
    let SkillFeedbackWrite {
        scope_id,
        skill_id,
        version,
        task_type,
        useful,
        evidence_ref,
        reason,
        idempotency_key,
    } = input;
    validate_session_actor_scope(agent_id, &scope_id)?;
    validate_idempotency_key(&idempotency_key)?;
    if scope_id == "master"
        || skill_id.trim().is_empty()
        || skill_id.len() > 128
        || version.trim().is_empty()
        || version.len() > 64
        || ![
            "implement",
            "review",
            "debug",
            "design",
            "test",
            "plan",
            "unknown",
        ]
        .contains(&task_type.as_str())
        || evidence_ref.trim().is_empty()
        || evidence_ref.len() > 512
        || sensitive(&evidence_ref)
        || reason
            .as_deref()
            .is_some_and(|value| value.len() > 1000 || sensitive(value))
    {
        return Err(LkeError::Input("invalid skill feedback request".into()));
    }
    let payload = serde_json::json!({
        "operation":"record_skill_feedback","scope_id":scope_id,"skill_id":skill_id,
        "version":version,"task_type":task_type,"useful":useful,
        "evidence_ref":evidence_ref,"reason":reason
    });
    let payload_hash = sha(&serde_json::to_vec(&payload)?);
    let mut connection = open(&p.database())?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_agent_grant_tx(&transaction, agent_id, &scope_id, true)?;
    if let Some(existing) = idempotency_replay::<SkillFeedbackRecord>(
        &transaction,
        &scope_id,
        agent_id,
        &idempotency_key,
        &payload_hash,
    )? {
        return Ok(existing);
    }
    let active: i64 = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM master_skills s JOIN master_packs p
          ON p.pack_id=s.pack_id AND p.version=s.version
         WHERE s.skill_id=?1 AND s.version=?2 AND s.active=1 AND p.active=1
           AND s.trust_state='owner_approved')",
        rusqlite::params![skill_id, version],
        |row| row.get(0),
    )?;
    if active != 1 {
        return Err(LkeError::NotFound("active skill revision not found".into()));
    }
    check_quota(
        &transaction,
        &scope_id,
        evidence_ref.len() + reason.as_deref().map_or(0, str::len) + 256,
        false,
    )?;
    check_idempotency_quota(&transaction, &scope_id)?;
    let at = now()?;
    let record = SkillFeedbackRecord {
        id: Uuid::new_v4().to_string(),
        scope_id: scope_id.clone(),
        skill_id: skill_id.clone(),
        version: version.clone(),
        task_type: task_type.clone(),
        useful,
        evidence_ref: Some(evidence_ref.clone()),
        reason: reason.clone(),
        created_at: at,
    };
    transaction.execute(
        "INSERT INTO skill_feedback(feedback_id,scope_id,skill_id,version,agent_id,task_type,useful,evidence_ref,reason,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        rusqlite::params![record.id,scope_id,skill_id,version,agent_id,task_type,useful,evidence_ref,reason,at]
    )?;
    idempotency_store(
        &transaction,
        &scope_id,
        agent_id,
        &idempotency_key,
        &payload_hash,
        &record,
        at,
    )?;
    audit(
        &transaction,
        &scope_id,
        "skill.feedback",
        &skill_id,
        at,
        &serde_json::json!({
            "version":version,"task_type":task_type,"useful":useful
        })
        .to_string(),
    )?;
    transaction.commit()?;
    Ok(record)
}

pub fn master_search(p: &DataPaths, query: &str) -> Result<Vec<MasterHit>, LkeError> {
    if query.trim().is_empty() || query.len() > 512 {
        return Err(LkeError::Input(
            "Master search query must be 1–512 bytes".into(),
        ));
    }
    let terms = query
        .split_whitespace()
        .take(16)
        .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ");
    let c = open(&p.database())?;
    let mut s=c.prepare("SELECT f.kind,f.item_id,f.title,f.description,COALESCE(sk.trust_state,ca.status,''),COALESCE(sk.active,0) FROM master_fts f LEFT JOIN master_skills sk ON f.kind='skill' AND sk.skill_id=f.item_id LEFT JOIN master_catalog ca ON f.kind='catalog' AND ca.id=f.item_id WHERE master_fts MATCH ?1 ORDER BY bm25(master_fts),f.item_id LIMIT 20")?;
    let rows = s.query_map([terms], |r| {
        Ok(MasterHit {
            kind: r.get(0)?,
            id: r.get(1)?,
            title: r.get(2)?,
            description: r.get(3)?,
            review_state: r.get(4)?,
            active: r.get::<_, i64>(5)? == 1,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}
