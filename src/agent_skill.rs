use crate::{
    error::LkeError,
    storage::{MasterImportInput, MasterImportResource, MasterImportSkill},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};

const MAX_SKILL_FILE_BYTES: usize = 40 * 1024;
const MAX_RESOURCE_BYTES: usize = 12 * 1024;
const MAX_RESOURCES: usize = 100;
const MAX_RESOURCE_ENTRIES: usize = 200;

#[derive(Default)]
struct Frontmatter {
    name: Option<String>,
    description: Option<String>,
    license: Option<String>,
    compatibility: Option<String>,
    allowed_tools: Option<String>,
    metadata: BTreeMap<String, String>,
}

pub fn manifest_from_directory(
    directory: &Path,
    pack_id: String,
    version: String,
    source_url: String,
    upstream_revision: String,
    license_identifier: String,
    license_text_sha256: Option<String>,
) -> Result<MasterImportInput, LkeError> {
    let root = fs::symlink_metadata(directory)?;
    if !root.file_type().is_dir() {
        return Err(input_error(
            "skill source must be a real directory, not a symlink",
        ));
    }
    validate_directory_entries(directory)?;
    let skill_path = directory.join("SKILL.md");
    let skill_meta = fs::symlink_metadata(&skill_path)?;
    if !skill_meta.file_type().is_file() {
        return Err(input_error(
            "SKILL.md must be a regular file, not a symlink",
        ));
    }
    let file = read_bounded(&skill_path, MAX_SKILL_FILE_BYTES)?;
    let text =
        String::from_utf8(file).map_err(|_| input_error("SKILL.md must contain UTF-8 text"))?;
    if text
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        return Err(input_error(
            "SKILL.md contains unsupported control characters",
        ));
    }
    let (frontmatter_text, body) = split_frontmatter(&text)?;
    let frontmatter = parse_frontmatter(frontmatter_text)?;
    let name = frontmatter
        .name
        .ok_or_else(|| input_error("SKILL.md frontmatter is missing name"))?;
    let description = frontmatter
        .description
        .ok_or_else(|| input_error("SKILL.md frontmatter is missing description"))?;
    validate_name(&name)?;
    let folder_name = directory
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| input_error("skill directory name must be UTF-8"))?;
    if folder_name != name {
        return Err(input_error(
            "Agent Skills name must match the skill directory name",
        ));
    }
    if description.trim().is_empty() || description.chars().count() > 1024 {
        return Err(input_error("description must contain 1–1024 characters"));
    }
    if frontmatter
        .compatibility
        .as_ref()
        .is_some_and(|value| value.chars().count() > 500)
    {
        return Err(input_error("compatibility must be at most 500 characters"));
    }
    let license_identifier = license_identifier.trim().to_string();
    if let Some(frontmatter_license) = frontmatter.license.as_deref() {
        if frontmatter_license != license_identifier {
            return Err(input_error(
                "provided license must exactly match the SKILL.md license field",
            ));
        }
    }

    let mut content_markdown = body.trim().to_string();
    if content_markdown.is_empty() {
        return Err(input_error("SKILL.md body must contain instructions"));
    }
    if let Some(compatibility) = frontmatter.compatibility {
        if !compatibility.trim().is_empty() {
            content_markdown.push_str("\n\n## Compatibility\n\n");
            content_markdown.push_str(compatibility.trim());
        }
    }
    if let Some(allowed_tools) = frontmatter.allowed_tools {
        if !allowed_tools.trim().is_empty() {
            content_markdown.push_str("\n\n## Declared allowed tools\n\n");
            content_markdown.push_str(allowed_tools.trim());
            content_markdown.push_str(
                "\n\nThis declaration is informational; LKE does not grant or execute tools.",
            );
        }
    }
    if !frontmatter.metadata.is_empty() {
        content_markdown.push_str("\n\n## Agent Skills metadata\n\n");
        for (key, value) in frontmatter.metadata {
            content_markdown.push_str("- ");
            content_markdown.push_str(&key);
            content_markdown.push_str(": ");
            content_markdown.push_str(&single_line(&value));
            content_markdown.push('\n');
        }
    }
    if content_markdown.len() > 32 * 1024 {
        return Err(input_error("skill Markdown body exceeds 32 KiB"));
    }

    let mut resources = Vec::new();
    let mut resource_entries = 0usize;
    for resource_root in ["resources", "references", "assets"] {
        let resource_directory = directory.join(resource_root);
        match fs::symlink_metadata(&resource_directory) {
            Ok(metadata) if metadata.file_type().is_dir() => collect_resources(
                &name,
                resource_root,
                &resource_directory,
                "",
                0,
                &mut resource_entries,
                &mut resources,
            )?,
            Ok(_) => {
                return Err(input_error(
                    "skill resource directories must be real directories",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }

    let manifest = MasterImportInput {
        schema_version: 1,
        pack_id,
        version,
        source_url,
        upstream_revision,
        source_path: format!("skills/{name}/SKILL.md"),
        license_identifier,
        license_text_sha256,
        skills: vec![MasterImportSkill {
            id: name.clone(),
            title: title_from_name(&name),
            description,
            content_markdown,
        }],
        resources,
    };
    crate::storage::validate_master_import_input(&manifest)?;
    Ok(manifest)
}

pub fn manifests_from_directory(
    directory: &Path,
    pack_id_prefix: &str,
    version: &str,
    source_url: &str,
    upstream_revision: &str,
    license_identifier: &str,
    license_text_sha256: Option<&str>,
) -> Result<Vec<MasterImportInput>, LkeError> {
    let root = fs::symlink_metadata(directory)?;
    if !root.file_type().is_dir() {
        return Err(input_error(
            "batch source must be a real directory, not a symlink",
        ));
    }

    let mut skill_directories = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if !file_type.is_dir() {
            return Err(input_error(
                "batch source may contain only direct skill directories",
            ));
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| input_error("skill directory names must be UTF-8"))?;
        skill_directories.push((name, entry.path()));
        if skill_directories.len() > 20 {
            return Err(input_error(
                "a batch may contain at most 20 skill directories",
            ));
        }
    }
    skill_directories.sort_by(|left, right| left.0.cmp(&right.0));
    if skill_directories.is_empty() {
        return Err(input_error("batch source contains no skill directories"));
    }

    let mut manifests = Vec::with_capacity(skill_directories.len());
    for (name, path) in skill_directories {
        validate_name(&name)?;
        let pack_id = format!("{pack_id_prefix}-{name}");
        let manifest = manifest_from_directory(
            &path,
            pack_id,
            version.to_string(),
            source_url.to_string(),
            upstream_revision.to_string(),
            license_identifier.to_string(),
            license_text_sha256.map(str::to_string),
        )?;
        manifests.push(manifest);
    }
    Ok(manifests)
}

struct BatchFolderAudit {
    manifests: Vec<MasterImportInput>,
    report: serde_json::Value,
}

pub fn inspect_batch_directory(
    directory: &Path,
    pack_id_prefix: &str,
    version: &str,
    source_url: &str,
    upstream_revision: &str,
    license_identifier: &str,
    license_text_sha256: Option<&str>,
) -> Result<serde_json::Value, LkeError> {
    Ok(inspect_batch_directory_internal(
        directory,
        pack_id_prefix,
        version,
        source_url,
        upstream_revision,
        license_identifier,
        license_text_sha256,
    )?
    .report)
}

pub fn manifests_from_directory_best_effort(
    directory: &Path,
    pack_id_prefix: &str,
    version: &str,
    source_url: &str,
    upstream_revision: &str,
    license_identifier: &str,
    license_text_sha256: Option<&str>,
) -> Result<(Vec<MasterImportInput>, serde_json::Value), LkeError> {
    let audit = inspect_batch_directory_internal(
        directory,
        pack_id_prefix,
        version,
        source_url,
        upstream_revision,
        license_identifier,
        license_text_sha256,
    )?;
    Ok((audit.manifests, audit.report))
}

fn inspect_batch_directory_internal(
    directory: &Path,
    pack_id_prefix: &str,
    version: &str,
    source_url: &str,
    upstream_revision: &str,
    license_identifier: &str,
    license_text_sha256: Option<&str>,
) -> Result<BatchFolderAudit, LkeError> {
    let root = fs::symlink_metadata(directory)?;
    if !root.file_type().is_dir() {
        return Err(input_error(
            "batch source must be a real directory, not a symlink",
        ));
    }

    let mut skill_directories = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            return Err(input_error(
                "batch source may contain only direct skill directories",
            ));
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| input_error("skill directory names must be UTF-8"))?;
        skill_directories.push((name, entry.path()));
        if skill_directories.len() > 20 {
            return Err(input_error(
                "a batch may contain at most 20 skill directories",
            ));
        }
    }
    skill_directories.sort_by(|left, right| left.0.cmp(&right.0));
    if skill_directories.is_empty() {
        return Err(input_error("batch source contains no skill directories"));
    }

    let mut rows = Vec::with_capacity(skill_directories.len());
    let mut manifests = Vec::with_capacity(skill_directories.len());
    let mut valid_count = 0usize;
    for (directory_name, path) in skill_directories {
        let result = validate_name(&directory_name).and_then(|()| {
            manifest_from_directory(
                &path,
                format!("{pack_id_prefix}-{directory_name}"),
                version.to_string(),
                source_url.to_string(),
                upstream_revision.to_string(),
                license_identifier.to_string(),
                license_text_sha256.map(str::to_string),
            )
        });

        match result {
            Ok(manifest) => {
                let skill = manifest
                    .skills
                    .first()
                    .ok_or_else(|| LkeError::Integrity("generated manifest has no skill".into()))?;
                let resources: Vec<serde_json::Value> = manifest
                    .resources
                    .iter()
                    .map(|resource| {
                        serde_json::json!({
                            "path": resource.path,
                            "media_type": resource.media_type,
                            "bytes": resource.content_text.len()
                        })
                    })
                    .collect();
                let resource_bytes = manifest
                    .resources
                    .iter()
                    .map(|resource| resource.content_text.len())
                    .sum::<usize>();
                valid_count += 1;
                rows.push(serde_json::json!({
                    "directory": directory_name,
                    "valid": true,
                    "pack_id": manifest.pack_id,
                    "skill_id": skill.id,
                    "title": skill.title,
                    "description_bytes": skill.description.len(),
                    "instruction_bytes": skill.content_markdown.len(),
                    "resource_count": manifest.resources.len(),
                    "resource_bytes": resource_bytes,
                    "estimated_manifest_text_bytes": skill.content_markdown.len().saturating_add(resource_bytes),
                    "resources": resources
                }));
                manifests.push(manifest);
            }
            Err(error) => rows.push(serde_json::json!({
                "directory": directory_name,
                "valid": false,
                "error": error.to_string()
            })),
        }
    }

    let report = serde_json::json!({
        "schema_version": 1,
        "mode": "read_only_agent_skills_folder_preflight",
        "pack_id_prefix": pack_id_prefix,
        "version": version,
        "upstream_revision": upstream_revision,
        "license_identifier": license_identifier,
        "skill_count": rows.len(),
        "valid_count": valid_count,
        "invalid_count": rows.len().saturating_sub(valid_count),
        "manifest_files_written": false,
        "content_persisted_to_lke": false,
        "skill_text_included": false,
        "skills": rows
    });
    Ok(BatchFolderAudit { manifests, report })
}

