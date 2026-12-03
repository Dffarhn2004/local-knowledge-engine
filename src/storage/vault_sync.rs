//! Explicit, bounded local vault attachment and conservative two-way polling.
//! Conflicts never overwrite either side. Agent MCP clients cannot configure vault paths.
use super::db::{audit, now, open, sensitive, sha};
use super::notes::{
    WorkspaceNote, check_scope, collect_import_files, export_filename, export_links, list_notes,
    note_detail, parse_import_file, read_note, save_note, create_note,
};
use crate::{error::LkeError, paths::DataPaths};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use std::{collections::{BTreeMap, BTreeSet}, fs, io::Write, path::{Component, Path, PathBuf}, sync::{Mutex, MutexGuard}};
use uuid::Uuid;

const MAX_VAULT_FILES: usize = 500;
const MAX_VAULT_BYTES: usize = 8 * 1024 * 1024;
const MAX_MEDIA_BYTES: u64 = 20 * 1024 * 1024;
const MAX_UPLOAD_BYTES: usize = 8 * 1024 * 1024;
static VAULT_LOCK: Mutex<()> = Mutex::new(());

fn vault_lock() -> Result<MutexGuard<'static, ()>, LkeError> {
    VAULT_LOCK.lock().map_err(|_| LkeError::Integrity("vault worker lock poisoned".into()))
}

#[derive(Debug, Serialize)]
pub struct VaultStatus {
    pub scope_id: String,
    pub root_path: Option<String>,
    pub last_scan_at: Option<i64>,
    pub last_error: Option<String>,
    pub synced: i64,
    pub conflicts: i64,
    pub missing: i64,
    pub attention: Vec<VaultAttention>,
}

#[derive(Debug, Serialize)]
pub struct VaultAttention {
    pub note_id: String,
    pub relative_path: String,
    pub state: String,
    pub revision: i64,
    pub disk_sha256: Option<String>,
}

#[derive(Debug)]
struct BoundFile {
    note_id: String,
    relative_path: String,
    last_sha: String,
    revision: i64,
    state: String,
}

fn safe_path(root: &Path, relative: &str) -> Result<PathBuf, LkeError> {
    let path = Path::new(relative);
    if path.as_os_str().is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(LkeError::Input("invalid vault relative path".into()));
    }
    Ok(root.join(path))
}

fn vault_root(p: &DataPaths, scope: &str) -> Result<Option<PathBuf>, LkeError> {
    let c = open(&p.database())?;
    check_scope(&c, scope)?;
    let root: Option<String> = c.query_row("SELECT root_path FROM workspace_vaults WHERE scope_id=?1", [scope], |r| r.get(0)).optional()?;
    Ok(root.map(PathBuf::from))
}

/// Read a single attached-vault asset for the authenticated owner dashboard. MCP clients
/// cannot call this path. Only regular, bounded media with a fixed inert MIME allowlist.
pub fn read_vault_media(p: &DataPaths, scope: &str, note_id: &str, target: &str)
    -> Result<(Vec<u8>, &'static str), LkeError> {
    if target.is_empty() || target.len() > 240 || target.contains('\0') {
        return Err(LkeError::Input("invalid media path".into()));
    }
    let relative = Path::new(target);
    if !relative.components().all(|c| matches!(c, Component::Normal(_)))
        || relative.components().any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case(".obsidian")) {
        return Err(LkeError::Input("media path must stay inside the selected vault".into()));
    }
    let mime = match relative.extension().and_then(|v| v.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png", "jpg" | "jpeg" => "image/jpeg", "gif" => "image/gif",
        "webp" => "image/webp", "avif" => "image/avif",
        "mp3" => "audio/mpeg", "ogg" => "audio/ogg", "wav" => "audio/wav", "m4a" => "audio/mp4",
        "mp4" => "video/mp4", "webm" => "video/webm", "pdf" => "application/pdf",
        _ => return Err(LkeError::Input("unsupported vault media format".into())),
    };
    let root = vault_root(p, scope)?.ok_or_else(|| LkeError::NotFound("vault not attached".into()))?;
    if !fs::symlink_metadata(&root)?.file_type().is_dir() || fs::canonicalize(&root)? != root {
        return Err(LkeError::Conflict("vault root changed".into()));
    }
    let c = open(&p.database())?;
    read_note(&c, scope, note_id)?;
    let note_file: String = c.query_row("SELECT relative_path FROM workspace_vault_files WHERE scope_id=?1 AND note_id=?2",
        params![scope, note_id], |r| r.get(0)).optional()?
        .ok_or_else(|| LkeError::NotFound("note has no vault file".into()))?;
    let base = safe_path(&root, &note_file)?;
    let parent = base.parent().ok_or_else(|| LkeError::Input("invalid note file".into()))?;
    for path in [parent.join(relative), root.join(relative)] {
        let Ok(meta) = fs::symlink_metadata(&path) else { continue; };
        if !meta.file_type().is_file() || meta.len() > MAX_MEDIA_BYTES {
            return Err(LkeError::Input("media must be a regular file of at most 20 MiB".into()));
        }
        let resolved = fs::canonicalize(&path)?;
        if !resolved.starts_with(&root) { return Err(LkeError::Conflict("media escaped vault".into())); }
        let bytes = fs::read(&path)?;
        if bytes.len() as u64 > MAX_MEDIA_BYTES { return Err(LkeError::Quota("media file too large".into())); }
        return Ok((bytes, mime));
    }
    Err(LkeError::NotFound("media file not found in attached vault".into()))
}

