use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::{self, Display, Formatter};

const CATALOG_JSON: &str = include_str!("../seeds/catalog.json");
const CORE_JSON: &str = include_str!("../seeds/core-v1.json");
const SOURCES_JSON: &str = include_str!("../seeds/sources.json");
const MAX_SKILL_BYTES: usize = 128 * 1024;

#[derive(Debug)]
pub enum SeedError {
    Invalid(String),
    Json(serde_json::Error),
}

impl Display for SeedError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) => write!(f, "invalid seed manifest: {message}"),
            Self::Json(error) => write!(f, "cannot parse seed manifest: {error}"),
        }
    }
}

impl Error for SeedError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Invalid(_) => None,
            Self::Json(error) => Some(error),
        }
    }
}

impl From<serde_json::Error> for SeedError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    schema_version: u32,
    description: String,
    counts: Vec<DomainCount>,
    entries: Vec<CatalogEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DomainCount {
    category: String,
    domain: String,
    target: usize,
    actual: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogEntry {
    id: String,
    category: String,
    domain: String,
    title: String,
    priority: String,
    source_candidates: Vec<String>,
    status: String,
    version: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillPack {
    schema_version: u32,
    pack_id: String,
    version: String,
    origin: String,
    review_state: String,
    execution: String,
    skills: Vec<Skill>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Skill {
    id: String,
    title: String,
    description: String,
    version: String,
    origin: String,
    trust: String,
    status: String,
    protected: bool,
    triggers: Vec<String>,
    steps: Vec<String>,
    anti_patterns: Vec<String>,
    verification: Vec<String>,
    related: Vec<String>,
    requires: Vec<String>,
    source: SkillSource,
    execution: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SkillSource {
    kind: String,
    path: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceRegistry {
    schema_version: u32,
    review_date: String,
    sources: Vec<SourceRecord>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceRecord {
    id: String,
    url: Option<String>,
    kind: String,
    verification: String,
    focus: String,
    revision: Option<String>,
    license: Option<String>,
    import_state: String,
    notes: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SeedReport {
    pub catalog_topics: usize,
    pub starter_skills: usize,
    pub sources: usize,
    pub manifest_sha256: String,
}

pub fn validate_embedded() -> Result<SeedReport, SeedError> {
    let catalog: Catalog = serde_json::from_str(CATALOG_JSON)?;
    let core: SkillPack = serde_json::from_str(CORE_JSON)?;
    let sources: SourceRegistry = serde_json::from_str(SOURCES_JSON)?;
    validate(&catalog, &core, &sources)?;
    Ok(SeedReport {
        catalog_topics: catalog.entries.len(),
        starter_skills: core.skills.len(),
        sources: sources.sources.len(),
        manifest_sha256: canonical_bundle_hash(&[
            ("catalog.json", CATALOG_JSON),
            ("core-v1.json", CORE_JSON),
            ("sources.json", SOURCES_JSON),
        ])?,
    })
}

pub fn embedded_values() -> Result<(Value, Value, Value), SeedError> {
    validate_embedded()?;
    Ok((
        serde_json::from_str(CATALOG_JSON)?,
        serde_json::from_str(CORE_JSON)?,
        serde_json::from_str(SOURCES_JSON)?,
    ))
}

fn validate(
    catalog: &Catalog,
    core: &SkillPack,
    sources: &SourceRegistry,
) -> Result<(), SeedError> {
    ensure(
        catalog.schema_version == 1,
        "catalog schema_version must be 1",
    )?;
    ensure(
        !catalog.description.trim().is_empty(),
        "catalog description must not be empty",
    )?;
    ensure(
        core.schema_version == 1,
        "core pack schema_version must be 1",
    )?;
    ensure(
        sources.schema_version == 1,
        "source registry schema_version must be 1",
    )?;
    ensure(
        !sources.review_date.trim().is_empty(),
        "source registry review_date must not be empty",
    )?;
    ensure(
        catalog.entries.len() == 305,
        "catalog must contain exactly 305 planned topics",
    )?;
    ensure(
        core.skills.len() == 15,
        "starter pack must contain exactly 15 candidates",
    )?;
    ensure(!core.pack_id.trim().is_empty(), "pack_id must not be empty")?;
    ensure(
        !core.version.trim().is_empty(),
        "pack version must not be empty",
    )?;
    ensure(
        core.origin == "original",
        "starter pack origin must be original",
    )?;
    ensure(
        core.review_state == "review_required",
        "starter pack must require owner review",
    )?;
    ensure(
        core.execution == "text_only",
        "starter pack must be text-only",
    )?;

    let expected_domains = BTreeMap::from([
        ("A", "ui-ux"),
        ("B", "architecture"),
        ("C", "workflow"),
        ("D", "language"),
        ("E", "database"),
        ("F", "security"),
        ("G", "testing"),
        ("H", "devops"),
        ("I", "ai"),
        ("J", "product"),
    ]);
    let mut domain_counts = BTreeMap::<&str, usize>::new();
    let mut catalog_ids = BTreeSet::new();
    let source_ids = unique_ids(
        sources.sources.iter().map(|source| source.id.as_str()),
        "source",
    )?;

    ensure(
        sources.sources.len() == 15,
        "source registry must contain 15 records",
    )?;
    for source in &sources.sources {
        ensure(!source.id.trim().is_empty(), "source id must not be empty")?;
        ensure(
            !source.kind.trim().is_empty(),
            "source kind must not be empty",
        )?;
        ensure(
            !source.verification.trim().is_empty(),
            "source verification must not be empty",
        )?;
        ensure(
            !source.focus.trim().is_empty(),
            "source focus must not be empty",
        )?;
        ensure(
            !source.import_state.trim().is_empty(),
            "source import_state must not be empty",
        )?;
        ensure(
            !source.notes.trim().is_empty(),
            "source notes must not be empty",
        )?;
        if source.kind == "local" {
            ensure(source.url.is_none(), "local source must not have a URL")?;
        } else {
            ensure(
                source
                    .url
                    .as_deref()
                    .is_some_and(|url| url.starts_with("https://")),
                "non-local source must have an HTTPS URL",
            )?;
        }
        if source.import_state == "candidate_unapproved" {
            ensure(
                source.revision.is_none(),
                "unapproved source must not pin a revision",
            )?;
            ensure(
                source.license.is_none(),
                "unapproved source must not claim a reviewed license",
            )?;
        }
    }

    for entry in &catalog.entries {
        ensure(
            valid_key(&entry.id),
            &format!("invalid catalog ID `{}`", entry.id),
        )?;
        ensure(
            catalog_ids.insert(entry.id.as_str()),
            &format!("duplicate catalog ID `{}`", entry.id),
        )?;
        ensure(
            expected_domains.get(entry.category.as_str()) == Some(&entry.domain.as_str()),
            &format!("category/domain mismatch for `{}`", entry.id),
        )?;
        ensure(
            !entry.title.trim().is_empty(),
            &format!("empty title for `{}`", entry.id),
        )?;
        ensure(
            matches!(entry.priority.as_str(), "P0" | "P1" | "P2"),
            &format!("invalid priority for `{}`", entry.id),
        )?;
        ensure(
            matches!(entry.status.as_str(), "planned" | "bundled_candidate"),
            &format!("invalid catalog status for `{}`", entry.id),
        )?;
        ensure(
            entry.version.is_none(),
            &format!(
                "planned catalog entry `{}` unexpectedly has a version",
                entry.id
            ),
        )?;
        for candidate in &entry.source_candidates {
            ensure(
                source_ids.contains(candidate.as_str()),
                &format!("unknown source `{candidate}` referenced by `{}`", entry.id),
            )?;
        }
        *domain_counts.entry(entry.category.as_str()).or_default() += 1;
    }
    ensure(
        catalog.counts.len() == expected_domains.len(),
        "catalog must declare exactly ten domains",
    )?;
    let count_categories = unique_ids(
        catalog.counts.iter().map(|row| row.category.as_str()),
        "domain count",
    )?;
    ensure(
        count_categories.len() == expected_domains.len(),
        "duplicate domain count category",
    )?;
    for (category, domain) in &expected_domains {
        let row = catalog
            .counts
            .iter()
            .find(|row| row.category == *category)
            .ok_or_else(|| {
                SeedError::Invalid(format!("missing count for category `{category}`"))
            })?;
        let observed = domain_counts.get(category).copied().unwrap_or_default();
        ensure(
            row.domain == *domain,
            &format!("wrong domain for category `{category}`"),
        )?;
        ensure(
            row.actual == observed && row.target == observed,
            &format!(
                "count mismatch for category `{category}`: observed {observed}, declared actual {}, target {}",
                row.actual, row.target
            ),
        )?;
    }

    let skill_ids = unique_ids(core.skills.iter().map(|skill| skill.id.as_str()), "skill")?;
    for skill in &core.skills {
        ensure(
            valid_key(&skill.id),
            &format!("invalid skill ID `{}`", skill.id),
        )?;
        ensure(
            catalog_ids.contains(skill.id.as_str()),
            &format!("starter skill `{}` missing from catalog", skill.id),
        )?;
        ensure(
            !skill.title.trim().is_empty(),
            &format!("empty title for `{}`", skill.id),
        )?;
        ensure(
            !skill.description.trim().is_empty(),
            &format!("empty description for `{}`", skill.id),
        )?;
        ensure(
            skill.origin == "original",
            &format!("non-original starter `{}`", skill.id),
        )?;
        ensure(
            skill.trust == "review_required",
            &format!("starter `{}` must require review", skill.id),
        )?;
        ensure(
            skill.status == "bundled_candidate",
            &format!("unexpected activation state for `{}`", skill.id),
        )?;
        ensure(
            skill.protected,
            &format!(
                "starter `{}` must be protected from automatic pruning",
                skill.id
            ),
        )?;
        ensure(
            skill.execution == "text_only",
            &format!("starter `{}` is not text-only", skill.id),
        )?;
        ensure(
            skill.source.kind == "local_authored",
            &format!("starter `{}` is not locally authored", skill.id),
        )?;
        ensure(
            skill.source.path == "seeds/core-v1.json",
            &format!("unexpected source path for `{}`", skill.id),
        )?;
        ensure(
            !skill.version.trim().is_empty(),
            &format!("missing version for `{}`", skill.id),
        )?;
        for (label, values) in [
            ("triggers", &skill.triggers),
            ("steps", &skill.steps),
            ("anti_patterns", &skill.anti_patterns),
            ("verification", &skill.verification),
        ] {
            ensure(
                !values.is_empty(),
                &format!("`{}` has no {label}", skill.id),
            )?;
            ensure(
                values.iter().all(|value| !value.trim().is_empty()),
                &format!("`{}` has empty {label} entry", skill.id),
            )?;
        }
        for related in skill.related.iter().chain(skill.requires.iter()) {
            ensure(
                catalog_ids.contains(related.as_str()),
                &format!(
                    "`{}` references unknown catalog topic `{related}`",
                    skill.id
                ),
            )?;
        }
        let serialized_size = serde_json::to_vec(skill)?.len();
        ensure(
            serialized_size <= MAX_SKILL_BYTES,
            &format!("`{}` exceeds the 128 KiB skill limit", skill.id),
        )?;
    }
    ensure(
        skill_ids.is_subset(&catalog_ids),
        "starter skill keys are not a subset of catalog IDs",
    )?;
    Ok(())
}

fn unique_ids<'a>(
    ids: impl Iterator<Item = &'a str>,
    kind: &str,
) -> Result<BTreeSet<&'a str>, SeedError> {
    let mut unique = BTreeSet::new();
    for id in ids {
        ensure(!id.trim().is_empty(), &format!("empty {kind} ID"))?;
        ensure(unique.insert(id), &format!("duplicate {kind} ID `{id}`"))?;
    }
    Ok(unique)
}

fn valid_key(value: &str) -> bool {
    let mut parts = value.split('.');
    let Some(domain) = parts.next() else {
        return false;
    };
    let Some(topic) = parts.next() else {
        return false;
    };
    parts.next().is_none()
        && [domain, topic].iter().all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
                && part.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                && part
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && !part.contains("--")
        })
}

fn canonical_bundle_hash(manifests: &[(&str, &str)]) -> Result<String, SeedError> {
    let mut hasher = Sha256::new();
    for (name, raw) in manifests {
        let value: Value = serde_json::from_str(raw)?;
        let canonical = serde_json::to_vec(&value)?;
        hasher.update(name.as_bytes());
        hasher.update([0]);
        hasher.update((canonical.len() as u64).to_be_bytes());
        hasher.update(canonical);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn ensure(condition: bool, message: &str) -> Result<(), SeedError> {
    if condition {
        Ok(())
    } else {
        Err(SeedError::Invalid(message.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifests() -> (Catalog, SkillPack, SourceRegistry) {
        (
            serde_json::from_str(CATALOG_JSON).expect("bundled catalog parses"),
            serde_json::from_str(CORE_JSON).expect("bundled starter parses"),
            serde_json::from_str(SOURCES_JSON).expect("bundled sources parse"),
        )
    }

    #[test]
    fn bundled_manifests_validate_and_have_expected_counts() {
        let report = validate_embedded().expect("bundled seed is valid");
        assert_eq!(report.catalog_topics, 305);
        assert_eq!(report.starter_skills, 15);
        assert_eq!(report.sources, 15);
        assert_eq!(report.manifest_sha256.len(), 64);
        assert_eq!(report, validate_embedded().expect("hash is deterministic"));
    }

    #[test]
    fn duplicate_catalog_key_is_rejected() {
        let (mut catalog, core, sources) = manifests();
        catalog.entries[1].id = catalog.entries[0].id.clone();
        let error = validate(&catalog, &core, &sources).expect_err("duplicate must fail");
        assert!(error.to_string().contains("duplicate catalog ID"));
    }

    #[test]
    fn unknown_skill_relation_is_rejected() {
        let (catalog, mut core, sources) = manifests();
        core.skills[0].related.push("unknown.topic".to_owned());
        let error = validate(&catalog, &core, &sources).expect_err("dangling ref must fail");
        assert!(error.to_string().contains("unknown catalog topic"));
    }

    #[test]
    fn unreviewed_skill_cannot_be_marked_active() {
        let (catalog, mut core, sources) = manifests();
        core.skills[0].status = "active".to_owned();
        let error = validate(&catalog, &core, &sources).expect_err("unreviewed skill must fail");
        assert!(error.to_string().contains("unexpected activation state"));
    }

    #[test]
    fn changed_domain_count_is_rejected() {
        let (mut catalog, core, sources) = manifests();
        catalog.counts[0].actual += 1;
        let error = validate(&catalog, &core, &sources).expect_err("wrong count must fail");
        assert!(error.to_string().contains("count mismatch"));
    }

    #[test]
    fn canonical_hash_ignores_json_object_key_order() {
        let left = canonical_bundle_hash(&[("sample", r#"{"b":2,"a":1}"#)]).expect("valid JSON");
        let right = canonical_bundle_hash(&[("sample", r#"{"a":1,"b":2}"#)]).expect("valid JSON");
        assert_eq!(left, right);
    }
}