fn input_error(message: &str) -> LkeError {
    LkeError::Input(message.into())
}

fn split_frontmatter(text: &str) -> Result<(&str, &str), LkeError> {
    let after_open = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
        .ok_or_else(|| input_error("SKILL.md must start with YAML frontmatter"))?;
    let mut consumed = 0usize;
    for line in after_open.split_inclusive('\n') {
        let line_text = line.trim_end_matches(|character| character == '\r' || character == '\n');
        if line_text == "---" {
            let body_start = consumed + line.len();
            return Ok((&after_open[..consumed], &after_open[body_start..]));
        }
        consumed += line.len();
    }
    Err(input_error(
        "SKILL.md frontmatter closing delimiter is missing",
    ))
}

fn parse_frontmatter(text: &str) -> Result<Frontmatter, LkeError> {
    let lines: Vec<&str> = text.lines().collect();
    let mut result = Frontmatter::default();
    let mut seen = BTreeSet::new();
    let mut metadata_mode = false;
    let mut index = 0usize;
    while index < lines.len() {
        let raw_line = lines[index];
        index += 1;
        if raw_line.contains('\t') {
            return Err(input_error(
                "tabs are not supported in Agent Skills frontmatter",
            ));
        }
        let line = raw_line.trim_end();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if line.starts_with("  ") {
            if !metadata_mode || line.starts_with("   ") {
                return Err(input_error(
                    "only a simple two-space metadata mapping is supported",
                ));
            }
            let entry = &line[2..];
            let (key, value) = entry
                .split_once(':')
                .ok_or_else(|| input_error("invalid metadata mapping"))?;
            let key = key.trim();
            if !valid_metadata_key(key) || result.metadata.contains_key(key) {
                return Err(input_error("metadata keys must be unique simple strings"));
            }
            result
                .metadata
                .insert(key.to_string(), parse_scalar(value)?);
            continue;
        }
        metadata_mode = false;
        let (key, value) = line
            .split_once(':')
            .ok_or_else(|| input_error("invalid Agent Skills frontmatter field"))?;
        let key = key.trim();
        let raw_value = value.trim_start();
        if !seen.insert(key.to_string()) {
            return Err(input_error("duplicate Agent Skills frontmatter field"));
        }
        if key == "metadata" {
            if !raw_value.is_empty() {
                return Err(input_error(
                    "metadata must use a simple indented key-value mapping",
                ));
            }
            metadata_mode = true;
            continue;
        }
        let parsed = if matches!(raw_value.trim_start().chars().next(), Some('|' | '>')) {
            parse_yaml_block_scalar(&lines, &mut index, raw_value)?
        } else {
            parse_scalar(raw_value)?
        };
        match key {
            "name" => result.name = Some(parsed),
            "description" => result.description = Some(parsed),
            "license" => result.license = Some(parsed),
            "compatibility" => result.compatibility = Some(parsed),
            "allowed-tools" => result.allowed_tools = Some(parsed),
            _ => return Err(input_error("unsupported Agent Skills frontmatter field")),
        }
    }
    Ok(result)
}