/// Add a bounded media file to the attached vault. The returned Markdown path is relative
/// to the vault root; a collision gets a unique suffix rather than replacing an asset.
pub fn upload_vault_media(p: &DataPaths, scope: &str, note_id: &str, filename: &str, bytes: &[u8])
    -> Result<String, LkeError> {
    let _guard = vault_lock()?;
    if bytes.is_empty() || bytes.len() > MAX_UPLOAD_BYTES {
        return Err(LkeError::Quota("media upload must be 1 byte to 8 MiB".into()));
    }
    if filename.is_empty() || filename.len() > 120 || filename.starts_with('.') ||
        (filename.ends_with(' ') || filename.ends_with('.')) || filename.chars().any(|c| c.is_control() || "<>:\"/\\|?*[]#".contains(c)) ||
        sensitive(filename) {
        return Err(LkeError::Input("invalid media filename".into()));
    }
    let extension = filename.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" |
        "mp3" | "ogg" | "wav" | "m4a" | "mp4" | "webm" | "pdf") {
        return Err(LkeError::Input("unsupported media type".into()));
    }
    let root = vault_root(p, scope)?.ok_or_else(|| LkeError::NotFound("attach a vault before uploading media".into()))?;
    if !fs::symlink_metadata(&root)?.file_type().is_dir() || fs::canonicalize(&root)? != root {
        return Err(LkeError::Conflict("vault root changed".into()));
    }
    let mut c = open(&p.database())?;
    read_note(&c, scope, note_id)?;
    let bound: i64 = c.query_row("SELECT EXISTS(SELECT 1 FROM workspace_vault_files WHERE scope_id=?1 AND note_id=?2)",
        params![scope, note_id], |r| r.get(0))?;
    if bound == 0 { return Err(LkeError::Conflict("scan vault to create this note file before uploading".into())); }
    let folder = root.join("attachments");
    if !folder.exists() { fs::create_dir(&folder)?; }
    if !fs::symlink_metadata(&folder)?.file_type().is_dir() || fs::canonicalize(&folder)? != folder {
        return Err(LkeError::Conflict("attachments folder changed".into()));
    }
    let mut count = 0;
    let mut total = 0_u64;
    for entry in fs::read_dir(&folder)? {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        count += 1;
        total = total.saturating_add(meta.len());
        if count >= 500 || total.saturating_add(bytes.len() as u64) > 100 * 1024 * 1024 {
            return Err(LkeError::Quota("vault attachment limit reached".into()));
        }
    }
    let stem = filename.rsplit_once('.').map(|(name, _)| name).unwrap_or(filename);
    let mut name = filename.to_owned();
    if folder.join(&name).exists() { name = format!("{stem}-{}.{}", Uuid::new_v4(), extension); }
    let path = folder.join(&name);
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
    let written = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = written {
        let _ = fs::remove_file(&path); return Err(e.into());
    }
    let t = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if let Err(e) = audit(&t, scope, "workspace_vault_media_uploaded", note_id, now()?, "{}") {
        let _ = fs::remove_file(&path); return Err(e);
    }
    if let Err(e) = t.commit() { let _ = fs::remove_file(&path); return Err(e.into()); }
    Ok(format!("attachments/{name}"))
}

