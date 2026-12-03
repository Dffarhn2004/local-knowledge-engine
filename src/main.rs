mod agent_skill;
mod capture;
mod chat;
mod error;
mod http;
mod mcp;
mod paths;
mod retrieval;
mod routing_eval;
mod seed;
mod storage;

use retrieval::embedding;
use std::{
    io::{Read, Write},
    process::ExitCode,
};
#[tokio::main]
async fn main() -> ExitCode {
    match run(std::env::args().skip(1)).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lke: {e}");
            ExitCode::from(2)
        }
    }
}
async fn run(mut a: impl Iterator<Item = String>) -> Result<(), error::LkeError> {
    match a.next().as_deref() {
        Some("--version") | Some("version") => {
            if let Some(value) = a.next() {
                return Err(error::LkeError::Input(format!(
                    "unexpected argument {value}"
                )));
            }
            println!("lke {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("validate-seeds") => {
            let r = seed::validate_embedded()?;
            println!(
                "PASS {} catalog, {} skills, {} sources",
                r.catalog_topics, r.starter_skills, r.sources
            );
            Ok(())
        }
        Some("serve") => mcp::serve(paths::DataPaths::resolve()?).await,
        Some("init") => {
            let r = storage::init(&paths::DataPaths::resolve()?)?;
            println!("initialized {}", r.db.display());
            Ok(())
        }
        Some("doctor") => {
            println!(
                "integrity: {}",
                storage::doctor(&paths::DataPaths::resolve()?)?
            );
            Ok(())
        }
        Some("notes") => match a.next().as_deref() {
            Some("export") => {
                let scope = arg(&mut a, "personal or project scope ID")?;
                let parent = arg(&mut a, "existing output parent directory")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!("unexpected argument {value}")));
                }
                let (directory, count) = storage::export_note_vault(
                    &paths::DataPaths::resolve()?, &scope, std::path::Path::new(&parent),
                )?;
                println!("exported {count} draft notes to {}", directory.display());
                Ok(())
            }
            Some("import") => {
                let scope = arg(&mut a, "personal or project scope ID")?;
                let directory = arg(&mut a, "Markdown vault directory")?;
                let paths = paths::DataPaths::resolve()?;
                match a.next().as_deref() {
                    Some("--dry-run") => {
                        if a.next().is_some() { return Err(error::LkeError::Input("unexpected import argument".into())); }
                        let preview = storage::preview_note_import(&paths, &scope, std::path::Path::new(&directory))?;
                        println!("{}", serde_json::to_string_pretty(&preview)?);
                        Ok(())
                    }
                    Some("--apply") => {
                        let hash = arg(&mut a, "preview expected_hash")?;
                        if a.next().is_some() { return Err(error::LkeError::Input("unexpected import argument".into())); }
                        let (count, backup) = storage::apply_note_import(&paths, &scope, std::path::Path::new(&directory), &hash)?;
                        println!("imported {count} draft notes; verified backup: {}", backup.display());
                        Ok(())
                    }
                    _ => Err(error::LkeError::Input("usage: lke notes import <scope> <directory> --dry-run | --apply <expected_hash>".into())),
                }
            }
            _ => Err(error::LkeError::Input("usage: lke notes <export|import> ...".into())),
        },
        Some("project") => {
            let first = arg(&mut a, "register, list, alias, or directory")?;
            match first.as_str() {
                "list" => {
                    for p in storage::project_list(&paths::DataPaths::resolve()?)? {
                        println!("{}\t{}\t{}", p.id, p.name, p.root);
                    }
                    Ok(())
                }
                "register" => {
                    let root = arg(&mut a, "directory")?;
                    let name = a.next();
                    let p =
                        storage::project(&paths::DataPaths::resolve()?, &root, name.as_deref())?;
                    println!("project={} scope={}", p.id, p.scope);
                    Ok(())
                }
                "alias" => {
                    let id = arg(&mut a, "project UUID")?;
                    let root = arg(&mut a, "worktree directory")?;
                    let p = storage::project_alias(&paths::DataPaths::resolve()?, &id, &root)?;
                    println!("worktree linked to scope {}", p.scope);
                    Ok(())
                }
                _ => {
                    let name = a.next();
                    let p =
                        storage::project(&paths::DataPaths::resolve()?, &first, name.as_deref())?;
                    println!("project={} scope={}", p.id, p.scope);
                    Ok(())
                }
            }
        }
        Some("agent") => match a.next().as_deref() {
            Some("add") => {
                let scope = arg(&mut a, "scope UUID")?;
                let name = arg(&mut a, "agent name")?;
                let issued = storage::agent_issue(&paths::DataPaths::resolve()?, &scope, &name)?;
                println!("agent_id={}", issued.agent_id);
                println!("scope={scope}");
                println!("credential (shown once; store securely): {}", issued.token);
                Ok(())
            }
            Some("revoke") => {
                let id = arg(&mut a, "agent UUID")?;
                storage::agent_revoke(&paths::DataPaths::resolve()?, &id)?;
                println!("revoked agent {id}");
                Ok(())
            }
            Some(action @ ("grant-master" | "revoke-master")) => {
                let id = arg(&mut a, "agent UUID")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let paths = paths::DataPaths::resolve()?;
                if action == "grant-master" {
                    storage::agent_grant_master_read(&paths, &id)?;
                    println!("agent {id} can now read approved Master skills");
                } else {
                    storage::agent_revoke_master_read(&paths, &id)?;
                    println!("removed Master read from agent {id}");
                }
                Ok(())
            }
            Some("verify") => {
                let scope = arg(&mut a, "scope UUID")?;
                let write = match a.next().as_deref() {
                    Some("--write") => true,
                    None => false,
                    Some(value) => {
                        return Err(error::LkeError::Input(format!(
                            "unexpected argument {value}"
                        )));
                    }
                };
                let mut token = Vec::new();
                std::io::stdin().lock().take(1025).read_to_end(&mut token)?;
                if token.len() > 1024 {
                    return Err(error::LkeError::Input("agent credential too long".into()));
                }
                let token = std::str::from_utf8(&token)
                    .map_err(|_| error::LkeError::Input("agent credential must be UTF-8".into()))?;
                let auth = storage::authorize_agent(&paths::DataPaths::resolve()?, token.trim())?;
                if !storage::agent_has_scope(&auth, &scope, write) {
                    return Err(error::LkeError::Input(
                        "agent is not authorized for requested scope".into(),
                    ));
                }
                println!(
                    "authorized agent={} scope={} access={}",
                    auth.agent_id,
                    scope,
                    if write { "write" } else { "read" }
                );
                Ok(())
            }
            _ => Err(error::LkeError::Input(
                "usage: lke agent <add|revoke|grant-master|revoke-master|verify>".into(),
            )),
        },
        Some("skill") => match a.next().as_deref() {
            Some("evaluate") => {
                let source = arg(&mut a, "routing evaluation fixture JSON")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let mut input = Vec::new();
                std::fs::File::open(&source)?
                    .take(1024 * 1024 + 1)
                    .read_to_end(&mut input)?;
                if input.len() > 1024 * 1024 {
                    return Err(error::LkeError::Input(
                        "routing fixture exceeds 1 MiB".into(),
                    ));
                }
                let fixture: routing_eval::RoutingFixture = serde_json::from_slice(&input)?;
                let report = routing_eval::evaluate(&paths::DataPaths::resolve()?, &fixture)?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                Ok(())
            }
            Some("list") => {
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let paths = paths::DataPaths::resolve()?;
                let mut skills = Vec::new();
                let mut offset = 0usize;
                loop {
                    let page =
                        storage::list_active_skills(&paths, None, None, offset, 50)?;
                    let count = page.len();
                    if skills.len().saturating_add(count) > 500 {
                        return Err(error::LkeError::Quota(
                            "skill list output exceeds 500 active skills; use master search"
                                .into(),
                        ));
                    }
                    skills.extend(page);
                    if count < 50 {
                        break;
                    }
                    offset += count;
                }
                println!("{}", serde_json::to_string_pretty(&skills)?);
                Ok(())
            }
            Some("diff") => {
                let source = arg(&mut a, "manifest JSON file")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let mut input = Vec::new();
                std::fs::File::open(&source)?
                    .take(256 * 1024 + 1)
                    .read_to_end(&mut input)?;
                if input.len() > 256 * 1024 {
                    return Err(error::LkeError::Input(
                        "skill manifest exceeds 256 KiB".into(),
                    ));
                }
                let manifest: storage::MasterImportInput = serde_json::from_slice(&input)?;
                let diff = storage::preview_master_import_diff(
                    &paths::DataPaths::resolve()?,
                    &manifest,
                )?;
                println!("{}", serde_json::to_string_pretty(&diff)?);
                Ok(())
            }

            Some("preview-batch") => {
                let directory = arg(&mut a, "directory containing manifest JSON files")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let directory_path = std::path::Path::new(&directory);
                let root = std::fs::symlink_metadata(directory_path)?;
                if !root.file_type().is_dir() {
                    return Err(error::LkeError::Input(
                        "manifest batch must be a real directory".into(),
                    ));
                }
                let mut manifest_files = Vec::new();
                for entry in std::fs::read_dir(directory_path)? {
                    let entry = entry?;
                    if !entry.file_type()?.is_file() {
                        return Err(error::LkeError::Input(
                            "manifest batch may contain only regular JSON files".into(),
                        ));
                    }
                    let name = entry
                        .file_name()
                        .into_string()
                        .map_err(|_| error::LkeError::Input(
                            "manifest filenames must be UTF-8".into(),
                        ))?;
                    if !name.ends_with(".json") {
                        return Err(error::LkeError::Input(
                            "manifest batch may contain only .json files".into(),
                        ));
                    }
                    manifest_files.push((name, entry.path()));
                    if manifest_files.len() > 20 {
                        return Err(error::LkeError::Input(
                            "manifest preview batch is limited to 20 files".into(),
                        ));
                    }
                }
                manifest_files.sort_by(|left, right| left.0.cmp(&right.0));
                if manifest_files.is_empty() {
                    return Err(error::LkeError::Input(
                        "manifest batch directory contains no JSON files".into(),
                    ));
                }

                let mut manifests = Vec::with_capacity(manifest_files.len());
                for (_, path) in manifest_files {
                    let mut input = Vec::new();
                    std::fs::File::open(path)?
                        .take(256 * 1024 + 1)
                        .read_to_end(&mut input)?;
                    if input.len() > 256 * 1024 {
                        return Err(error::LkeError::Input(
                            "skill manifest exceeds 256 KiB".into(),
                        ));
                    }
                    manifests.push(serde_json::from_slice::<storage::MasterImportInput>(&input)?);
                }
                let preview = storage::preview_master_import_batch(
                    &paths::DataPaths::resolve()?,
                    &manifests,
                )?;
                println!("{}", serde_json::to_string_pretty(&preview)?);
                Ok(())
            }

            Some("preview") => {
                let source = arg(&mut a, "manifest JSON file")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let mut input = Vec::new();
                std::fs::File::open(&source)?
                    .take(256 * 1024 + 1)
                    .read_to_end(&mut input)?;
                if input.len() > 256 * 1024 {
                    return Err(error::LkeError::Input(
                        "skill manifest exceeds 256 KiB".into(),
                    ));
                }
                let manifest: storage::MasterImportInput = serde_json::from_slice(&input)?;
                let preview =
                    storage::preview_master_import(&paths::DataPaths::resolve()?, &manifest)?;
                println!("{}", serde_json::to_string_pretty(&preview)?);
                Ok(())
            }
            Some("inspect-folder") => {
                let directory = arg(&mut a, "parent directory containing skill directories")?;
                let pack_id_prefix = arg(&mut a, "pack id prefix")?;
                let version = arg(&mut a, "pack version")?;
                let source_url = arg(&mut a, "upstream HTTPS URL")?;
                let upstream_revision = arg(&mut a, "upstream revision")?;
                let license_identifier = arg(&mut a, "reviewed license identifier")?;
                let license_text_sha256 = a.next();
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let report = agent_skill::inspect_batch_directory(
                    std::path::Path::new(&directory),
                    &pack_id_prefix,
                    &version,
                    &source_url,
                    &upstream_revision,
                    &license_identifier,
                    license_text_sha256.as_deref(),
                )?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                Ok(())
            }

            Some("manifests-valid-only") => {
                let directory = arg(&mut a, "parent directory containing skill directories")?;
                let pack_id_prefix = arg(&mut a, "pack id prefix")?;
                let version = arg(&mut a, "pack version")?;
                let source_url = arg(&mut a, "upstream HTTPS URL")?;
                let upstream_revision = arg(&mut a, "upstream revision")?;
                let license_identifier = arg(&mut a, "reviewed license identifier")?;
                let output_parent = arg(&mut a, "output parent directory")?;
                let license_text_sha256 = a.next();
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }

                let (manifests, mut report) = agent_skill::manifests_from_directory_best_effort(
                    std::path::Path::new(&directory),
                    &pack_id_prefix,
                    &version,
                    &source_url,
                    &upstream_revision,
                    &license_identifier,
                    license_text_sha256.as_deref(),
                )?;
                if let Some(fields) = report.as_object_mut() {
                    fields.insert(
                        "mode".into(),
                        serde_json::json!("best_effort_agent_skills_manifest_generation"),
                    );
                    fields.insert("manifest_files_written".into(), serde_json::json!(true));
                    fields.insert("manifest_output_directory".into(), serde_json::json!("manifests"));
                    fields.insert("staged_in_lke".into(), serde_json::json!(false));
                    fields.insert("activated".into(), serde_json::json!(false));
                }
                let mut outputs = Vec::with_capacity(manifests.len());
                let mut skill_ids = std::collections::BTreeSet::new();
                for manifest in &manifests {
                    let skill_id = manifest
                        .skills
                        .first()
                        .map(|skill| skill.id.as_str())
                        .ok_or_else(|| error::LkeError::Integrity(
                            "generated manifest has no skill".into(),
                        ))?;
                    if !skill_ids.insert(skill_id.to_string()) {
                        return Err(error::LkeError::Integrity(
                            "generated batch contains duplicate skill IDs".into(),
                        ));
                    }
                    let content = serde_json::to_string_pretty(manifest)?;
                    if content.len() > 256 * 1024 {
                        return Err(error::LkeError::Quota(format!(
                            "manifest for {skill_id} exceeds 256 KiB"
                        )));
                    }
                    outputs.push((format!("{skill_id}.json"), content));
                }
                let report_content = serde_json::to_string_pretty(&report)?;
                if report_content.len() > 2 * 1024 * 1024 {
                    return Err(error::LkeError::Quota(
                        "folder preflight report exceeds 2 MiB".into(),
                    ));
                }

                let parent = std::path::PathBuf::from(output_parent);
                std::fs::create_dir_all(&parent)?;
                let target = parent.join("agent-skills-manifests");
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    let mut builder = std::fs::DirBuilder::new();
                    builder.mode(0o700);
                    builder.create(&target)?;
                }
                #[cfg(not(unix))]
                std::fs::DirBuilder::new().create(&target)?;

                let manifest_directory = target.join("manifests");
                if let Err(error) = std::fs::create_dir(&manifest_directory) {
                    let _ = std::fs::remove_dir(&target);
                    return Err(error.into());
                }

                let mut created_files = Vec::with_capacity(outputs.len().saturating_add(1));
                let write_result = (|| -> Result<(), error::LkeError> {
                    for (name, content) in &outputs {
                        let path = manifest_directory.join(name);
                        created_files.push(path.clone());
                        write_new_export_file(&path, content)?;
                    }
                    let report_path = target.join("REPORT.json");
                    created_files.push(report_path.clone());
                    write_new_export_file(&report_path, &report_content)?;
                    Ok(())
                })();
                if let Err(error) = write_result {
                    for path in created_files.iter().rev() {
                        let _ = std::fs::remove_file(path);
                    }
                    let _ = std::fs::remove_dir(&manifest_directory);
                    let _ = std::fs::remove_dir(&target);
                    return Err(error);
                }

                let valid = report.get("valid_count").and_then(serde_json::Value::as_u64).unwrap_or(0);
                let invalid = report.get("invalid_count").and_then(serde_json::Value::as_u64).unwrap_or(0);
                println!(
                    "generated={} skipped={} manifests={} report={}; run skill preview-batch on the manifests directory before owner-dashboard submission",
                    valid,
                    invalid,
                    manifest_directory.display(),
                    target.join("REPORT.json").display()
                );
                Ok(())
            }

            Some("manifests") => {
                let directory = arg(&mut a, "parent directory containing skill directories")?;
                let pack_id_prefix = arg(&mut a, "pack id prefix")?;
                let version = arg(&mut a, "pack version")?;
                let source_url = arg(&mut a, "upstream HTTPS URL")?;
                let upstream_revision = arg(&mut a, "upstream revision")?;
                let license_identifier = arg(&mut a, "reviewed license identifier")?;
                let output_parent = arg(&mut a, "output parent directory")?;
                let license_text_sha256 = a.next();
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }

                let manifests = agent_skill::manifests_from_directory(
                    std::path::Path::new(&directory),
                    &pack_id_prefix,
                    &version,
                    &source_url,
                    &upstream_revision,
                    &license_identifier,
                    license_text_sha256.as_deref(),
                )?;
                let parent = std::path::PathBuf::from(output_parent);
                std::fs::create_dir_all(&parent)?;
                let target = parent.join(format!("{pack_id_prefix}-{version}-manifests"));
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    let mut builder = std::fs::DirBuilder::new();
                    builder.mode(0o700);
                    builder.create(&target)?;
                }
                #[cfg(not(unix))]
                std::fs::DirBuilder::new().create(&target)?;

                let mut output_files = Vec::with_capacity(manifests.len());
                let write_result = (|| -> Result<(), error::LkeError> {
                    for manifest in &manifests {
                        let skill_id = manifest
                            .skills
                            .first()
                            .map(|skill| skill.id.as_str())
                            .ok_or_else(|| error::LkeError::Integrity(
                                "generated batch manifest has no skill".into(),
                            ))?;
                        let output = target.join(format!("{skill_id}.json"));
                        output_files.push(output.clone());
                        let content = serde_json::to_string_pretty(manifest)?;
                        write_new_export_file(&output, &content)?;
                    }
                    Ok(())
                })();
                if let Err(error) = write_result {
                    for output in output_files {
                        let _ = std::fs::remove_file(output);
                    }
                    let _ = std::fs::remove_dir(&target);
                    return Err(error);
                }
                println!(
                    "manifests={} directory={}; preview each manifest before owner-dashboard submission",
                    manifests.len(),
                    target.display()
                );
                Ok(())
            }

            Some("manifest") => {
                let directory = arg(&mut a, "Agent Skills directory")?;
                let pack_id = arg(&mut a, "pack id")?;
                let version = arg(&mut a, "pack version")?;
                let source_url = arg(&mut a, "upstream HTTPS URL")?;
                let upstream_revision = arg(&mut a, "upstream revision")?;
                let license_identifier = arg(&mut a, "reviewed license identifier")?;
                let output = arg(&mut a, "new manifest output file")?;
                let license_text_sha256 = a.next();
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let manifest = agent_skill::manifest_from_directory(
                    std::path::Path::new(&directory),
                    pack_id,
                    version,
                    source_url,
                    upstream_revision,
                    license_identifier,
                    license_text_sha256,
                )?;
                let content = serde_json::to_string_pretty(&manifest)?;
                write_new_export_file(std::path::Path::new(&output), &content)?;
                println!(
                    "manifest={} skills={} resources={}; submit through owner dashboard",
                    output,
                    manifest.skills.len(),
                    manifest.resources.len()
                );
                Ok(())
            }
            Some("export-all") => {
                let destination = arg(&mut a, "output parent directory")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let data_paths = paths::DataPaths::resolve()?;
                let mut skill_rows = Vec::new();
                let mut offset = 0usize;
                loop {
                    let page = storage::list_active_skills(&data_paths, None, None, offset, 50)?;
                    let count = page.len();
                    if skill_rows.len().saturating_add(count) > 500 {
                        return Err(error::LkeError::Quota(
                            "bulk skill export is limited to 500 active skills".into(),
                        ));
                    }
                    skill_rows.extend(page);
                    if count < 50 {
                        break;
                    }
                    offset += count;
                }
                if skill_rows.is_empty() {
                    println!("no active owner-approved skills to export");
                    return Ok(());
                }

                let mut exports: Vec<(String, storage::AgentSkillExport)> =
                    Vec::with_capacity(skill_rows.len());
                let mut total_bytes = 0usize;
                for row in skill_rows {
                    let stable_key = row
                        .get("stable_key")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| error::LkeError::Integrity(
                            "active skill inventory is missing stable_key".into(),
                        ))?
                        .to_string();
                    let export = storage::export_agent_skill(&data_paths, &stable_key)?;
                    if exports
                        .iter()
                        .any(|(_, previous)| previous.directory_name == export.directory_name)
                    {
                        return Err(error::LkeError::Integrity(
                            "active skill export directory names are not unique".into(),
                        ));
                    }
                    total_bytes = total_bytes.saturating_add(export.skill_md.len());
                    for resource in &export.resources {
                        total_bytes = total_bytes.saturating_add(resource.content_text.len());
                    }
                    if total_bytes > 25 * 1024 * 1024 {
                        return Err(error::LkeError::Quota(
                            "bulk Agent Skills export exceeds 25 MiB".into(),
                        ));
                    }
                    exports.push((stable_key, export));
                }

                let parent = std::path::PathBuf::from(destination);
                std::fs::create_dir_all(&parent)?;
                for (_, export) in &exports {
                    let target = parent.join(&export.directory_name);
                    match std::fs::symlink_metadata(&target) {
                        Ok(_) => {
                            return Err(error::LkeError::Conflict(format!(
                                "export target already exists: {}",
                                target.display()
                            )));
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error.into()),
                    }
                }

                let mut created_targets = Vec::with_capacity(exports.len());
                let write_result = (|| -> Result<(), error::LkeError> {
                    for (_, export) in &exports {
                        let target = parent.join(&export.directory_name);
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::DirBuilderExt;
                            let mut builder = std::fs::DirBuilder::new();
                            builder.mode(0o700);
                            builder.create(&target)?;
                        }
                        #[cfg(not(unix))]
                        std::fs::DirBuilder::new().create(&target)?;
                        created_targets.push(target.clone());

                        write_new_export_file(&target.join("SKILL.md"), &export.skill_md)?;
                        for resource in &export.resources {
                            let path = target.join(&resource.path);
                            if let Some(resource_parent) = path.parent() {
                                std::fs::create_dir_all(resource_parent)?;
                            }
                            write_new_export_file(&path, &resource.content_text)?;
                        }
                    }
                    Ok(())
                })();
                if let Err(error) = write_result {
                    for target in created_targets.iter().rev() {
                        let _ = std::fs::remove_dir_all(target);
                    }
                    return Err(error);
                }
                println!(
                    "exported_skills={} bytes={} parent={}",
                    exports.len(),
                    total_bytes,
                    parent.display()
                );
                Ok(())
            }

            Some("export") => {
                let stable_key = arg(&mut a, "active skill key")?;
                let destination = arg(&mut a, "output parent directory")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let export =
                    storage::export_agent_skill(&paths::DataPaths::resolve()?, &stable_key)?;
                let parent = std::path::PathBuf::from(destination);
                std::fs::create_dir_all(&parent)?;
                let target = parent.join(&export.directory_name);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    let mut builder = std::fs::DirBuilder::new();
                    builder.mode(0o700);
                    builder.create(&target)?;
                }
                #[cfg(not(unix))]
                std::fs::DirBuilder::new().create(&target)?;
                let write_result = (|| -> Result<(), error::LkeError> {
                    write_new_export_file(&target.join("SKILL.md"), &export.skill_md)?;
                    for resource in &export.resources {
                        let path = target.join(&resource.path);
                        if let Some(resource_parent) = path.parent() {
                            std::fs::create_dir_all(resource_parent)?;
                        }
                        write_new_export_file(&path, &resource.content_text)?;
                    }
                    Ok(())
                })();
                if let Err(error) = write_result {
                    let _ = std::fs::remove_dir_all(&target);
                    return Err(error);
                }
                println!(
                    "exported skill={} resources={} directory={}",
                    stable_key,
                    export.resources.len(),
                    target.display()
                );
                Ok(())
            }
            _ => Err(error::LkeError::Input(
                "usage: lke skill <list|export|export-all|manifest|manifests|preview|preview-batch|diff|evaluate> ...".into(),
            )),
        },
        Some("master") => match a.next().as_deref() {
            Some("status") => {
                let c = storage::master_counts(&paths::DataPaths::resolve()?)?;
                println!(
                    "catalog={} starter={} sources={} active={}",
                    c.0, c.1, c.2, c.3
                );
                Ok(())
            }
            Some("search") => {
                let query = arg(&mut a, "query")?;
                let results = storage::master_search(&paths::DataPaths::resolve()?, &query)?;
                println!("{}", serde_json::to_string(&results)?);
                Ok(())
            }
            _ => Err(error::LkeError::Input(
                "usage: lke master <status|search>".into(),
            )),
        },
        Some("model") => match a.next().as_deref() {
            Some("status") => {
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&storage::embedding_model_status(
                        &paths::DataPaths::resolve()?
                    )?)?
                );
                Ok(())
            }
            Some("pack-create") => {
                let output = arg(&mut a, "new empty output directory")?;
                let dimensions = match a.next() {
                    Some(value) => value.parse::<usize>().map_err(|_| {
                        error::LkeError::Input("dimensions must be a positive integer".into())
                    })?,
                    None => embedding::DEFAULT_DIMENSIONS,
                };
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&storage::embedding_model_pack_create(
                        &output, dimensions
                    )?)?
                );
                Ok(())
            }
            Some("install") => {
                let source = arg(&mut a, "local embedding pack directory")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&storage::embedding_model_install(
                        &paths::DataPaths::resolve()?,
                        &source
                    )?)?
                );
                Ok(())
            }
            Some("activate") => {
                let model_key = arg(&mut a, "model_id@version")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&storage::embedding_model_activate(
                        &paths::DataPaths::resolve()?,
                        &model_key
                    )?)?
                );
                Ok(())
            }
            Some("deactivate") => {
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&storage::embedding_model_deactivate(
                        &paths::DataPaths::resolve()?
                    )?)?
                );
                Ok(())
            }
            Some("remove") => {
                let model_key = arg(&mut a, "model_id@version")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&storage::embedding_model_remove(
                        &paths::DataPaths::resolve()?,
                        &model_key
                    )?)?
                );
                Ok(())
            }
            Some("reindex") => {
                let scope = arg(&mut a, "scope ID")?;
                let limit = match a.next() {
                    Some(value) => value.parse::<usize>().map_err(|_| {
                        error::LkeError::Input("reindex limit must be a positive integer".into())
                    })?,
                    None => 50,
                };
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&storage::embedding_reindex(
                        &paths::DataPaths::resolve()?,
                        &scope,
                        limit
                    )?)?
                );
                Ok(())
            }
            _ => Err(error::LkeError::Input(
                "usage: lke model <status|pack-create|install|activate|deactivate|remove|reindex> ...".into(),
            )),
        },
        Some("capture") => match a.next().as_deref() {
            Some("hook") => {
                let client = capture::CaptureClient::parse(&arg(&mut a, "client (cursor|codex|claude)")?)?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                capture::run_hook(client)
            }
            Some("adapter-print") => {
                let client = capture::CaptureClient::parse(&arg(&mut a, "client (cursor|codex|claude)")?)?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                capture::print_adapter_template(client)
            }
            Some("template") => {
                let output = arg(&mut a, "new session summary JSON file")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let template = serde_json::json!({
                    "goal": "Describe the task goal",
                    "completed": [],
                    "pending": [],
                    "blockers": [],
                    "decisions": [],
                    "affected_paths": [],
                    "validation": {
                        "command": "Describe validation performed",
                        "result": "not run"
                    },
                    "next_action": "Describe the next concrete action"
                });
                let content = serde_json::to_string_pretty(&template)?;
                write_new_export_file(std::path::Path::new(&output), &content)?;
                println!("summary_template={}", output);
                Ok(())
            }
            Some("start") => {
                let scope_id = arg(&mut a, "scope ID")?;
                let goal = arg(&mut a, "session goal")?;
                let idempotency_key = arg(&mut a, "idempotency key")?;
                let token_env_name = arg(&mut a, "agent token environment variable name")?;
                let branch = a.next();
                let commit_sha = a.next();
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let data_paths = paths::DataPaths::resolve()?;
                let auth = capture_agent_auth(&data_paths, &token_env_name)?;
                let session = storage::session_start(
                    &data_paths,
                    &auth.agent_id,
                    &scope_id,
                    &goal,
                    branch.as_deref(),
                    commit_sha.as_deref(),
                    &idempotency_key,
                )?;
                println!(
                    "{}",
                    serde_json::json!({
                        "session_id": session.id,
                        "scope_id": session.scope_id,
                        "status": session.status,
                        "latest_sequence": session.latest_sequence,
                        "created_at": session.created_at
                    })
                );
                Ok(())
            }
            Some("checkpoint") => {
                let scope_id = arg(&mut a, "scope ID")?;
                let session_id = arg(&mut a, "session ID")?;
                let expected_sequence = arg(&mut a, "expected checkpoint sequence")?
                    .parse::<i64>()
                    .map_err(|_| error::LkeError::Input(
                        "checkpoint sequence must be a non-negative integer".into(),
                    ))?;
                let idempotency_key = arg(&mut a, "idempotency key")?;
                let summary_path = arg(&mut a, "checkpoint summary JSON file")?;
                let token_env_name = arg(&mut a, "agent token environment variable name")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }

                let data_paths = paths::DataPaths::resolve()?;
                let auth = capture_agent_auth(&data_paths, &token_env_name)?;
                let summary = capture_summary_json(&summary_path)?;
                let checkpoint = storage::session_checkpoint(
                    &data_paths,
                    &auth.agent_id,
                    &scope_id,
                    &session_id,
                    expected_sequence,
                    &summary,
                    &idempotency_key,
                )?;
                println!(
                    "{}",
                    serde_json::json!({
                        "checkpoint_id": checkpoint.id,
                        "session_id": checkpoint.session_id,
                        "sequence": checkpoint.sequence,
                        "created_at": checkpoint.created_at
                    })
                );
                Ok(())
            }
            Some("end") => {
                let scope_id = arg(&mut a, "scope ID")?;
                let session_id = arg(&mut a, "session ID")?;
                let expected_sequence = arg(&mut a, "expected checkpoint sequence")?
                    .parse::<i64>()
                    .map_err(|_| error::LkeError::Input(
                        "checkpoint sequence must be a non-negative integer".into(),
                    ))?;
                let summary_path = arg(&mut a, "final summary JSON file")?;
                let state = arg(&mut a, "session state (complete or partial)")?;
                let idempotency_key = arg(&mut a, "idempotency key")?;
                let token_env_name = arg(&mut a, "agent token environment variable name")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }

                let data_paths = paths::DataPaths::resolve()?;
                let auth = capture_agent_auth(&data_paths, &token_env_name)?;
                let summary = capture_summary_json(&summary_path)?;
                let result = storage::session_end(
                    &data_paths,
                    &auth.agent_id,
                    storage::SessionEndRequest {
                        scope_id,
                        session_id,
                        expected_sequence,
                        summary,
                        state,
                        idempotency_key,
                    },
                )?;
                println!(
                    "{}",
                    serde_json::json!({
                        "session_id": result.session_id,
                        "checkpoint_id": result.checkpoint_id,
                        "handover_id": result.handover_id,
                        "sequence": result.sequence,
                        "state": result.state,
                        "closed_at": result.closed_at
                    })
                );
                Ok(())
            }
            Some("handovers") => {
                let scope_id = arg(&mut a, "scope ID")?;
                let token_env_name = arg(&mut a, "agent token environment variable name")?;
                let limit = match a.next() {
                    Some(value) => value.parse::<usize>().map_err(|_| {
                        error::LkeError::Input("handover limit must be a positive integer".into())
                    })?,
                    None => 10,
                };
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let data_paths = paths::DataPaths::resolve()?;
                let auth = capture_agent_auth(&data_paths, &token_env_name)?;
                let handovers =
                    storage::list_handovers(&data_paths, &auth.agent_id, &scope_id, limit)?;
                println!("{}", serde_json::to_string(&handovers)?);
                Ok(())
            }
            Some("handover") => {
                let scope_id = arg(&mut a, "scope ID")?;
                let session_id = arg(&mut a, "session ID")?;
                let token_env_name = arg(&mut a, "agent token environment variable name")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let data_paths = paths::DataPaths::resolve()?;
                let auth = capture_agent_auth(&data_paths, &token_env_name)?;
                let handover = storage::get_handover(
                    &data_paths,
                    &auth.agent_id,
                    &scope_id,
                    &session_id,
                )?;
                println!("{}", serde_json::to_string(&handover)?);
                Ok(())
            }
            _ => Err(error::LkeError::Input(
                "usage: lke capture <template|start|checkpoint|end|handover|handovers|hook|adapter-print> ...; see docs/CAPTURE_ADAPTERS.md".into(),
            )),
        },
        Some("memory") => match a.next().as_deref() {
            Some("write") => {
                let mut b = Vec::new();
                std::io::stdin()
                    .lock()
                    .take(24 * 1024 + 1)
                    .read_to_end(&mut b)?;
                if b.len() > 24 * 1024 {
                    return Err(error::LkeError::Input("JSON exceeds 24 KiB".into()));
                }
                let i: storage::Write = serde_json::from_slice(&b)?;
                let m = storage::write(&paths::DataPaths::resolve()?, i)?;
                println!("{} revision {} {}", m.id, m.revision, m.state);
                Ok(())
            }
            Some("review") => {
                let scope = arg(&mut a, "scope")?;
                let id = arg(&mut a, "node id")?;
                let revision = arg(&mut a, "revision")?
                    .parse::<i64>()
                    .map_err(|_| error::LkeError::Input("revision must be integer".into()))?;
                let m = storage::review_as_owner(
                    &paths::DataPaths::resolve()?,
                    &scope,
                    &id,
                    revision,
                )?;
                println!("reviewed {} revision {} is active", m.id, m.revision);
                Ok(())
            }
            Some("relate") => {
                let scope = arg(&mut a, "scope")?;
                let source = arg(&mut a, "source node")?;
                let target = arg(&mut a, "target node")?;
                let relation = arg(&mut a, "relation")?;
                let evidence = arg(&mut a, "evidence reference")?;
                let edge = storage::relate(
                    &paths::DataPaths::resolve()?,
                    &scope,
                    &source,
                    &target,
                    &relation,
                    &evidence,
                )?;
                println!("edge {edge}");
                Ok(())
            }
            Some("get") => {
                let s = arg(&mut a, "scope")?;
                let id = arg(&mut a, "node id")?;
                println!(
                    "{}",
                    serde_json::to_string(&storage::get(&paths::DataPaths::resolve()?, &s, &id)?)?
                );
                Ok(())
            }
            Some("search") => {
                let scope = arg(&mut a, "scope")?;
                let query = arg(&mut a, "query")?;
                let include_drafts = match a.next().as_deref() {
                    Some("--include-drafts") => true,
                    None => false,
                    Some(value) => {
                        return Err(error::LkeError::Input(format!(
                            "unexpected argument {value}"
                        )));
                    }
                };
                let results = storage::search(
                    &paths::DataPaths::resolve()?,
                    &scope,
                    &query,
                    include_drafts,
                    8,
                )?;
                println!("{}", serde_json::to_string(&results)?);
                Ok(())
            }
            _ => Err(error::LkeError::Input(
                "usage: lke memory <write|get>".into(),
            )),
        },
        Some("graph") => match a.next().as_deref() {
            Some("export") => {
                let scope = arg(&mut a, "scope")?;
                let destination = arg(&mut a, "output file")?;
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let contents = storage::graph_export(&paths::DataPaths::resolve()?, &scope)?;
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                let mut file = options.open(&destination)?;
                file.write_all(contents.as_bytes())?;
                file.sync_all()?;
                println!(
                    "exported scope={scope} bytes={} file={destination}",
                    contents.len()
                );
                Ok(())
            }
            Some("import") => {
                let scope = arg(&mut a, "target scope")?;
                let source = arg(&mut a, "input file")?;
                let mode = arg(&mut a, "--dry-run or --apply")?;
                if !matches!(mode.as_str(), "--dry-run" | "--apply") {
                    return Err(error::LkeError::Input(
                        "graph import requires --dry-run or --apply".into(),
                    ));
                }
                if let Some(value) = a.next() {
                    return Err(error::LkeError::Input(format!(
                        "unexpected argument {value}"
                    )));
                }
                let mut input = Vec::new();
                std::fs::File::open(&source)?
                    .take((storage::MAX_GRAPH_BUNDLE_BYTES + 1) as u64)
                    .read_to_end(&mut input)?;
                if input.len() > storage::MAX_GRAPH_BUNDLE_BYTES {
                    return Err(error::LkeError::Input(format!(
                        "graph bundle exceeds {} MiB",
                        storage::MAX_GRAPH_BUNDLE_BYTES / (1024 * 1024)
                    )));
                }
                if mode == "--dry-run" {
                    let plan =
                        storage::graph_import_plan(&paths::DataPaths::resolve()?, &scope, &input)?;
                    println!("{}", serde_json::to_string_pretty(&plan)?);
                } else {
                    let result =
                        storage::graph_import_apply(&paths::DataPaths::resolve()?, &scope, &input)?;
                    println!("{}", serde_json::to_string_pretty(&result)?);
                }
                Ok(())
            }
            _ => Err(error::LkeError::Input(
                "usage: lke graph <export|import>".into(),
            )),
        },
        Some("backup") => {
            let d = a.next();
            println!(
                "{}",
                storage::backup(&paths::DataPaths::resolve()?, d.as_deref())?.display()
            );
            Ok(())
        }
        Some("restore") => {
            let source = arg(&mut a, "backup database")?;
            let destination = a.next();
            let path = storage::restore_to_scratch(
                &paths::DataPaths::resolve()?,
                &source,
                destination.as_deref(),
            )?;
            println!("validated restore copy {}", path.display());
            Ok(())
        }
        _ => {
            println!(
                "lke --version | init | serve | doctor | model <status|pack-create|install|activate|deactivate|remove|reindex> ... | capture <template|start|checkpoint|end|handover|handovers|hook|adapter-print> ... | project register <directory> [name] | project list | project alias <uuid> <worktree> | agent add <scope-uuid> <name> | agent revoke <agent-uuid> | agent grant-master <agent-uuid> | agent revoke-master <agent-uuid> | agent verify <scope-uuid> [--write] < credential-stdin | master status | master search <query> | skill list | skill export <active-skill-key> <output-parent-directory> | skill export-all <output-parent-directory> | skill preview <manifest-json> | skill manifest <directory> <pack-id> <version> <source-url> <revision> <license> <output-json> [license-sha256] | skill inspect-folder <parent-directory> <pack-id-prefix> <version> <source-url> <revision> <license> [license-sha256] | skill manifests-valid-only <parent-directory> <pack-id-prefix> <version> <source-url> <revision> <license> <output-parent> [license-sha256] | skill manifests <parent-directory> <pack-id-prefix> <version> <source-url> <revision> <license> <output-parent> [license-sha256] | skill preview-batch <manifest-directory> | skill diff <manifest-json> | skill evaluate <fixture-json> | memory write < request.json | memory get <scope> <id> | graph export <scope> <file> | graph import <target-scope> <file> --dry-run|--apply | backup [destination] | restore <backup> [scratch-destination] | validate-seeds"
            );
            Ok(())
        }
    }
}
fn write_new_export_file(path: &std::path::Path, content: &str) -> Result<(), error::LkeError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    Ok(())
}
fn capture_agent_auth(
    data_paths: &paths::DataPaths,
    token_env_name: &str,
) -> Result<storage::AgentAuth, error::LkeError> {
    if !valid_env_name(token_env_name) {
        return Err(error::LkeError::Input(
            "agent token environment variable name is invalid".into(),
        ));
    }
    let token = std::env::var(token_env_name).map_err(|_| {
        error::LkeError::Input(format!(
            "agent token environment variable {token_env_name} is not set"
        ))
    })?;
    storage::authorize_agent(data_paths, &token)
}
fn capture_summary_json(path: &str) -> Result<serde_json::Value, error::LkeError> {
    let metadata = std::fs::symlink_metadata(path)?;
    if !metadata.file_type().is_file() {
        return Err(error::LkeError::Input(
            "session summary must be a regular file, not a symlink".into(),
        ));
    }
    let mut input = Vec::new();
    std::fs::File::open(path)?
        .take(16 * 1024 + 1)
        .read_to_end(&mut input)?;
    if input.len() > 16 * 1024 {
        return Err(error::LkeError::Input(
            "session summary input exceeds 16 KiB".into(),
        ));
    }
    // Refuse to echo parse details: serde errors can include summary snippets.
    serde_json::from_slice(&input).map_err(|_| {
        error::LkeError::Input("session summary must be valid JSON object text".into())
    })
}
fn valid_env_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 128
        && bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}
fn arg(a: &mut impl Iterator<Item = String>, n: &str) -> Result<String, error::LkeError> {
    a.next()
        .ok_or_else(|| error::LkeError::Input(format!("missing {n}")))
}