fn parse_yaml_block_scalar(
    lines: &[&str],
    index: &mut usize,
    raw_indicator: &str,
) -> Result<String, LkeError> {
    let indicator = strip_yaml_comment(raw_indicator).trim();
    let mut modifiers = indicator.chars();
    let style = modifiers
        .next()
        .ok_or_else(|| input_error("empty YAML block scalar indicator"))?;
    if style != '|' && style != '>' {
        return Err(input_error("unsupported YAML block scalar style"));
    }
    let mut chomp = None;
    let mut explicit_indent = None;
    for modifier in modifiers {
        match modifier {
            '+' | '-' if chomp.is_none() => chomp = Some(modifier),
            '1'..='9' if explicit_indent.is_none() => {
                explicit_indent = Some(modifier.to_digit(10).unwrap_or(0) as usize)
            }
            _ => return Err(input_error("invalid YAML block scalar modifier")),
        }
    }

    let mut base_indent = explicit_indent.unwrap_or(0);
    let mut indent_known = explicit_indent.is_some();
    let mut block_lines = Vec::new();
    while *index < lines.len() {
        let line = lines[*index];
        if line.contains('\t') {
            return Err(input_error("tabs are not supported in YAML block scalars"));
        }
        if line.trim().is_empty() {
            block_lines.push(String::new());
            *index += 1;
            continue;
        }
        let indentation = line.bytes().take_while(|byte| *byte == b' ').count();
        if !indent_known {
            if indentation == 0 {
                break;
            }
            base_indent = indentation;
            indent_known = true;
        }
        if indentation < base_indent {
            break;
        }
        block_lines.push(line[base_indent..].to_string());
        *index += 1;
    }

    let folded = style == '>';
    let mut output = String::new();
    let mut previous_line: Option<&str> = None;
    for current in &block_lines {
        if let Some(previous) = previous_line {
            if !folded {
                output.push('\n');
            } else if current.is_empty() {
                output.push('\n');
            } else if previous.is_empty() {
                // A blank line already contributed the paragraph break.
            } else if previous.starts_with(' ') || current.starts_with(' ') {
                output.push('\n');
            } else {
                output.push(' ');
            }
        }
        output.push_str(current);
        previous_line = Some(current.as_str());
    }

    match chomp {
        Some('-') => {
            while output.ends_with('\n') {
                output.pop();
            }
        }
        Some('+') => {
            if !block_lines.is_empty() {
                output.push('\n');
            }
        }
        None => {
            while output.ends_with('\n') {
                output.pop();
            }
            if !block_lines.is_empty() {
                output.push('\n');
            }
        }
        Some(_) => return Err(input_error("invalid YAML block scalar chomp modifier")),
    }
    Ok(output)
}