pub fn attach_note_vault(p: &DataPaths, scope: &str, directory: &Path) -> Result<VaultStatus, LkeError> {
    let _guard = vault_lock()?;
    if !fs::symlink_metadata(directory)?.file_type().is_dir() {
        return Err(LkeError::Input("vault must be an existing real directory".into()));
    }
    let root = fs::canonicalize(directory)?;
    let data_root = fs::canonicalize(&p.root)?;
    if root.starts_with(&data_root) || data_root.starts_with(&root) {
        return Err(LkeError::Input("vault and LKE data directory must be separate".into()));
    }
    // First attachment never writes into an existing note collection. Move notes into the
    // attached folder after this step, or use explicit preview/import before attachment.
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy() != ".obsidian" {
            return Err(LkeError::Input("attach a new empty vault folder; existing content must be imported explicitly".into()));
        }
    }
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    check_scope(&t, scope)?;
    let vault_count: i64 = t.query_row("SELECT count(*) FROM workspace_vaults", [], |r| r.get(0))?;
    if vault_count >= 64 { return Err(LkeError::Quota("attached vault limit reached".into())); }
    let count: i64 = t.query_row("SELECT count(*) FROM workspace_notes WHERE scope_id=?1 AND state='draft'", [scope], |r| r.get(0))?;
    if count > MAX_VAULT_FILES as i64 { return Err(LkeError::Quota("vault sync limited to 500 notes".into())); }
    let at = now()?;
    t.execute("INSERT INTO workspace_vaults(scope_id,root_path,attached_at) VALUES(?1,?2,?3)",
        params![scope, root.to_string_lossy().into_owned(), at])?;
    audit(&t, scope, "workspace_vault_attached", scope, at, "{}")?;
    t.commit()?;
    vault_status(p, scope)
}

pub fn detach_note_vault(p: &DataPaths, scope: &str) -> Result<(), LkeError> {
    let _guard = vault_lock()?;
    let mut c = open(&p.database())?;
    let t = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    check_scope(&t, scope)?;
    if t.execute("DELETE FROM workspace_vaults WHERE scope_id=?1", [scope])? == 0 {
        return Err(LkeError::NotFound("vault not attached".into()));
    }
    audit(&t, scope, "workspace_vault_detached", scope, now()?, "{}")?;
    t.commit()?;
    Ok(())
}

pub fn vault_status(p: &DataPaths, scope: &str) -> Result<VaultStatus, LkeError> {
    let c = open(&p.database())?;
    check_scope(&c, scope)?;
    let row: Option<(String, Option<i64>, Option<String>)> = c.query_row(
        "SELECT root_path,last_scan_at,last_error FROM workspace_vaults WHERE scope_id=?1", [scope],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).optional()?;
    let mut result = VaultStatus { scope_id: scope.into(), root_path: None, last_scan_at: None,
        last_error: None, synced: 0, conflicts: 0, missing: 0, attention: Vec::new() };
    if let Some((root, scanned, error)) = row {
        result.root_path = Some(root); result.last_scan_at = scanned; result.last_error = error;
        let mut stmt = c.prepare("SELECT state,count(*) FROM workspace_vault_files WHERE scope_id=?1 GROUP BY state")?;
        for row in stmt.query_map([scope], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (state, count) = row?;
            match state.as_str() {
                "synced" => result.synced = count,
                "conflict" => result.conflicts = count,
                "missing" => result.missing = count,
                _ => {}
            }
        }
        let mut stmt = c.prepare("SELECT f.note_id,f.relative_path,f.state,n.revision FROM workspace_vault_files f
            JOIN workspace_notes n ON n.scope_id=f.scope_id AND n.id=f.note_id
            WHERE f.scope_id=?1 AND f.state<>'synced' ORDER BY f.relative_path LIMIT 25")?;
        for row in stmt.query_map([scope], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?,
            r.get::<_, String>(2)?, r.get::<_, i64>(3)?)))? {
            let (id, path, state, revision) = row?;
            let disk_sha = result.root_path.as_ref().and_then(|root| safe_path(Path::new(root), &path).ok())
                .and_then(|path| file_bytes(&path).ok()).map(|bytes| sha(&bytes));
            result.attention.push(VaultAttention { note_id: id, relative_path: path, state, revision, disk_sha256: disk_sha });
        }
    }
    Ok(result)
}