fn strip_yaml_comment(value: &str) -> &str {
    let bytes = value.as_bytes();
    let mut quote = 0u8;
    let mut index = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        if quote == b'"' && byte == b'\\' {
            index = (index + 2).min(bytes.len());
            continue;
        }
        if quote == b'\'' && byte == b'\'' && bytes.get(index + 1) == Some(&b'\'') {
            index += 2;
            continue;
        }
        if quote != 0 && byte == quote {
            quote = 0;
            index += 1;
            continue;
        }
        if quote == 0 && (byte == b'"' || byte == b'\'') {
            quote = byte;
            index += 1;
            continue;
        }
        if quote == 0 && byte == b'#' && (index == 0 || bytes[index - 1].is_ascii_whitespace()) {
            return &value[..index];
        }
        index += 1;
    }
    value
}

fn parse_scalar(raw: &str) -> Result<String, LkeError> {
    let value = strip_yaml_comment(raw).trim();
    if value.is_empty() {
        return Err(input_error(
            "Agent Skills frontmatter values cannot be empty",
        ));
    }
    if value.starts_with('"') {
        if !value.ends_with('"') || value.len() < 2 {
            return Err(input_error("invalid quoted YAML scalar"));
        }
        let inner = &value[1..value.len() - 1];
        let mut chars = inner.chars().peekable();
        let mut output = String::new();
        while let Some(character) = chars.next() {
            if character == '"' {
                return Err(input_error("unescaped quote in YAML scalar"));
            }
            if character != '\\' {
                output.push(character);
                continue;
            }
            let escaped = chars
                .next()
                .ok_or_else(|| input_error("incomplete YAML escape"))?;
            match escaped {
                '"' => output.push('"'),
                '\\' => output.push('\\'),
                '/' => output.push('/'),
                'n' => output.push('\n'),
                'r' => output.push('\r'),
                't' => output.push('\t'),
                'u' | 'U' => {
                    let digits = if escaped == 'u' { 4 } else { 8 };
                    let mut hex = String::with_capacity(digits);
                    for _ in 0..digits {
                        hex.push(
                            chars
                                .next()
                                .ok_or_else(|| input_error("incomplete Unicode YAML escape"))?,
                        );
                    }
                    let code = u32::from_str_radix(&hex, 16)
                        .map_err(|_| input_error("invalid Unicode YAML escape"))?;
                    output.push(
                        char::from_u32(code)
                            .ok_or_else(|| input_error("invalid Unicode YAML code point"))?,
                    );
                }
                _ => return Err(input_error("unsupported YAML escape sequence")),
            }
        }
        return Ok(output);
    }
    if value.starts_with('\'') {
        if !value.ends_with('\'') || value.len() < 2 {
            return Err(input_error("invalid single-quoted YAML scalar"));
        }
        let inner = &value[1..value.len() - 1];
        let mut chars = inner.chars().peekable();
        let mut output = String::new();
        while let Some(character) = chars.next() {
            if character != '\'' {
                output.push(character);
                continue;
            }
            if chars.peek() != Some(&'\'') {
                return Err(input_error(
                    "single quotes inside YAML scalars must be doubled",
                ));
            }
            chars.next();
            output.push('\'');
        }
        return Ok(output);
    }
    let plain = value
        .split_once(" #")
        .map_or(value, |(prefix, _)| prefix)
        .trim_end();
    if plain.is_empty()
        || matches!(
            plain.chars().next(),
            Some('|' | '>' | '[' | ']' | '{' | '}' | '&' | '*' | '!' | '@' | '`')
        )
    {
        return Err(input_error("unsupported plain YAML scalar form"));
    }
    Ok(plain.to_string())
}