/// Owner-selected conflict resolution. Both the current DB revision and on-disk hash are
/// supplied from a fresh status view, so an intervening edit is refused.
pub fn resolve_vault_conflict(p: &DataPaths, scope: &str, id: &str, action: &str,
    expected_revision: i64, expected_disk_sha: Option<&str>) -> Result<(), LkeError> {
    let _guard = vault_lock()?;
    if !matches!(action, "use_file" | "use_note") {
        return Err(LkeError::Input("invalid vault conflict decision".into()));
    }
    let root = vault_root(p, scope)?.ok_or_else(|| LkeError::NotFound("vault not attached".into()))?;
    if !fs::symlink_metadata(&root)?.file_type().is_dir() || fs::canonicalize(&root)? != root {
        return Err(LkeError::Conflict("vault root changed".into()));
    }
    let binding = bindings(p, scope)?.into_iter().find(|f| f.note_id == id)
        .ok_or_else(|| LkeError::NotFound("vault note binding not found".into()))?;
    if !matches!(binding.state.as_str(), "conflict" | "missing") {
        return Err(LkeError::Conflict("vault note has no open conflict".into()));
    }
    let path = safe_path(&root, &binding.relative_path)?;
    let parent = fs::canonicalize(path.parent().ok_or_else(|| LkeError::Input("invalid vault path".into()))?)?;
    if !parent.starts_with(&root) { return Err(LkeError::Conflict("vault path changed".into())); }
    let c = open(&p.database())?;
    let note = read_note(&c, scope, id)?;
    if note.revision != expected_revision || note.state != "draft" {
        return Err(LkeError::Conflict("note changed after conflict preview".into()));
    }
    let current_disk = if path.exists() { Some(sha(&file_bytes(&path)?)) } else { None };
    if current_disk.as_deref() != expected_disk_sha {
        return Err(LkeError::Conflict("vault file changed after conflict preview".into()));
    }
    if action == "use_file" {
        let bytes = file_bytes(&path)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| LkeError::Input("vault note must be UTF-8".into()))?;
        let imported = parse_import_file(&path, &root, text)?;
        let map: BTreeMap<_, _> = bindings(p, scope)?.into_iter().filter_map(|f| f.relative_path.strip_suffix(".md")
            .map(|name| (name.to_owned(), format!("note:{}", f.note_id)))).collect();
        let body = export_links(&imported.body, &map);
        let updated = save_note(p, scope, id, expected_revision, &imported.title, &body, &imported.tags)?;
        mark_synced(p, scope, id, &binding.relative_path, &sha(&bytes), updated.revision)?;
    } else {
        let names: BTreeMap<_, _> = bindings(p, scope)?.into_iter().map(|f| (f.note_id, f.relative_path)).collect();
        let body = render_note(p, scope, &note, &names)?;
        let digest = write_note(&path, &body, current_disk.as_deref())?;
        mark_synced(p, scope, id, &binding.relative_path, &digest, note.revision)?;
    }
    let c = open(&p.database())?;
    let mut c = c;
    let t = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    audit(&t, scope, "workspace_vault_conflict_resolved", id, now()?,
        if action == "use_file" { "{\"source\":\"file\"}" } else { "{\"source\":\"note\"}" })?;
    t.commit()?;
    Ok(())
}

fn bindings(p: &DataPaths, scope: &str) -> Result<Vec<BoundFile>, LkeError> {
    let c = open(&p.database())?;
    let mut stmt = c.prepare("SELECT note_id,relative_path,last_sha256,synced_revision,state FROM workspace_vault_files WHERE scope_id=?1 LIMIT 501")?;
    let rows = stmt.query_map([scope], |r| Ok(BoundFile { note_id: r.get(0)?, relative_path: r.get(1)?,
        last_sha: r.get(2)?, revision: r.get(3)?, state: r.get(4)? }))?.collect::<Result<Vec<_>, _>>()?;
    if rows.len() > MAX_VAULT_FILES { return Err(LkeError::Quota("vault binding limit exceeded".into())); }
    Ok(rows)
}

fn set_state(p: &DataPaths, scope: &str, id: &str, state: &str) -> Result<(), LkeError> {
    let c = open(&p.database())?;
    c.execute("UPDATE workspace_vault_files SET state=?3 WHERE scope_id=?1 AND note_id=?2", params![scope,id,state])?;
    Ok(())
}

fn mark_synced(p: &DataPaths, scope: &str, id: &str, path: &str, digest: &str, revision: i64) -> Result<(), LkeError> {
    let c = open(&p.database())?;
    c.execute("INSERT INTO workspace_vault_files(scope_id,note_id,relative_path,last_sha256,synced_revision,state)
        VALUES(?1,?2,?3,?4,?5,'synced') ON CONFLICT(scope_id,note_id) DO UPDATE SET
        relative_path=excluded.relative_path,last_sha256=excluded.last_sha256,synced_revision=excluded.synced_revision,state='synced'",
        params![scope,id,path,digest,revision])?;
    Ok(())
}

fn file_bytes(path: &Path) -> Result<Vec<u8>, LkeError> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() || meta.len() > 24 * 1024 {
        return Err(LkeError::Input("vault note must be a regular file of at most 24 KiB".into()));
    }
    let bytes = fs::read(path)?;
    if bytes.len() > 24 * 1024 { return Err(LkeError::Quota("vault note too large".into())); }
    Ok(bytes)
}

fn exported_id(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes.get(..bytes.len().min(2048))?).ok()?;
    if !text.starts_with("---\n") { return None; }
    let (header, _) = text[4..].split_once("\n---\n")?;
    for line in header.lines() {
        if let Some(value) = line.strip_prefix("lke_id: ") {
            return serde_json::from_str::<String>(value).ok();
        }
    }
    None
}

fn write_note(path: &Path, body: &str, expected_sha: Option<&str>) -> Result<String, LkeError> {
    if let Some(expected) = expected_sha {
        if sha(&file_bytes(path)?) != expected { return Err(LkeError::Conflict("vault file changed before write".into())); }
        let temp = path.with_file_name(format!(".lke-tmp-{}", Uuid::new_v4()));
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
        let written = file.write_all(body.as_bytes()).and_then(|_| file.sync_all());
        drop(file);
        let result = written.and_then(|_| {
            let current = file_bytes(path).map_err(|e| std::io::Error::other(e.to_string()))?;
            if sha(&current) != expected { return Err(std::io::Error::other("vault file changed before replacement")); }
            fs::rename(&temp, path)
        });
        if let Err(e) = result { let _ = fs::remove_file(&temp); return Err(e.into()); }
    } else {
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(body.as_bytes())?; file.sync_all()?;
    }
    Ok(sha(body.as_bytes()))
}

fn render_note(p: &DataPaths, scope: &str, note: &WorkspaceNote, names: &BTreeMap<String, String>) -> Result<String, LkeError> {
    let detail = note_detail(p, scope, &note.id)?;
    let mut links = BTreeMap::new();
    for link in detail.links {
        if link.target_kind.as_deref() == Some("note") {
            if let Some(file) = link.target_id.as_ref().and_then(|id| names.get(id)) {
                links.insert(link.raw_target, file.trim_end_matches(".md").to_owned());
            }
        }
    }
    let body = export_links(&note.body, &links);
    Ok(format!("---\nlke_id: {}\nlke_scope: {}\naliases: [{}]\ntags: {}\n---\n\n{}\n",
        serde_json::to_string(&note.id)?,serde_json::to_string(scope)?,
        serde_json::to_string(&note.title)?,serde_json::to_string(&note.tags)?,body))
}