fn validate_name(name: &str) -> Result<(), LkeError> {
    let bytes = name.as_bytes();
    if !(1..=64).contains(&bytes.len())
        || bytes
            .iter()
            .any(|byte| !byte.is_ascii_lowercase() && !byte.is_ascii_digit() && *byte != b'-')
        || bytes.first() == Some(&b'-')
        || bytes.last() == Some(&b'-')
        || name.contains("--")
    {
        return Err(input_error(
            "Agent Skills name must be 1–64 lowercase letters, digits, and single hyphens",
        ));
    }
    Ok(())
}

fn valid_metadata_key(key: &str) -> bool {
    (1..=128).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn title_from_name(name: &str) -> String {
    name.split('-')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn single_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn read_bounded(path: &Path, max: usize) -> Result<Vec<u8>, LkeError> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take((max + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(input_error("skill file exceeds its size limit"));
    }
    Ok(bytes)
}

fn validate_directory_entries(directory: &Path) -> Result<(), LkeError> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .to_str()
            .ok_or_else(|| input_error("skill directory entries must be UTF-8"))?
            .to_string();
        let metadata = fs::symlink_metadata(entry.path())?;
        if metadata.file_type().is_symlink() {
            return Err(input_error("skill directory symlinks are not accepted"));
        }
        match name.as_str() {
            "SKILL.md" if metadata.file_type().is_file() => {}
            "resources" | "references" | "assets" if metadata.file_type().is_dir() => {}
            _ => {
                return Err(input_error(
                    "this converter accepts SKILL.md and text-only resources/, references/, or assets/ directories",
                ));
            }
        }
    }
    Ok(())
}