fn all_notes(p: &DataPaths, scope: &str) -> Result<Vec<WorkspaceNote>, LkeError> {
    let mut offset = 0;
    let mut ids = Vec::new();
    loop {
        let page = list_notes(p, scope, "", offset, 50)?;
        ids.extend(page.notes.into_iter().filter(|n| n.state == "draft").map(|n| n.id));
        if ids.len() > MAX_VAULT_FILES { return Err(LkeError::Quota("vault sync limited to 500 notes".into())); }
        if let Some(next) = page.next_offset { offset = next; } else { break; }
    }
    let c = open(&p.database())?;
    ids.iter().map(|id| read_note(&c, scope, id)).collect()
}

fn sync_scope(p: &DataPaths, scope: &str, root: &Path) -> Result<(), LkeError> {
    if !fs::symlink_metadata(root)?.file_type().is_dir() || fs::canonicalize(root)? != root {
        return Err(LkeError::Input("attached vault folder changed".into()));
    }
    let mut paths = Vec::new();
    collect_import_files(root, root, 0, &mut paths)?;
    if paths.len() > MAX_VAULT_FILES { return Err(LkeError::Quota("vault file limit reached".into())); }
    let mut files = BTreeMap::new();
    let mut bytes_total = 0usize;
    let mut attention = false;
    for path in paths {
        let relative = path.strip_prefix(root).map_err(|_| LkeError::Input("invalid vault path".into()))?
            .to_string_lossy().replace('\\', "/");
        let bytes = match file_bytes(&path) { Ok(bytes) => bytes, Err(_) => { attention = true; continue; } };
        bytes_total = bytes_total.saturating_add(bytes.len());
        if bytes_total > MAX_VAULT_BYTES { return Err(LkeError::Quota("vault scan exceeds 8 MiB".into())); }
        files.insert(relative, (path, bytes));
    }
    let mut bindings = bindings(p, scope)?;
    // A file renamed by Obsidian retains its exported stable ID. Move the binding first,
    // then run the normal hash/revision comparison, preserving concurrent-edit conflicts.
    let old_names: BTreeSet<_> = bindings.iter().map(|f| f.relative_path.clone()).collect();
    for binding in &mut bindings {
        if files.contains_key(&binding.relative_path) { continue; }
        let matches: Vec<_> = files.iter().filter(|(path, (_, bytes))|
            !old_names.contains(*path) && exported_id(bytes).as_deref() == Some(&binding.note_id))
            .map(|(path, _)| path.clone()).collect();
        if matches.len() != 1 { continue; }
        let new_path = &matches[0];
        let c = open(&p.database())?;
        if c.execute("UPDATE workspace_vault_files SET relative_path=?3 WHERE scope_id=?1 AND note_id=?2",
            params![scope, binding.note_id, new_path]).is_ok() {
            binding.relative_path = new_path.clone();
        }
    }
    let bound_paths: BTreeSet<_> = bindings.iter().map(|f| f.relative_path.clone()).collect();
    let mut names: BTreeMap<_, _> = bindings.iter().map(|f| (f.note_id.clone(), f.relative_path.clone())).collect();
    let path_to_id: BTreeMap<_, _> = bindings.iter().filter_map(|f| f.relative_path.strip_suffix(".md")
        .map(|name| (name.to_owned(), format!("note:{}", f.note_id)))).collect();
    for binding in &bindings {
        let Some((path, contents)) = files.get(&binding.relative_path) else {
            set_state(p, scope, &binding.note_id, "missing")?;
            attention = true;
            continue;
        };
        let c = open(&p.database())?;
        let note = read_note(&c, scope, &binding.note_id)?;
        drop(c);
        if note.state == "archived" { continue; }
        let disk_sha = sha(contents);
        let disk_changed = disk_sha != binding.last_sha;
        let db_changed = note.revision != binding.revision;
        if disk_changed && db_changed { set_state(p, scope, &binding.note_id, "conflict")?; attention = true; continue; }
        if disk_changed {
            let imported = std::str::from_utf8(contents).ok().and_then(|text| parse_import_file(path, root, text).ok());
            let Some(imported) = imported else { set_state(p, scope, &note.id, "conflict")?; attention = true; continue; };
            let imported_body = export_links(&imported.body, &path_to_id);
            match save_note(p, scope, &note.id, note.revision, &imported.title, &imported_body, &imported.tags) {
                Ok(updated) => mark_synced(p, scope, &note.id, &binding.relative_path, &disk_sha, updated.revision)?,
                Err(_) => { set_state(p, scope, &note.id, "conflict")?; attention = true; },
            }
        } else if db_changed {
            let body = render_note(p, scope, &note, &names)?;
            match write_note(path, &body, Some(&binding.last_sha)) {
                Ok(digest) => mark_synced(p, scope, &note.id, &binding.relative_path, &digest, note.revision)?,
                Err(_) => { set_state(p, scope, &note.id, "conflict")?; attention = true; },
            }
        } else if binding.state != "synced" { set_state(p, scope, &note.id, "synced")?; }
    }
    // New files are imported as owner drafts. No deletion or implicit promotion.
    for (relative, (path, contents)) in &files {
        if bound_paths.contains(relative) { continue; }
        let incoming = std::str::from_utf8(contents).ok().and_then(|text| parse_import_file(path, root, text).ok());
        let Some(incoming) = incoming else { attention = true; continue; };
        let body = export_links(&incoming.body, &path_to_id);
        let note = match create_note(p, scope, &incoming.title, &body, &incoming.tags) {
            Ok(note) => note, Err(_) => { attention = true; continue; }
        };
        mark_synced(p, scope, &note.id, relative, &sha(contents), note.revision)?;
        names.insert(note.id, relative.clone());
    }
    // Reserve every output filename before rendering links, including links to notes that
    // will be written later in this scan. Never overwrite an existing or missing binding.
    let mut reserved: BTreeSet<_> = files.keys().cloned().chain(names.values().cloned()).collect();
    let mut to_export = Vec::new();
    for note in all_notes(p, scope)? {
        if names.contains_key(&note.id) { continue; }
        let base = export_filename(&note);
        let mut relative = format!("{base}.md");
        if reserved.contains(&relative) || root.join(&relative).exists() {
            relative = format!("{base}-{}.md", note.id);
        }
        if reserved.contains(&relative) || root.join(&relative).exists() {
            return Err(LkeError::Conflict("vault output filename already exists".into()));
        }
        reserved.insert(relative.clone());
        names.insert(note.id.clone(), relative.clone());
        to_export.push((note, relative));
    }
    for (note, relative) in to_export {
        let path = safe_path(root, &relative)?;
        let body = render_note(p, scope, &note, &names)?;
        let digest = write_note(&path, &body, None)?;
        mark_synced(p, scope, &note.id, &relative, &digest, note.revision)?;
    }
    let c = open(&p.database())?;
    c.execute("UPDATE workspace_vaults SET last_scan_at=?2,last_error=?3 WHERE scope_id=?1",
        params![scope, now()?, if attention { Some("one or more vault files need owner attention") } else { None }])?;
    Ok(())
}

pub fn sync_attached_vaults(p: &DataPaths) -> Result<(), LkeError> {
    let _guard = vault_lock()?;
    let c = open(&p.database())?;
    let mut stmt = c.prepare("SELECT scope_id,root_path FROM workspace_vaults ORDER BY scope_id LIMIT 65")?;
    let vaults = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    if vaults.len() > 64 { return Err(LkeError::Quota("attached vault limit reached".into())); }
    drop(stmt);
    for (scope, root) in vaults {
        if let Err(error) = sync_scope(p, &scope, Path::new(&root)) {
            let message = match error {
                LkeError::Quota(_) => "vault scan limit reached",
                LkeError::Conflict(_) => "vault changed during sync",
                _ => "vault sync needs owner attention",
            };
            c.execute("UPDATE workspace_vaults SET last_scan_at=?2,last_error=?3 WHERE scope_id=?1",
                params![scope, now()?, message])?;
        }
    }
    Ok(())
}

pub fn sync_one_vault(p: &DataPaths, scope: &str) -> Result<(), LkeError> {
    let _guard = vault_lock()?;
    let root = vault_root(p, scope)?.ok_or_else(|| LkeError::NotFound("vault not attached".into()))?;
    sync_scope(p, scope, &root)
}