fn collect_resources(
    skill_id: &str,
    resource_root: &str,
    directory: &Path,
    relative: &str,
    depth: usize,
    entry_count: &mut usize,
    output: &mut Vec<MasterImportResource>,
) -> Result<(), LkeError> {
    if depth > 8 {
        return Err(input_error(
            "resources directory nesting exceeds eight levels",
        ));
    }
    let mut entries = Vec::new();
    for entry in fs::read_dir(directory)? {
        if *entry_count >= MAX_RESOURCE_ENTRIES {
            return Err(input_error("skill resource tree exceeds 200 entries"));
        }
        *entry_count += 1;
        entries.push(entry?);
    }
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let component = entry
            .file_name()
            .to_str()
            .ok_or_else(|| input_error("resource path must be UTF-8"))?
            .to_string();
        if !valid_resource_component(&component) {
            return Err(input_error("resource path contains an unsafe component"));
        }
        let relative_path = if relative.is_empty() {
            component
        } else {
            format!("{relative}/{component}")
        };
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            return Err(input_error("resource symlinks are not accepted"));
        }
        if metadata.file_type().is_dir() {
            collect_resources(
                skill_id,
                resource_root,
                &path,
                &relative_path,
                depth + 1,
                entry_count,
                output,
            )?;
            continue;
        }
        if !metadata.file_type().is_file() {
            return Err(input_error("resources may contain regular text files only"));
        }
        if output.len() >= MAX_RESOURCES {
            return Err(input_error("skill directory exceeds 100 text resources"));
        }
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let media_type = match extension.as_str() {
            "md" => "text/markdown",
            "txt" => "text/plain",
            "json" => "application/json",
            "csv" => "text/csv",
            "yaml" | "yml" | "toml" => "text/plain",
            _ => {
                return Err(input_error(
                    "only Markdown, TXT, JSON, and CSV resource files are supported",
                ));
            }
        };
        let resource_path = format!("{resource_root}/{relative_path}");
        if resource_path.len() > 256 {
            return Err(input_error("resource path exceeds 256 bytes"));
        }
        let bytes = read_bounded(&path, MAX_RESOURCE_BYTES)?;
        let content_text = String::from_utf8(bytes)
            .map_err(|_| input_error("resource files must contain UTF-8 text"))?;
        if content_text.trim().is_empty() {
            return Err(input_error("resource files cannot be empty"));
        }
        let resource_id = format!("resource-{:03}", output.len() + 1);
        output.push(MasterImportResource {
            skill_id: skill_id.to_string(),
            resource_id,
            path: resource_path,
            media_type: media_type.to_string(),
            content_text,
        });
    }
    Ok(())
}

fn valid_resource_component(component: &str) -> bool {
    !component.is_empty()
        && component != "."
        && component != ".."
        && !component.ends_with('.')
        && !component.starts_with(' ')
        && !component.ends_with(' ')
        && component
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}
