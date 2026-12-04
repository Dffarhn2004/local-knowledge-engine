use super::chat_history::MAX_CHAT_THREADS;
use super::db::{LATEST_SCHEMA_VERSION, MIGRATION_1, audit, migrate, now, open, sha};
use super::*;
use crate::error::LkeError;
use crate::paths::DataPaths;
use rusqlite::{Connection, TransactionBehavior};
use std::path::{Path, PathBuf};
use uuid::Uuid;

fn fixture(label: &str) -> DataPaths {
    let root = std::env::temp_dir().join(format!(
        "lke-{label}-{}-{}",
        std::process::id(),
        now().unwrap_or(0)
    ));
    DataPaths::from_root(root)
}

fn write_input(scope: &str, key: &str, title: &str, content: &str, idempotency_key: &str) -> Write {
    Write {
        scope: scope.into(),
        key: key.into(),
        kind: "fact".into(),
        title: title.into(),
        content: content.into(),
        source_ref: "src/config.rs:10".into(),
        expected_revision: None,
        idempotency_key: idempotency_key.into(),
    }
}

#[test]
fn retries_are_idempotent_and_updates_use_compare_and_swap() {
    let p = fixture("cas");
    init(&p).expect("init");
    let input = write_input(
        "personal",
        "service.name",
        "Service",
        "API name is LKE",
        "cas-1",
    );
    let first = write(&p, input).expect("first write");
    let replay = write(
        &p,
        write_input(
            "personal",
            "service.name",
            "Service",
            "API name is LKE",
            "cas-1",
        ),
    )
    .expect("idempotent replay");
    assert_eq!(first.id, replay.id);
    assert_eq!(first.revision, replay.revision);

    let collision = write(
        &p,
        write_input("personal", "service.name", "Service", "different", "cas-1"),
    );
    assert!(matches!(collision, Err(LkeError::Conflict(_))));

    let mut update = write_input(
        "personal",
        "service.name",
        "Service",
        "API name is Local Knowledge Engine",
        "cas-2",
    );
    update.expected_revision = Some(first.revision);
    let second = write(&p, update).expect("revision update");
    assert_eq!(second.revision, first.revision + 1);

    let mut stale = write_input(
        "personal",
        "service.name",
        "Service",
        "stale writer",
        "cas-3",
    );
    stale.expected_revision = Some(first.revision);
    assert!(matches!(write(&p, stale), Err(LkeError::Conflict(_))));
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn edges_are_scoped_deduplicated_and_allow_only_documented_self_links() {
    let p = fixture("edges");
    init(&p).expect("init");
    let a = write(
        &p,
        write_input("personal", "node.a", "A", "First node", "edge-1"),
    )
    .expect("node A");
    let b = write(
        &p,
        write_input("personal", "node.b", "B", "Second node", "edge-2"),
    )
    .expect("node B");
    let edge = relate(&p, "personal", &a.id, &b.id, "depends_on", "src/lib.rs:1").expect("edge");
    assert_eq!(
        relate(&p, "personal", &a.id, &b.id, "depends_on", "src/lib.rs:1")
            .expect("idempotent edge"),
        edge
    );
    assert!(relate(&p, "personal", &a.id, &b.id, "contains", "src/lib.rs:1").is_ok());
    assert!(matches!(
        relate(&p, "personal", &a.id, &a.id, "depends_on", "src/lib.rs:1"),
        Err(LkeError::Input(_))
    ));
    let self_edge = relate(&p, "personal", &a.id, &a.id, "relates_to", "src/lib.rs:2")
        .expect("documented self edge");
    assert_ne!(self_edge, edge);
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn project_worktree_alias_is_idempotent_and_cannot_cross_projects() {
    let p = fixture("aliases");
    init(&p).expect("init");
    let dirs = p.root.join("fixture-projects");
    let first_root = dirs.join("first");
    let worktree = dirs.join("first-worktree");
    let second_root = dirs.join("second");
    std::fs::create_dir_all(&first_root).expect("first root");
    std::fs::create_dir_all(&worktree).expect("worktree");
    std::fs::create_dir_all(&second_root).expect("second root");
    let first =
        project(&p, first_root.to_str().expect("utf-8"), Some("first")).expect("register first");
    let second =
        project(&p, second_root.to_str().expect("utf-8"), Some("second")).expect("register second");
    project_alias(&p, &first.id, worktree.to_str().expect("utf-8")).expect("link alias");
    project_alias(&p, &first.id, worktree.to_str().expect("utf-8")).expect("repeat alias");
    let c = open(&p.database()).expect("open");
    let count: i64 = c
        .query_row(
            "SELECT count(*) FROM project_aliases WHERE scope_id=?1",
            [&first.scope],
            |r| r.get(0),
        )
        .expect("alias count");
    assert_eq!(count, 2);
    assert!(matches!(
        project_alias(&p, &second.id, worktree.to_str().expect("utf-8")),
        Err(LkeError::Conflict(_))
    ));
    drop(c);
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn backup_is_created_and_passes_sqlite_integrity_checks() {
    let p = fixture("backup");
    init(&p).expect("init");
    let backup = backup(&p, None).expect("backup");
    let restored = restore_to_scratch(
        &p,
        backup.to_str().expect("backup path"),
        Some("restore-preview.sqlite3"),
    )
    .expect("restore preview");
    let scratch = std::fs::canonicalize(p.root.join("scratch")).expect("canonical scratch");
    assert!(restored.starts_with(scratch));
    assert!(matches!(
        restore_to_scratch(
            &p,
            backup.to_str().expect("backup path"),
            Some("../outside.sqlite3"),
        ),
        Err(LkeError::Input(_))
    ));
    assert!(matches!(
        restore_to_scratch(
            &p,
            backup.to_str().expect("backup path"),
            Some("restore-preview.sqlite3"),
        ),
        Err(LkeError::Input(_))
    ));
    let c = Connection::open(&restored).expect("open restored preview");
    let integrity: String = c
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .expect("integrity");
    assert_eq!(integrity, "ok");
    let mut statement = c.prepare("PRAGMA foreign_key_check").expect("fk check");
    assert!(
        statement
            .query([])
            .expect("fk rows")
            .next()
            .expect("fk result")
            .is_none()
    );
    drop(statement);
    drop(c);
    remove_sqlite_files(&backup);
    remove_sqlite_files(&restored);
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn secret_like_memory_is_rejected_before_storage() {
    let p = fixture("secret");
    init(&p).expect("init");
    let mut input = write_input(
        "personal",
        "credential",
        "Credential",
        "token=ghp_abcdefghijklmnopqrstuvwxyz123456",
        "secret-1",
    );
    input.source_ref = "src/config.rs".into();
    assert!(matches!(write(&p, input), Err(LkeError::Input(_))));
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn project_node_quota_blocks_new_nodes() {
    let p = fixture("node-quota");
    init(&p).expect("init");
    let mut c = open(&p.database()).expect("open");
    let t = c.transaction().expect("transaction");
    for n in 0..20_000 {
        let id = format!("fixture-{n}");
        let key = format!("fixture.key.{n}");
        t.execute(
            "INSERT INTO nodes VALUES(?1,'personal',?2,'fact',0)",
            rusqlite::params![id, key],
        )
        .expect("seed node");
    }
    t.commit().expect("commit fixtures");
    let result = write(
        &p,
        write_input("personal", "one-too-many", "Extra", "Extra node", "quota-1"),
    );
    assert!(matches!(result, Err(LkeError::Quota(_))));
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn schema_v1_upgrades_to_latest_without_rewriting_migration_one() {
    let mut c = Connection::open_in_memory().expect("in-memory database");
    c.execute_batch("CREATE TABLE schema_migrations(version INTEGER PRIMARY KEY,checksum TEXT NOT NULL,applied_at INTEGER NOT NULL);")
            .expect("migration table");
    c.execute_batch(MIGRATION_1).expect("schema v1");
    c.execute(
        "INSERT INTO schema_migrations VALUES(1,?1,?2)",
        rusqlite::params![sha(MIGRATION_1.as_bytes()), 1_i64],
    )
    .expect("record v1");
    c.pragma_update(None, "user_version", 1).expect("version 1");
    migrate(&mut c).expect("upgrade");
    let version: i64 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .expect("read version");
    assert_eq!(version, LATEST_SCHEMA_VERSION);
    let agents: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='agents'",
            [],
            |r| r.get(0),
        )
        .expect("agent schema");
    assert_eq!(agents, 1);
    let conflicts: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='conflicts'",
            [],
            |r| r.get(0),
        )
        .expect("conflict schema");
    assert_eq!(conflicts, 1);
    let pins: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='memory_pins'",
            [],
            |r| r.get(0),
        )
        .expect("memory pin schema");
    assert_eq!(pins, 1);
    let feedback: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='memory_feedback'",
            [],
            |r| r.get(0),
        )
        .expect("memory feedback schema");
    assert_eq!(feedback, 1);
    let plans: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='compaction_plans'",
            [],
            |r| r.get(0),
        )
        .expect("compaction plan schema");
    assert_eq!(plans, 1);
    let operations: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='compaction_operations'",
                [],
                |r| r.get(0),
            )
            .expect("compaction operation schema");
    assert_eq!(operations, 1);
    let retention: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='retention_plans'",
            [],
            |r| r.get(0),
        )
        .expect("retention plan schema");
    assert_eq!(retention, 1);
    let skill_feedback: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='skill_feedback'",
            [],
            |r| r.get(0),
        )
        .expect("skill feedback schema");
    assert_eq!(skill_feedback, 1);
    let skill_resources: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='master_skill_resources'",
                [],
                |r| r.get(0),
            )
            .expect("skill resource schema");
    assert_eq!(skill_resources, 1);
}

fn retention_fixture(label: &str) -> (DataPaths, Memory) {
    let paths = fixture(label);
    init(&paths).expect("init");
    let first = write(
        &paths,
        write_input(
            "personal",
            "retention.fact",
            "Fact r1",
            "Old assertion",
            "retention-r1",
        ),
    )
    .expect("write first revision");
    let mut current = review_after_dashboard_auth(&paths, "personal", &first.id, first.revision)
        .expect("confirm first revision");
    for revision in 2..=3 {
        let mut input = write_input(
            "personal",
            "retention.fact",
            &format!("Fact r{revision}"),
            &format!("Current assertion revision {revision}"),
            &format!("retention-r{revision}"),
        );
        input.expected_revision = Some(current.revision);
        let draft = write(&paths, input).expect("write next revision");
        current = review_after_dashboard_auth(&paths, "personal", &draft.id, draft.revision)
            .expect("confirm next revision");
    }
    let old = now().expect("time") - 400 * 86_400;
    let connection = open(&paths.database()).expect("open");
    connection
            .execute(
                "UPDATE node_revisions SET created_at=?1 WHERE scope_id='personal' AND node_id=?2 AND revision=1",
                rusqlite::params![old, current.id],
            )
            .expect("age old revision");
    (paths, current)
}

#[test]
fn bundled_master_skills_require_hash_bound_owner_activation_and_route_deterministically() {
    let paths = fixture("master-skills");
    init(&paths).expect("init");
    let inventory = master_skill_inventory(&paths, 50).expect("inventory");
    assert_eq!(inventory["skill_count"], 15);
    assert_eq!(inventory["pack"]["active"], false);
    assert_eq!(
        list_active_skills(&paths, None, None, 0, 50)
            .expect("inactive list")
            .len(),
        0
    );
    let manifest = inventory["pack"]["manifest_sha256"]
        .as_str()
        .expect("manifest hash");
    assert!(matches!(
        approve_bundled_skills_after_dashboard_auth(&paths, &"0".repeat(64)),
        Err(LkeError::Conflict(_))
    ));
    let activated = approve_bundled_skills_after_dashboard_auth(&paths, manifest)
        .expect("owner accepts bundled starter");
    assert_eq!(activated["pack"]["active"], true);
    assert_eq!(activated["pack"]["active_skills"], 15);
    assert_eq!(
        list_active_skills(&paths, None, None, 0, 50)
            .expect("active list")
            .len(),
        15
    );
    assert!(
            get_active_skill(&paths, "workflow.systematic-debugging").expect("read approved skill")
                ["skill"]["steps"]
                .as_array()
                .is_some_and(|steps| !steps.is_empty())
        );
    let route = route_skills(
        &paths,
        "personal",
        "Debugging a failing Rust MCP test",
        Some("Rust"),
        Some("debug"),
        3,
        8192,
    )
    .expect("route skills");
    let selected = route["selected"].as_array().expect("selected array");
    assert!(
        selected
            .iter()
            .any(|skill| { skill["key"] == "workflow.systematic-debugging" })
    );
    assert!(serde_json::to_vec(&route).expect("serialize route").len() <= 8192);
    let issued = agent_issue(&paths, "personal", "skill feedback agent").expect("issue agent");
    let feedback = record_skill_feedback(
        &paths,
        &issued.agent_id,
        SkillFeedbackWrite {
            scope_id: "personal".into(),
            skill_id: "workflow.systematic-debugging".into(),
            version: "1.0.0".into(),
            task_type: "test".into(),
            useful: true,
            evidence_ref: "synthetic test passed".into(),
            reason: Some("reproduction steps were useful".into()),
            idempotency_key: "skill-feedback-1".into(),
        },
    )
    .expect("record feedback");
    let replay = record_skill_feedback(
        &paths,
        &issued.agent_id,
        SkillFeedbackWrite {
            scope_id: "personal".into(),
            skill_id: "workflow.systematic-debugging".into(),
            version: "1.0.0".into(),
            task_type: "test".into(),
            useful: true,
            evidence_ref: "synthetic test passed".into(),
            reason: Some("reproduction steps were useful".into()),
            idempotency_key: "skill-feedback-1".into(),
        },
    )
    .expect("idempotent feedback replay");
    assert_eq!(feedback, replay);
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn project_skill_exceptions_are_scoped_evaluated_and_applied_to_routing() {
    let paths = fixture("project-skill-exceptions");
    init(&paths).expect("init");
    let root = paths.root.join("project-scope");
    std::fs::create_dir_all(&root).expect("create project root");
    let project = project(
        &paths,
        root.to_str().expect("UTF-8 project path"),
        Some("skill-exception-project"),
    )
    .expect("register project");
    let agent = agent_issue(&paths, &project.scope, "skill-eval-agent").expect("agent");
    let inventory = master_skill_inventory(&paths, 50).expect("starter inventory");
    let manifest = inventory["pack"]["manifest_sha256"]
        .as_str()
        .expect("starter manifest");
    approve_bundled_skills_after_dashboard_auth(&paths, manifest).expect("activate starter");

    let task = "Debugging a failing Rust MCP test";
    write(
        &paths,
        write_input(
            &project.scope,
            "project.debugging.policy",
            "Project debugging policy",
            "Use the project-specific debugging policy.",
            "project-debug-policy",
        ),
    )
    .expect("create project evidence");
    let before = route_skills(
        &paths,
        &project.scope,
        task,
        Some("Rust"),
        Some("debug"),
        4,
        8192,
    )
    .expect("route before exception");
    assert!(before["selected"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["key"] == "workflow.systematic-debugging")
    }));

    let added = create_project_skill_exception_after_dashboard_auth(
        &paths,
        &project.scope,
        "workflow.systematic-debugging",
        "1.0.0",
        "src/config.rs:10",
        "Use the project's reviewed debugging workflow for Rust failures.",
    )
    .expect("create evidence-backed project exception");
    let exception_id = added["id"].as_str().expect("exception id");
    let feedback = record_skill_feedback(
        &paths,
        &agent.agent_id,
        SkillFeedbackWrite {
            scope_id: project.scope.clone(),
            skill_id: "workflow.systematic-debugging".into(),
            version: "1.0.0".into(),
            task_type: "debug".into(),
            useful: false,
            evidence_ref: "tests/failed-debugging-run".into(),
            reason: Some("The guidance did not match this project workflow.".into()),
            idempotency_key: "project-skill-eval-1".into(),
        },
    )
    .expect("record project-scoped outcome");
    assert!(!feedback.useful);
    assert_eq!(feedback.task_type, "debug");

    let invalid_category = record_skill_feedback(
        &paths,
        &agent.agent_id,
        SkillFeedbackWrite {
            scope_id: project.scope.clone(),
            skill_id: "workflow.systematic-debugging".into(),
            version: "1.0.0".into(),
            task_type: "debug this failing test".into(),
            useful: false,
            evidence_ref: "tests/failed-debugging-run".into(),
            reason: None,
            idempotency_key: "project-skill-eval-invalid-category".into(),
        },
    );
    assert!(invalid_category.is_err());

    let evaluation =
        project_skill_evaluation(&paths, &project.scope, 50).expect("project-scoped evaluation");
    assert_eq!(
        evaluation["feedback"][0]["skill_id"],
        "workflow.systematic-debugging"
    );
    assert_eq!(evaluation["feedback"][0]["task_type"], "debug");
    assert_eq!(evaluation["feedback"][0]["useful"], 0);
    assert_eq!(evaluation["feedback"][0]["not_useful"], 1);
    assert_eq!(evaluation["exceptions"][0]["id"], exception_id);
    assert_eq!(
        evaluation["exceptions"][0]["evidence_ref"],
        "src/config.rs:10"
    );
    assert_eq!(evaluation["metadata_is_project_scoped"], true);
    assert_eq!(evaluation["feedback_is_not_truth_or_approval"], true);

    let after = route_skills(
        &paths,
        &project.scope,
        task,
        Some("Rust"),
        Some("debug"),
        4,
        8192,
    )
    .expect("route after project exception");
    assert!(!after["selected"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["key"] == "workflow.systematic-debugging")
    }));
    assert!(after["exceptions"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["skill_id"] == "workflow.systematic-debugging")
    }));

    let personal = route_skills(
        &paths,
        "personal",
        task,
        Some("Rust"),
        Some("debug"),
        4,
        8192,
    )
    .expect("personal route is isolated");
    assert!(personal["selected"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["key"] == "workflow.systematic-debugging")
    }));

    assert!(
        retract_project_skill_exception_after_dashboard_auth(&paths, &project.scope, exception_id,)
            .expect("retract project exception")
    );
    let restored = route_skills(
        &paths,
        &project.scope,
        task,
        Some("Rust"),
        Some("debug"),
        4,
        8192,
    )
    .expect("route after exception retraction");
    assert!(restored["selected"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["key"] == "workflow.systematic-debugging")
    }));
    assert!(
            !retract_project_skill_exception_after_dashboard_auth(
                &paths,
                &project.scope,
                exception_id,
            )
            .expect("repeated retraction is idempotent")
        );
    assert!(matches!(
        project_skill_evaluation(&paths, "personal", 50),
        Err(LkeError::Conflict(_))
    ));
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn skill_activation_rejects_a_changed_seed_manifest() {
    let paths = fixture("master-skills-hash");
    init(&paths).expect("init");
    let result = approve_bundled_skills_after_dashboard_auth(&paths, &"f".repeat(64));
    assert!(matches!(result, Err(LkeError::Conflict(_))));
    assert_eq!(master_counts(&paths).expect("counts").3, 0);
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn retention_preview_is_bounded_owner_triggered_and_backup_precedes_pruning() {
    let (paths, current) = retention_fixture("retention-apply");
    let plan =
        propose_retention_plan_after_dashboard_auth(&paths, "personal", 365, 1).expect("preview");
    assert_eq!(plan.candidate_count, 1);
    assert!(plan.estimated_bytes > 0);
    assert_eq!(
        list_retention_plans(&paths, "personal", 10).expect("list plans")[0].id,
        plan.id
    );
    let result = apply_retention_plan_after_dashboard_auth(
        &paths,
        "personal",
        &plan.id,
        &plan.expected_hash,
    )
    .expect("apply retention");
    assert_eq!(result.deleted_revisions, 1);
    assert!(result.backup_file.is_some());
    assert!(paths.backups.join(result.backup_file.unwrap()).is_file());
    let connection = open(&paths.database()).expect("open");
    let revisions: i64 = connection
        .query_row(
            "SELECT count(*) FROM node_revisions WHERE scope_id='personal' AND node_id=?1",
            [&current.id],
            |row| row.get(0),
        )
        .expect("count revisions");
    assert_eq!(revisions, 2);
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn retention_never_prunes_pins_or_master_and_revalidates_the_preview() {
    let (paths, current) = retention_fixture("retention-protected");
    let plan =
        propose_retention_plan_after_dashboard_auth(&paths, "personal", 365, 1).expect("preview");
    assert_eq!(plan.candidate_count, 1);
    pin_node_after_dashboard_auth(&paths, "personal", &current.id, "retain history").expect("pin");
    assert!(matches!(
        apply_retention_plan_after_dashboard_auth(
            &paths,
            "personal",
            &plan.id,
            &plan.expected_hash
        ),
        Err(LkeError::Conflict(_))
    ));
    assert!(matches!(
        propose_retention_plan_after_dashboard_auth(&paths, "master", 365, 1),
        Err(LkeError::Forbidden(_))
    ));
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn agent_tokens_are_hashed_scoped_and_revocable() {
    let p = fixture("agent-auth");
    init(&p).expect("init");
    let project_root = p.root.join("authorized-project");
    std::fs::create_dir_all(&project_root).expect("project directory");
    let project = project(
        &p,
        project_root.to_str().expect("utf-8"),
        Some("authorized"),
    )
    .expect("register project");
    let issued = agent_issue(&p, &project.scope, "cursor").expect("issue project credential");
    let auth = authorize_agent(&p, &issued.token).expect("authorize");
    assert!(agent_has_scope(&auth, &project.scope, false));
    assert!(agent_has_scope(&auth, &project.scope, true));
    assert!(!agent_has_scope(&auth, "personal", false));
    let c = open(&p.database()).expect("open database");
    let stored_hash: String = c
        .query_row(
            "SELECT token_sha256 FROM agents WHERE agent_id=?1",
            [&issued.agent_id],
            |r| r.get(0),
        )
        .expect("stored verifier");
    assert_eq!(stored_hash, sha(issued.token.as_bytes()));
    drop(c);

    let master = agent_issue(&p, "master", "master-reader").expect("issue Master credential");
    let master_auth = authorize_agent(&p, &master.token).expect("authorize Master reader");
    assert!(agent_has_scope(&master_auth, "master", false));
    assert!(!agent_has_scope(&master_auth, "master", true));

    agent_revoke(&p, &issued.agent_id).expect("revoke");
    assert!(matches!(
        authorize_agent(&p, &issued.token),
        Err(LkeError::Input(_))
    ));
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn owner_written_memory_is_active_searchable_scoped_and_deduplicated() {
    let p = fixture("owner-create");
    init(&p).expect("init");
    let project_root = p.root.join("owner-project");
    std::fs::create_dir_all(&project_root).expect("project directory");
    let project =
        project(&p, project_root.to_str().expect("utf-8"), Some("owner")).expect("register");

    let created = create_memory_after_dashboard_auth(
        &p,
        &project.scope,
        "decision",
        "  Gateway pembayaran  ",
        "Proyek memakai gateway sandbox.",
        Some("docs/payments.md"),
    )
    .expect("create");
    assert_eq!(created.state, "active");
    assert_eq!(created.title, "Gateway pembayaran");
    let details = memory_details(&p, &project.scope, &created.id, 1).expect("details");
    assert_eq!(details.node_type, "decision");
    assert_eq!(details.verification, "owner_confirmed");
    assert!(details.sources.iter().any(|s| s == "owner-entry"));
    assert!(details.sources.iter().any(|s| s == "docs/payments.md"));
    let found = search(&p, &project.scope, "gateway", false, 10).expect("search");
    assert!(found.iter().any(|m| m.id == created.id));
    let elsewhere = search(&p, "personal", "gateway", false, 10).expect("search personal");
    assert!(elsewhere.is_empty());

    assert!(matches!(
        create_memory_after_dashboard_auth(
            &p,
            &project.scope,
            "fact",
            "gateway PEMBAYARAN",
            "Isi lain.",
            None,
        ),
        Err(LkeError::Conflict(_))
    ));
    create_memory_after_dashboard_auth(&p, "personal", "fact", "Gateway pembayaran", "x", None)
        .expect("same title in another scope");

    let secret = format!("password={}", "a".repeat(24));
    for (scope, kind, title, content, source) in [
        ("master", "fact", "t", "c", None),
        (project.scope.as_str(), "unknown", "t", "c", None),
        (project.scope.as_str(), "fact", " ", "c", None),
        (project.scope.as_str(), "fact", "t", "  ", None),
        (
            project.scope.as_str(),
            "fact",
            "t",
            "c",
            Some("C:/private/file"),
        ),
        (project.scope.as_str(), "fact", "t", secret.as_str(), None),
    ] {
        assert!(matches!(
            create_memory_after_dashboard_auth(&p, scope, kind, title, content, source),
            Err(LkeError::Input(_))
        ));
    }
    assert!(matches!(
        create_memory_after_dashboard_auth(&p, "missing-scope", "fact", "t", "c", None),
        Err(LkeError::NotFound(_))
    ));
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn draft_queue_shows_evidence_and_previous_text_within_one_scope() {
    let p = fixture("draft-queue");
    init(&p).expect("init");
    let first = write(&p, write_input("personal", "k1", "Satu", "isi lama", "d1")).expect("first");
    review_after_dashboard_auth(&p, "personal", &first.id, 1).expect("confirm");
    let mut update = write_input("personal", "k1", "Satu", "isi baru", "d2");
    update.expected_revision = Some(1);
    write(&p, update).expect("update");
    let second =
        write(&p, write_input("personal", "k2", "Dua", "draf kedua", "d3")).expect("second");

    let page = owner_list_drafts(&p, "personal", 0, 10).expect("drafts");
    assert_eq!(page.total, 2);
    let changed = page
        .drafts
        .iter()
        .find(|d| d.id == first.id)
        .expect("changed");
    assert_eq!(
        (changed.revision, changed.content.as_str()),
        (2, "isi baru")
    );
    assert!(!changed.sources.is_empty());
    let previous = changed.previous.as_ref().expect("previous");
    assert_eq!(
        (previous.content.as_str(), previous.verification.as_str()),
        ("isi lama", "owner_confirmed")
    );
    let fresh = page
        .drafts
        .iter()
        .find(|d| d.id == second.id)
        .expect("fresh");
    assert!(fresh.previous.is_none());

    let one = owner_list_drafts(&p, "personal", 0, 1).expect("paged");
    assert_eq!((one.drafts.len(), one.next_offset), (1, Some(1)));
    assert_eq!(
        owner_list_drafts(&p, "master", 0, 10)
            .expect("master")
            .total,
        0
    );
    for limit in [0, 11] {
        assert!(matches!(
            owner_list_drafts(&p, "personal", 0, limit),
            Err(LkeError::Input(_))
        ));
    }
    review_after_dashboard_auth(&p, "personal", &second.id, 1).expect("confirm second");
    assert_eq!(
        owner_list_drafts(&p, "personal", 0, 10)
            .expect("after")
            .total,
        1
    );
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn master_read_grant_is_owner_issued_read_only_and_removable() {
    let p = fixture("master-grant");
    init(&p).expect("init");
    let project_root = p.root.join("grant-project");
    std::fs::create_dir_all(&project_root).expect("project directory");
    let project =
        project(&p, project_root.to_str().expect("utf-8"), Some("grant")).expect("register");
    let issued = agent_issue(&p, &project.scope, "skill-reader").expect("issue");
    let other = agent_issue(&p, &project.scope, "other").expect("issue other");
    let auth = authorize_agent(&p, &issued.token).expect("authorize");
    assert!(!agent_has_scope(&auth, "master", false));

    agent_grant_master_read(&p, &issued.agent_id).expect("grant");
    let auth = authorize_agent(&p, &issued.token).expect("authorize granted");
    assert!(agent_has_scope(&auth, "master", false));
    assert!(!agent_has_scope(&auth, "master", true));
    assert!(agent_has_scope(&auth, &project.scope, true));
    assert!(!agent_has_scope(&auth, "personal", false));
    let other_auth = authorize_agent(&p, &other.token).expect("authorize other");
    assert!(!agent_has_scope(&other_auth, "master", false));
    assert!(matches!(
        agent_grant_master_read(&p, &issued.agent_id),
        Err(LkeError::Conflict(_))
    ));

    agent_revoke_master_read(&p, &issued.agent_id).expect("remove grant");
    let auth = authorize_agent(&p, &issued.token).expect("authorize after removal");
    assert!(!agent_has_scope(&auth, "master", false));
    assert!(agent_has_scope(&auth, &project.scope, true));
    assert!(matches!(
        agent_revoke_master_read(&p, &issued.agent_id),
        Err(LkeError::NotFound(_))
    ));

    let master_only = agent_issue(&p, "master", "master-only").expect("issue Master agent");
    assert!(matches!(
        agent_revoke_master_read(&p, &master_only.agent_id),
        Err(LkeError::Conflict(_))
    ));
    assert!(matches!(
        agent_grant_master_read(&p, "missing-agent"),
        Err(LkeError::NotFound(_))
    ));

    agent_grant_master_read(&p, &issued.agent_id).expect("grant again");
    agent_revoke(&p, &issued.agent_id).expect("revoke agent");
    assert!(!agent_scope_check(&p, &issued.agent_id, "master", false).expect("check"));
    assert!(matches!(
        agent_grant_master_read(&p, &issued.agent_id),
        Err(LkeError::Conflict(_))
    ));
    let connection = open(&p.database()).expect("open database");
    let revoke_scope: String = connection
        .query_row(
            "SELECT scope_id FROM audit_events WHERE action='agent.revoke'",
            [],
            |r| r.get(0),
        )
        .expect("revoke audit");
    assert_eq!(revoke_scope, project.scope);
    drop(connection);
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn graph_neighbors_are_scoped_depth_bounded_and_hide_drafts() {
    let p = fixture("graph-neighbors");
    init(&p).expect("init");
    let project_root = p.root.join("graph-project");
    std::fs::create_dir_all(&project_root).expect("project directory");
    let project = project(&p, project_root.to_str().expect("utf-8"), Some("graph"))
        .expect("register project");
    let create = |key: &str, idem: &str| {
        write(
            &p,
            write_input(
                &project.scope,
                key,
                key,
                &format!("The {key} fixture"),
                idem,
            ),
        )
        .expect("write graph node")
    };
    let alpha = create("graph.alpha", "graph-alpha");
    let beta = create("graph.beta", "graph-beta");
    let gamma = create("graph.gamma", "graph-gamma");
    for node in [&alpha, &beta, &gamma] {
        review_after_dashboard_auth(&p, &project.scope, &node.id, node.revision)
            .expect("activate graph fixture");
    }
    relate(
        &p,
        &project.scope,
        &alpha.id,
        &beta.id,
        "depends_on",
        "src/alpha.rs:1",
    )
    .expect("alpha-beta edge");
    relate(
        &p,
        &project.scope,
        &beta.id,
        &gamma.id,
        "uses",
        "src/beta.rs:2",
    )
    .expect("beta-gamma edge");
    let one_hop = neighbors(&p, &project.scope, &alpha.id, 1, 10).expect("one-hop graph");
    assert_eq!(one_hop.len(), 1);
    assert_eq!(one_hop[0].node.id, beta.id);
    assert_eq!(one_hop[0].depth, 1);
    assert_eq!(one_hop[0].direction, "outgoing");
    assert_eq!(one_hop[0].evidence_refs, vec!["src/alpha.rs:1"]);
    let two_hop = neighbors(&p, &project.scope, &alpha.id, 3, 10).expect("bounded graph");
    assert_eq!(two_hop.len(), 2);
    assert!(
        two_hop
            .iter()
            .any(|edge| edge.node.id == gamma.id && edge.depth == 2)
    );
    assert_eq!(
        neighbors(&p, &project.scope, &alpha.id, 3, 1)
            .expect("limited graph")
            .len(),
        1
    );
    assert!(neighbors(&p, "personal", &alpha.id, 1, 10).is_err());
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn session_checkpoints_are_ordered_retained_and_end_atomically_with_handover() {
    let p = fixture("sessions");
    init(&p).expect("init");
    let project_root = p.root.join("session-project");
    std::fs::create_dir_all(&project_root).expect("project directory");
    let project = project(&p, project_root.to_str().expect("utf-8"), Some("sessions"))
        .expect("register project");
    let first_agent = agent_issue(&p, &project.scope, "session-writer").expect("writer");
    let second_agent = agent_issue(&p, &project.scope, "handover-reader").expect("reader");
    let session = session_start(
        &p,
        &first_agent.agent_id,
        &project.scope,
        "Implement the storage lifecycle",
        Some("feature/sessions"),
        Some("abcdef0123456789"),
        "session-start-1",
    )
    .expect("start session");
    assert_eq!(session.latest_sequence, 0);
    let replay = session_start(
        &p,
        &first_agent.agent_id,
        &project.scope,
        "Implement the storage lifecycle",
        Some("feature/sessions"),
        Some("abcdef0123456789"),
        "session-start-1",
    )
    .expect("idempotent start");
    assert_eq!(replay.id, session.id);

    for sequence in 0..5 {
        let checkpoint = session_checkpoint(
            &p,
            &first_agent.agent_id,
            &project.scope,
            &session.id,
            sequence,
            &serde_json::json!({
                "goal":"Validate session lifecycle",
                "completed":[format!("step-{sequence}")],
                "pending":[],
                "blockers":[],
                "decisions":[],
                "affected_paths":[],
                "unresolved_conflicts":[]
            }),
            &format!("checkpoint-{sequence}"),
        )
        .expect("checkpoint");
        assert_eq!(checkpoint.sequence, sequence + 1);
    }
    let c = open(&p.database()).expect("open");
    let (count, first_sequence): (i64, i64) = c
        .query_row(
            "SELECT count(*),min(sequence) FROM checkpoints WHERE scope_id=?1 AND session_id=?2",
            rusqlite::params![project.scope, session.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("retained checkpoint range");
    assert_eq!(count, 3);
    assert_eq!(first_sequence, 3);
    drop(c);

    assert!(matches!(
        session_checkpoint(
            &p,
            &first_agent.agent_id,
            &project.scope,
            &session.id,
            0,
            &serde_json::json!({
                "goal":"Validate session lifecycle",
                "completed":[],
                "pending":["stale"],
                "blockers":[],
                "decisions":[],
                "affected_paths":[],
                "unresolved_conflicts":[]
            }),
            "checkpoint-stale"
        ),
        Err(LkeError::Conflict(_))
    ));
    let end = session_end(
        &p,
        &first_agent.agent_id,
        SessionEndRequest {
            scope_id: project.scope.clone(),
            session_id: session.id.clone(),
            expected_sequence: 5,
            summary: serde_json::json!({
                "goal":"Validate session lifecycle",
                "completed":["all"],
                "pending":["review"],
                "blockers":[],
                "decisions":[],
                "affected_paths":[],
                "next_action":"review",
                "unresolved_conflicts":[]
            }),
            state: "partial".into(),
            idempotency_key: "session-end-1".into(),
        },
    )
    .expect("end");
    assert_eq!(end.sequence, 6);
    let handover = get_handover(&p, &second_agent.agent_id, &project.scope, &session.id)
        .expect("handover visible to another authorized agent");
    assert_eq!(handover.state, "partial");
    assert_eq!(handover.summary["next_action"], "review");
    let replay_end = session_end(
        &p,
        &first_agent.agent_id,
        SessionEndRequest {
            scope_id: project.scope.clone(),
            session_id: session.id.clone(),
            expected_sequence: 5,
            summary: serde_json::json!({
                "goal":"Validate session lifecycle",
                "completed":["all"],
                "pending":["review"],
                "blockers":[],
                "decisions":[],
                "affected_paths":[],
                "next_action":"review",
                "unresolved_conflicts":[]
            }),
            state: "partial".into(),
            idempotency_key: "session-end-1".into(),
        },
    )
    .expect("idempotent end");
    assert_eq!(replay_end.handover_id, end.handover_id);
    assert!(matches!(
        session_checkpoint(
            &p,
            &first_agent.agent_id,
            &project.scope,
            &session.id,
            6,
            &serde_json::json!({
                "goal":"Validate session lifecycle",
                "completed":[],
                "pending":["should fail"],
                "blockers":[],
                "decisions":[],
                "affected_paths":[],
                "unresolved_conflicts":[]
            }),
            "checkpoint-closed"
        ),
        Err(LkeError::Conflict(_))
    ));
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn session_scope_revocation_and_secret_summaries_are_rejected() {
    let p = fixture("session-guard");
    init(&p).expect("init");
    let project_root = p.root.join("guarded-project");
    std::fs::create_dir_all(&project_root).expect("project directory");
    let project = project(&p, project_root.to_str().expect("utf-8"), Some("guarded"))
        .expect("register project");
    let issued = agent_issue(&p, &project.scope, "guarded-writer").expect("writer");
    let session = session_start(
        &p,
        &issued.agent_id,
        &project.scope,
        "Validate access",
        None,
        None,
        "start-guarded",
    )
    .expect("start");
    assert!(matches!(
        session_checkpoint(
            &p,
            &issued.agent_id,
            &project.scope,
            &session.id,
            0,
            &serde_json::json!({"secret":"ghp_abcdefghijklmnopqrstuvwxyz123456"}),
            "secret-checkpoint"
        ),
        Err(LkeError::Input(_))
    ));
    agent_revoke(&p, &issued.agent_id).expect("revoke");
    assert!(matches!(
        session_checkpoint(
            &p,
            &issued.agent_id,
            &project.scope,
            &session.id,
            0,
            &serde_json::json!({
                "goal":"Validate access",
                "completed":[],
                "pending":["anything"],
                "blockers":[],
                "decisions":[],
                "affected_paths":[],
                "unresolved_conflicts":[]
            }),
            "revoked-checkpoint"
        ),
        Err(LkeError::Forbidden(_))
    ));
    let _ = std::fs::remove_dir_all(p.root);
}

#[test]
fn init_seeds_master_once_and_owner_review_activates_scoped_memory() {
    let p = fixture("seed");
    init(&p).expect("init");
    open(&p.database())
        .expect("open database")
        .execute(
            "INSERT INTO metadata(key,value) VALUES('owner_token_sha256','legacy-hash')",
            [],
        )
        .expect("insert legacy owner-token verifier");
    init(&p).expect("idempotent init");
    let connection = open(&p.database()).expect("database");
    let owner_token_count: i64 = connection
        .query_row(
            "SELECT count(*) FROM metadata WHERE key='owner_token_sha256'",
            [],
            |row| row.get(0),
        )
        .expect("no legacy owner token");
    assert_eq!(owner_token_count, 0);
    drop(connection);
    assert_eq!(master_counts(&p).expect("counts"), (305, 15, 15, 0));
    assert!(
        master_search(&p, "visual hierarchy")
            .expect("search")
            .iter()
            .any(|hit| hit.kind == "skill" && !hit.active && hit.review_state == "review_required")
    );
    let input = Write {
        scope: "personal".into(),
        key: "payment.gateway".into(),
        kind: "fact".into(),
        title: "Payment gateway".into(),
        content: "The project uses Midtrans for payments".into(),
        source_ref: "config/services.php".into(),
        expected_revision: None,
        idempotency_key: "write-001".into(),
    };
    let created = write(&p, input).expect("write");
    assert_eq!(created.state, "draft");
    let active = review_after_dashboard_auth(&p, &created.scope, &created.id, created.revision)
        .expect("review");
    assert_eq!(active.state, "active");
    assert_eq!(
        search(&p, "personal", "Midtrans", false, 8)
            .expect("search")
            .len(),
        1
    );
    assert!(matches!(
        search(&p, "master", "Midtrans", true, 8),
        Err(LkeError::Forbidden(_))
    ));
    let _ = std::fs::remove_dir_all(p.root);
}

fn conflict_setup(label: &str) -> (DataPaths, Project, IssuedAgent, Memory) {
    let paths = fixture(label);
    init(&paths).expect("initialize");
    let root = paths.root.join("conflict-project");
    std::fs::create_dir_all(&root).expect("project directory");
    let project = project(
        &paths,
        root.to_str().expect("UTF-8 project path"),
        Some("conflict-test"),
    )
    .expect("register project");
    let agent = agent_issue(&paths, &project.scope, "conflict-test").expect("issue scoped agent");
    let draft = write(
        &paths,
        write_input(
            &project.scope,
            "service.endpoint",
            "Service endpoint",
            "The service listens on port 8080.",
            "conflict-initial",
        ),
    )
    .expect("create initial memory");
    let active = review_after_dashboard_auth(&paths, &project.scope, &draft.id, draft.revision)
        .expect("confirm initial memory");
    (paths, project, agent, active)
}

#[test]
fn conflict_candidates_stay_disputed_until_owner_keeps_current() {
    let (paths, project, agent, current) = conflict_setup("conflict-keep");
    let first = report_conflict(
        &paths,
        &agent.agent_id,
        ConflictWrite {
            scope_id: project.scope.clone(),
            node_id: current.id.clone(),
            expected_revision: current.revision,
            candidate_title: "Updated service endpoint".into(),
            candidate_content: "The service listens on port 9090.".into(),
            evidence_ref: "src/server.rs:22".into(),
            idempotency_key: "conflict-report-1".into(),
        },
    )
    .expect("report candidate");
    assert_eq!(first.state, "open");
    assert_eq!(
        get(&paths, &project.scope, &current.id)
            .expect("read disputed")
            .state,
        "disputed"
    );
    assert!(matches!(
        review_after_dashboard_auth(&paths, &project.scope, &current.id, current.revision),
        Err(LkeError::Conflict(_))
    ));
    let mut update = write_input(
        &project.scope,
        "service.endpoint",
        "New endpoint",
        "The service listens on port 9090.",
        "conflict-write-bypass",
    );
    update.expected_revision = Some(current.revision);
    assert!(matches!(
        write_as(&paths, &agent.agent_id, update),
        Err(LkeError::Conflict(_))
    ));
    let replay = report_conflict(
        &paths,
        &agent.agent_id,
        ConflictWrite {
            scope_id: project.scope.clone(),
            node_id: current.id.clone(),
            expected_revision: current.revision,
            candidate_title: "Updated service endpoint".into(),
            candidate_content: "The service listens on port 9090.".into(),
            evidence_ref: "src/server.rs:23".into(),
            idempotency_key: "conflict-report-duplicate".into(),
        },
    )
    .expect("deduplicate open candidate");
    assert_eq!(replay.id, first.id);
    assert_eq!(
        list_conflicts(&paths, &project.scope, 20)
            .expect("list conflicts")
            .len(),
        1
    );
    assert!(matches!(
        resolve_conflict_after_dashboard_auth(
            &paths,
            &project.scope,
            &first.id,
            current.revision + 1,
            "keep_current"
        ),
        Err(LkeError::Conflict(_))
    ));
    let kept = resolve_conflict_after_dashboard_auth(
        &paths,
        &project.scope,
        &first.id,
        current.revision,
        "keep_current",
    )
    .expect("keep current assertion");
    assert_eq!(kept.state, "active");
    assert_eq!(kept.content, current.content);
    assert!(
        list_conflicts(&paths, &project.scope, 20)
            .expect("empty conflict queue")
            .is_empty()
    );
    let details = memory_details(&paths, &project.scope, &current.id, current.revision)
        .expect("review provenance");
    assert_eq!(details.verification, "owner_confirmed");
    assert!(
        details
            .sources
            .iter()
            .any(|source| source == "owner-conflict-review")
    );
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn conflict_acceptance_creates_owner_confirmed_revision_with_candidate_evidence() {
    let (paths, project, agent, current) = conflict_setup("conflict-accept");
    let candidate = report_conflict(
        &paths,
        &agent.agent_id,
        ConflictWrite {
            scope_id: project.scope.clone(),
            node_id: current.id.clone(),
            expected_revision: current.revision,
            candidate_title: "Updated service endpoint".into(),
            candidate_content: "The service listens on port 9090.".into(),
            evidence_ref: "src/server.rs:22".into(),
            idempotency_key: "conflict-report-accept".into(),
        },
    )
    .expect("report candidate");
    let accepted = resolve_conflict_after_dashboard_auth(
        &paths,
        &project.scope,
        &candidate.id,
        current.revision,
        "accept_candidate",
    )
    .expect("accept candidate");
    assert_eq!(accepted.revision, current.revision + 1);
    assert_eq!(accepted.state, "active");
    assert_eq!(accepted.content, "The service listens on port 9090.");
    let details = memory_details(&paths, &project.scope, &accepted.id, accepted.revision)
        .expect("accepted candidate provenance");
    assert_eq!(details.verification, "owner_confirmed");
    assert!(
        details
            .sources
            .iter()
            .any(|source| source == "src/server.rs:22")
    );
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn owner_pins_protect_memory_and_feedback_is_idempotent_and_non_mutating() {
    let (paths, project, agent, current) = conflict_setup("pins-feedback");
    pin_node_after_dashboard_auth(&paths, &project.scope, &current.id, "security invariant")
        .expect("pin memory");
    assert!(is_pinned(&paths, &project.scope, &current.id).expect("read pin"));
    let before = get(&paths, &project.scope, &current.id).expect("read before feedback");
    let input = FeedbackWrite {
        scope_id: project.scope.clone(),
        node_id: current.id.clone(),
        revision: current.revision,
        useful: false,
        reason: Some("This fact was not relevant to the task.".into()),
        idempotency_key: "feedback-1".into(),
    };
    let feedback =
        record_feedback(&paths, &agent.agent_id, input.clone()).expect("record feedback");
    let replay =
        record_feedback(&paths, &agent.agent_id, input).expect("idempotent feedback replay");
    assert_eq!(feedback, replay);
    let after = get(&paths, &project.scope, &current.id).expect("read after feedback");
    assert_eq!(before.revision, after.revision);
    assert_eq!(before.state, after.state);
    let stats = memory_stats(&paths, &project.scope).expect("scope stats");
    assert_eq!(stats.pinned_nodes, 1);
    assert_eq!(stats.feedback_entries, 1);
    assert!(unpin_node_after_dashboard_auth(&paths, &project.scope, &current.id).expect("unpin"));
    assert!(!is_pinned(&paths, &project.scope, &current.id).expect("pin removed"));
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn exact_duplicate_merge_is_hash_bound_preserves_graph_evidence_and_redirects_old_ids() {
    let (paths, project, _agent, original) = conflict_setup("exact-merge");
    let duplicate_draft = write(
        &paths,
        write_input(
            &project.scope,
            "service.endpoint.duplicate",
            "Service endpoint",
            "The service listens on port 8080.",
            "exact-merge-duplicate",
        ),
    )
    .expect("create duplicate assertion");
    let duplicate = review_after_dashboard_auth(
        &paths,
        &project.scope,
        &duplicate_draft.id,
        duplicate_draft.revision,
    )
    .expect("activate duplicate assertion");
    let neighbor_draft = write(
        &paths,
        write_input(
            &project.scope,
            "service.worker",
            "Service worker",
            "The background worker processes queued jobs.",
            "exact-merge-neighbor",
        ),
    )
    .expect("create neighbor");
    let neighbor = review_after_dashboard_auth(
        &paths,
        &project.scope,
        &neighbor_draft.id,
        neighbor_draft.revision,
    )
    .expect("activate neighbor");

    let source_edge_id = Uuid::new_v4().to_string();
    let target_edge_id = Uuid::new_v4().to_string();
    let self_edge_id = Uuid::new_v4().to_string();
    let source_edge_evidence = Uuid::new_v4().to_string();
    let target_edge_evidence = Uuid::new_v4().to_string();
    let self_edge_evidence = Uuid::new_v4().to_string();
    {
        let mut connection = open(&paths.database()).expect("open fixture DB");
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .expect("begin fixture edges");
        for (evidence_id, reference) in [
            (&source_edge_evidence, "src/source-edge.rs:4"),
            (&target_edge_evidence, "src/target-edge.rs:7"),
            (&self_edge_evidence, "src/self-edge.rs:9"),
        ] {
            transaction
                .execute(
                    "INSERT INTO evidence(id,scope_id,source_ref,created_at)
                         VALUES(?1,?2,?3,?4)",
                    rusqlite::params![evidence_id, project.scope, reference, now().expect("time")],
                )
                .expect("insert edge evidence");
        }
        for (edge_id, source_id, target_id, evidence_id, relation) in [
            (
                &source_edge_id,
                &duplicate.id,
                &neighbor.id,
                &source_edge_evidence,
                "uses",
            ),
            (
                &target_edge_id,
                &original.id,
                &neighbor.id,
                &target_edge_evidence,
                "uses",
            ),
            (
                &self_edge_id,
                &duplicate.id,
                &original.id,
                &self_edge_evidence,
                "depends_on",
            ),
        ] {
            transaction
                .execute(
                    "INSERT INTO edges(id,scope_id,source_id,target_id,relation,created_at)
                         VALUES(?1,?2,?3,?4,?5,?6)",
                    rusqlite::params![
                        edge_id,
                        project.scope,
                        source_id,
                        target_id,
                        relation,
                        now().expect("time")
                    ],
                )
                .expect("insert edge");
            transaction
                .execute(
                    "INSERT INTO edge_evidence(scope_id,edge_id,evidence_id) VALUES(?1,?2,?3)",
                    rusqlite::params![project.scope, edge_id, evidence_id],
                )
                .expect("attach edge evidence");
        }
        transaction.commit().expect("commit fixture edges");
    }
    pin_node_after_dashboard_auth(
        &paths,
        &project.scope,
        &duplicate.id,
        "preserve duplicate pin",
    )
    .expect("pin duplicate");

    let first_preview = exact_duplicate_merge_candidates(&paths, &project.scope, 20)
        .expect("preview exact duplicates");
    let pair = first_preview
        .iter()
        .find(|item| {
            let source = item["source_id"].as_str().unwrap_or("");
            let target = item["target_id"].as_str().unwrap_or("");
            (source == duplicate.id && target == original.id)
                || (source == original.id && target == duplicate.id)
        })
        .expect("find duplicate pair");
    let source_id = pair["source_id"].as_str().expect("source ID").to_string();
    let target_id = pair["target_id"].as_str().expect("target ID").to_string();
    let stale_hash = pair["expected_hash"]
        .as_str()
        .expect("preview hash")
        .to_string();
    let phrase = pair["confirmation_phrase"]
        .as_str()
        .expect("confirmation phrase")
        .to_string();
    pin_node_after_dashboard_auth(&paths, &project.scope, &source_id, "preserve source pin")
        .expect("pin merge source");

    assert!(matches!(
        merge_exact_duplicate_after_dashboard_auth(
            &paths,
            &project.scope,
            &source_id,
            &target_id,
            &stale_hash,
            "wrong phrase"
        ),
        Err(LkeError::Input(_))
    ));
    {
        let connection = open(&paths.database()).expect("open fixture DB");
        let changed_evidence_id = Uuid::new_v4().to_string();
        connection
            .execute(
                "INSERT INTO evidence(id,scope_id,source_ref,created_at)
                     VALUES(?1,?2,'src/changed-edge.rs:1',?3)",
                rusqlite::params![changed_evidence_id, project.scope, now().expect("time")],
            )
            .expect("insert changed evidence");
        connection
            .execute(
                "INSERT INTO edge_evidence(scope_id,edge_id,evidence_id)
                     VALUES(?1,?2,?3)",
                rusqlite::params![project.scope, source_edge_id, changed_evidence_id],
            )
            .expect("change evidence after preview");
    }
    assert!(matches!(
        merge_exact_duplicate_after_dashboard_auth(
            &paths,
            &project.scope,
            &source_id,
            &target_id,
            &stale_hash,
            &phrase
        ),
        Err(LkeError::Conflict(_))
    ));

    let refreshed = exact_duplicate_merge_candidates(&paths, &project.scope, 20)
        .expect("refresh exact duplicate preview");
    let pair = refreshed
        .iter()
        .find(|item| {
            item["source_id"].as_str() == Some(source_id.as_str())
                && item["target_id"].as_str() == Some(target_id.as_str())
        })
        .expect("refreshed pair");
    let expected_hash = pair["expected_hash"].as_str().expect("fresh hash");
    let result = merge_exact_duplicate_after_dashboard_auth(
        &paths,
        &project.scope,
        &source_id,
        &target_id,
        expected_hash,
        &phrase,
    )
    .expect("merge exact duplicate");
    let redirected = get(&paths, &project.scope, &source_id).expect("resolve old node ID");
    assert_eq!(redirected.id, target_id);
    assert!(is_pinned(&paths, &project.scope, &target_id).expect("target pin state"));
    assert!(!is_pinned(&paths, &project.scope, &source_id).expect("source pin state"));
    let neighbors = neighbors(&paths, &project.scope, &source_id, 1, 20).expect("follow redirect");
    assert!(neighbors.iter().any(|item| item.node.id == neighbor.id));

    let connection = open(&paths.database()).expect("open merged DB");
    let merged_edge_count: i64 = connection
        .query_row(
            "SELECT count(*) FROM edges
             WHERE scope_id=?1 AND source_id=?2 AND target_id=?3 AND relation='uses'",
            rusqlite::params![project.scope, target_id, neighbor.id],
            |row| row.get(0),
        )
        .expect("count merged edges");
    assert_eq!(merged_edge_count, 1);
    let merged_edge_evidence: i64 = connection
        .query_row(
            "SELECT count(*) FROM edge_evidence ee JOIN edges e
               ON e.scope_id=ee.scope_id AND e.id=ee.edge_id
             WHERE e.scope_id=?1 AND e.source_id=?2 AND e.target_id=?3 AND e.relation='uses'",
            rusqlite::params![project.scope, target_id, neighbor.id],
            |row| row.get(0),
        )
        .expect("count merged edge evidence");
    assert_eq!(merged_edge_evidence, 3);
    let self_evidence_preserved: i64 = connection
        .query_row(
            "SELECT count(*) FROM revision_evidence
             WHERE scope_id=?1 AND node_id=?2 AND evidence_id=?3",
            rusqlite::params![project.scope, target_id, self_edge_evidence],
            |row| row.get(0),
        )
        .expect("check self-loop evidence");
    assert_eq!(self_evidence_preserved, 1);
    let backup = PathBuf::from(result["backup_file"].as_str().expect("backup path"));
    assert!(backup.is_file());
    validate_database(&backup).expect("validate pre-merge backup");
    let _ = std::fs::remove_dir_all(paths.root);
}

fn compaction_setup(label: &str) -> (DataPaths, Project, IssuedAgent, Memory) {
    let (paths, project, agent, first) = conflict_setup(label);
    let mut update = write_input(
        &project.scope,
        "service.endpoint",
        "Service endpoint revision two",
        "The service listens on port 9090.",
        "compaction-revision-two",
    );
    update.expected_revision = Some(first.revision);
    update.source_ref = "src/server.rs:20".into();
    let draft = write_as(&paths, &agent.agent_id, update).expect("write second revision");
    let current = review_after_dashboard_auth(&paths, &project.scope, &draft.id, draft.revision)
        .expect("confirm second revision");
    (paths, project, agent, current)
}

fn compaction_input(project: &Project, current: &Memory, key: &str) -> CompactionWrite {
    CompactionWrite {
        scope_id: project.scope.clone(),
        node_id: current.id.clone(),
        expected_revision: current.revision,
        input_revisions: vec![1, current.revision],
        proposed_title: "Service endpoint".into(),
        proposed_content: "The service listens on port 9090 for API traffic.".into(),
        idempotency_key: key.into(),
    }
}

#[test]
fn owner_compaction_preserves_evidence_and_undoes_only_while_current_is_unchanged() {
    let (paths, project, agent, current) = compaction_setup("compact-undo");
    pin_node_after_dashboard_auth(&paths, &project.scope, &current.id, "keep precise")
        .expect("pin node");
    assert!(matches!(
        propose_compaction(
            &paths,
            &agent.agent_id,
            compaction_input(&project, &current, "compaction-pinned")
        ),
        Err(LkeError::Conflict(_))
    ));
    unpin_node_after_dashboard_auth(&paths, &project.scope, &current.id).expect("unpin node");
    let request = compaction_input(&project, &current, "compaction-plan");
    let plan =
        propose_compaction(&paths, &agent.agent_id, request.clone()).expect("propose compaction");
    let replay =
        propose_compaction(&paths, &agent.agent_id, request).expect("idempotent plan replay");
    assert_eq!(plan, replay);
    assert_eq!(
        list_compaction_plans(&paths, &project.scope, 20)
            .expect("list pending plans")
            .len(),
        1
    );
    pin_node_after_dashboard_auth(
        &paths,
        &project.scope,
        &current.id,
        "owner pinned after proposal",
    )
    .expect("pin after proposal");
    assert!(matches!(
        apply_compaction_after_dashboard_auth(
            &paths,
            &project.scope,
            &plan.id,
            &plan.expected_hash
        ),
        Err(LkeError::Conflict(_))
    ));
    unpin_node_after_dashboard_auth(&paths, &project.scope, &current.id)
        .expect("unpin before explicit apply");
    let operation = apply_compaction_after_dashboard_auth(
        &paths,
        &project.scope,
        &plan.id,
        &plan.expected_hash,
    )
    .expect("apply owner-approved plan");
    let compacted = get(&paths, &project.scope, &current.id).expect("read compacted node");
    assert_eq!(compacted.revision, current.revision + 1);
    assert_eq!(
        compacted.content,
        "The service listens on port 9090 for API traffic."
    );
    assert_eq!(compacted.state, "active");
    let details = memory_details(&paths, &project.scope, &current.id, compacted.revision)
        .expect("read consolidated provenance");
    assert!(
        details
            .sources
            .iter()
            .any(|source| source == "src/config.rs:10")
    );
    assert!(
        details
            .sources
            .iter()
            .any(|source| source == "src/server.rs:20")
    );
    let restored = undo_compaction_after_dashboard_auth(&paths, &project.scope, &operation.id)
        .expect("undo compaction");
    assert_eq!(restored.revision, current.revision);
    assert_eq!(restored.content, current.content);
    assert_eq!(restored.state, "active");
    assert!(matches!(
        undo_compaction_after_dashboard_auth(&paths, &project.scope, &operation.id),
        Err(LkeError::Conflict(_))
    ));
    let operations =
        list_compaction_operations(&paths, &project.scope, 20).expect("list operation history");
    assert_eq!(operations.len(), 1);
    assert!(operations[0].undone_at.is_some());
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn stale_compaction_plan_cannot_replace_a_newer_revision() {
    let (paths, project, agent, current) = compaction_setup("compact-stale");
    let plan = propose_compaction(
        &paths,
        &agent.agent_id,
        compaction_input(&project, &current, "compaction-stale"),
    )
    .expect("propose plan");
    let mut update = write_input(
        &project.scope,
        "service.endpoint",
        "Service endpoint revision three",
        "The service listens on port 7070.",
        "compaction-newer-write",
    );
    update.expected_revision = Some(current.revision);
    let newer = write_as(&paths, &agent.agent_id, update).expect("write newer revision");
    review_after_dashboard_auth(&paths, &project.scope, &newer.id, newer.revision)
        .expect("confirm newer revision");
    assert!(matches!(
        apply_compaction_after_dashboard_auth(
            &paths,
            &project.scope,
            &plan.id,
            &plan.expected_hash
        ),
        Err(LkeError::Conflict(_))
    ));
    assert_eq!(
        get(&paths, &project.scope, &current.id)
            .expect("read current")
            .content,
        "The service listens on port 7070."
    );
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn dashboard_audit_feed_is_bounded_and_redacts_metadata() {
    let paths = fixture("audit-feed");
    init(&paths).expect("initialize");
    let mut connection = open(&paths.database()).expect("open database");
    let transaction = connection.transaction().expect("start transaction");
    audit(
        &transaction,
        "personal",
        "fixture_audit_action",
        "fixture-object",
        now().expect("current time"),
        r#"{"secret":"must not be returned"}"#,
    )
    .expect("record audit event");
    transaction.commit().expect("commit audit event");

    let feed = dashboard_audit_events(&paths, Some("personal"), 10).expect("audit feed");
    let events = feed["events"].as_array().expect("events array");
    let event = events
        .iter()
        .find(|event| event["action"] == "fixture_audit_action")
        .expect("fixture audit event");
    assert_eq!(event["object_id"], "fixture-object");
    assert!(event.get("metadata").is_none());
    assert_eq!(feed["metadata_redacted"], true);
    assert!(matches!(
        dashboard_audit_events(&paths, Some("missing-scope"), 10),
        Err(LkeError::NotFound(_))
    ));
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn scope_purge_is_hash_bound_backed_up_and_keeps_master_protected() {
    let paths = fixture("scope-purge");
    init(&paths).expect("initialize");
    write(
        &paths,
        write_input(
            "personal",
            "purge.first",
            "First private fact",
            "Sensitive content for purge test",
            "purge-first",
        ),
    )
    .expect("write first fact");
    let first_preview = scope_purge_preview(&paths, "personal").expect("preview first");
    assert_eq!(first_preview["counts"]["nodes"], 1);
    let expected_first = first_preview["expected_hash"]
        .as_str()
        .expect("first preview hash");
    write(
        &paths,
        write_input(
            "personal",
            "purge.second",
            "Second private fact",
            "Another sensitive fact",
            "purge-second",
        ),
    )
    .expect("write second fact");
    assert!(matches!(
        purge_scope_after_dashboard_auth(
            &paths,
            "personal",
            expected_first,
            "PURGE SCOPE personal"
        ),
        Err(LkeError::Conflict(_))
    ));
    assert!(matches!(
        scope_purge_preview(&paths, "master"),
        Err(LkeError::Conflict(_))
    ));
    let preview = scope_purge_preview(&paths, "personal").expect("fresh preview");
    let expected_hash = preview["expected_hash"].as_str().expect("preview hash");
    assert!(matches!(
        purge_scope_after_dashboard_auth(&paths, "personal", expected_hash, "wrong phrase"),
        Err(LkeError::Input(_))
    ));
    let result =
        purge_scope_after_dashboard_auth(&paths, "personal", expected_hash, "PURGE SCOPE personal")
            .expect("purge scope");
    assert_eq!(result["state"], "purged");
    assert_eq!(result["backup_contains_pre_purge_data"], true);
    assert!(Path::new(result["backup_file"].as_str().expect("backup path")).is_file());
    assert_eq!(
        scope_purge_preview(&paths, "personal").expect("empty preview")["total_records"],
        0
    );
    let _ = std::fs::remove_dir_all(paths.root);
}

fn sample_master_import() -> MasterImportInput {
    MasterImportInput {
        schema_version: 1,
        pack_id: "external-pack".into(),
        version: "1.0.0".into(),
        source_url: "https://example.org/skills".into(),
        upstream_revision: "0123456789abcdef".into(),
        source_path: "skills/debugging/SKILL.md".into(),
        license_identifier: "MIT".into(),
        license_text_sha256: None,
        skills: vec![MasterImportSkill {
            id: "debugging.systematic".into(),
            title: "Systematic debugging".into(),
            description: "Evidence-first debugging checklist".into(),
            content_markdown:
                "# Systematic debugging\n\nReproduce the failure and test one hypothesis at a time."
                    .into(),
        }],
        resources: vec![MasterImportResource {
            skill_id: "debugging.systematic".into(),
            resource_id: "checklist".into(),
            path: "resources/checklist.md".into(),
            media_type: "text/markdown".into(),
            content_text: "# Checklist\n\nCapture the failing command and expected result.".into(),
        }],
    }
}

#[test]
fn legacy_import_manifest_without_resources_still_deserializes_and_hashes() {
    let mut legacy = sample_master_import();
    legacy.resources.clear();

    let serialized = serde_json::to_value(&legacy).expect("serialize legacy shape");
    assert!(serialized.get("resources").is_none());

    let deserialized: MasterImportInput =
        serde_json::from_value(serialized).expect("deserialize old manifest without resources");
    assert!(deserialized.resources.is_empty());
    let canonical = validate_master_import(&deserialized).expect("validate old manifest");
    assert!(!canonical.contains("\"resources\""));
}

#[test]
fn import_preview_is_read_only_and_detects_duplicate_pack_versions() {
    let paths = fixture("import-preview");
    init(&paths).expect("initialize");
    let input = sample_master_import();
    let preview = preview_master_import(&paths, &input).expect("preview");
    assert_eq!(preview["writes_database"], false);
    assert_eq!(preview["executes_content"], false);
    assert_eq!(preview["status"], "would_be_quarantined");
    assert_eq!(preview["resource_count"], 1);
    assert_eq!(preview["resources"][0]["path"], "resources/checklist.md");
    assert_eq!(
        list_master_imports(&paths, 10).expect("empty quarantine")["total"],
        0
    );
    let staged = stage_master_import_after_dashboard_auth(&paths, &input).expect("stage");
    assert_eq!(staged["manifest_sha256"], preview["manifest_sha256"]);
    assert!(matches!(
        preview_master_import(&paths, &input),
        Err(LkeError::Conflict(_))
    ));
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn imported_skill_paths_and_markup_are_rejected_before_quarantine() {
    let paths = fixture("import-path-guard");
    init(&paths).expect("initialize");
    let mut input = sample_master_import();
    input.source_path = "skills/../../outside/SKILL.md".into();
    assert!(matches!(
        stage_master_import_after_dashboard_auth(&paths, &input),
        Err(LkeError::Input(_))
    ));
    input.source_path = "skills/debugging/SKILL.md".into();
    input.skills[0].content_markdown = "<script>alert(1)</script>".into();
    assert!(matches!(
        stage_master_import_after_dashboard_auth(&paths, &input),
        Err(LkeError::Input(_))
    ));
    input.skills[0].content_markdown = "Safe markdown".into();
    input.resources[0].path = "resources/../outside.md".into();
    assert!(matches!(
        stage_master_import_after_dashboard_auth(&paths, &input),
        Err(LkeError::Input(_))
    ));
    input.resources[0].path = "resources/checklist.md".into();
    input.resources[0].media_type = "text/html".into();
    assert!(matches!(
        stage_master_import_after_dashboard_auth(&paths, &input),
        Err(LkeError::Input(_))
    ));
    input.resources[0].media_type = "text/markdown".into();
    input.resources[0].content_text = "x".repeat(MAX_SKILL_RESOURCE_BYTES);
    assert!(validate_master_import(&input).is_ok());
    input.resources[0].content_text = "x".repeat(MAX_SKILL_RESOURCE_BYTES + 1);
    assert!(matches!(
        validate_master_import(&input),
        Err(LkeError::Input(_))
    ));
    input.resources[0].content_text =
        "# Checklist\n\nCapture the failing command and expected result.".into();
    input.skills.push(input.skills[0].clone());
    assert!(matches!(
        stage_master_import_after_dashboard_auth(&paths, &input),
        Err(LkeError::Input(_))
    ));
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn imported_pack_stays_quarantined_until_license_review_and_never_auto_activates() {
    let paths = fixture("import-quarantine");
    init(&paths).expect("initialize");
    let mut input = sample_master_import();
    input.license_identifier = "NOASSERTION".into();
    let staged = stage_master_import_after_dashboard_auth(&paths, &input).expect("quarantine");
    assert_eq!(staged["status"], "quarantined");
    let id = staged["import_id"].as_str().expect("import ID");
    let hash = staged["manifest_sha256"].as_str().expect("hash");
    let detail = get_master_import_after_dashboard_auth(&paths, id).expect("detail");
    assert_eq!(
        detail["manifest"]["skills"].as_array().map(Vec::len),
        Some(1)
    );
    assert!(matches!(
        review_master_import_after_dashboard_auth(
            &paths,
            id,
            hash,
            "approve",
            true,
            Some("Reviewed")
        ),
        Err(LkeError::Input(_))
    ));
    let still_quarantined =
        get_master_import_after_dashboard_auth(&paths, id).expect("unchanged after failed review");
    assert_eq!(still_quarantined["status"], "quarantined");
    let mut corrected = input.clone();
    corrected.license_identifier = "MIT".into();
    let revised = revise_master_import_after_dashboard_auth(&paths, id, hash, &corrected)
        .expect("correct manifest license while quarantined");
    let revised_hash = revised["manifest_sha256"].as_str().expect("revised hash");
    assert_ne!(hash, revised_hash);
    assert!(matches!(
        review_master_import_after_dashboard_auth(&paths, id, hash, "approve", true, None),
        Err(LkeError::Conflict(_))
    ));
    let approved = review_master_import_after_dashboard_auth(
        &paths,
        id,
        revised_hash,
        "approve",
        true,
        Some("Verified the corrected license"),
    )
    .expect("review corrected manifest");
    assert_eq!(approved["status"], "approved_pending_activation");
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn license_approved_import_remains_pending_activation_and_is_hash_bound() {
    let paths = fixture("import-review");
    init(&paths).expect("initialize");
    let staged = stage_master_import_after_dashboard_auth(&paths, &sample_master_import())
        .expect("quarantine");
    let id = staged["import_id"].as_str().expect("import ID");
    let hash = staged["manifest_sha256"].as_str().expect("hash");
    assert!(matches!(
        review_master_import_after_dashboard_auth(
            &paths,
            id,
            &"0".repeat(64),
            "approve",
            true,
            None
        ),
        Err(LkeError::Conflict(_))
    ));
    let approved = review_master_import_after_dashboard_auth(
        &paths,
        id,
        hash,
        "approve",
        true,
        Some("Source and license checked by owner"),
    )
    .expect("owner license review");
    assert_eq!(approved["status"], "approved_pending_activation");
    assert_eq!(approved["active"], false);
    assert_eq!(master_counts(&paths).expect("seed counts").3, 0);
    assert_eq!(
        list_master_imports(&paths, 10).expect("import list")["total"],
        1
    );
    let duplicate = stage_master_import_after_dashboard_auth(&paths, &sample_master_import());
    assert!(matches!(duplicate, Err(LkeError::Conflict(_))));
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn revoked_external_skill_version_cannot_route_or_reactivate() {
    let paths = fixture("import-revoke");
    init(&paths).expect("initialize");
    let staged = stage_master_import_after_dashboard_auth(&paths, &sample_master_import())
        .expect("stage import");
    let import_id = staged["import_id"].as_str().expect("import ID");
    let manifest_hash = staged["manifest_sha256"].as_str().expect("manifest hash");
    review_master_import_after_dashboard_auth(
        &paths,
        import_id,
        manifest_hash,
        "approve",
        true,
        Some("Verified source and license"),
    )
    .expect("review license");
    activate_master_import_after_dashboard_auth(&paths, import_id, manifest_hash)
        .expect("activate import");

    let revoked = revoke_master_import_after_dashboard_auth(&paths, import_id, manifest_hash)
        .expect("revoke version");
    assert_eq!(revoked["status"], "revoked");
    assert_eq!(revoked["active"], false);
    assert_eq!(
        get_master_import_after_dashboard_auth(&paths, import_id).expect("revoked import")["status"],
        "rejected"
    );
    assert!(
        list_active_skills(&paths, None, None, 0, 50)
            .expect("no revoked skills are active")
            .is_empty()
    );
    assert!(matches!(
        activate_master_import_after_dashboard_auth(&paths, import_id, manifest_hash),
        Err(LkeError::Conflict(_))
    ));
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn external_skill_activation_keeps_baseline_and_rolls_back_to_prior_version() {
    let paths = fixture("import-lifecycle");
    init(&paths).expect("initialize");
    let seed_hash = crate::seed::validate_embedded()
        .expect("embedded seed")
        .manifest_sha256;
    approve_bundled_skills_after_dashboard_auth(&paths, &seed_hash)
        .expect("activate reviewed original starter");

    let first = sample_master_import();
    let staged_first = stage_master_import_after_dashboard_auth(&paths, &first).expect("stage v1");
    let first_id = staged_first["import_id"].as_str().expect("v1 import ID");
    let first_hash = staged_first["manifest_sha256"].as_str().expect("v1 hash");
    review_master_import_after_dashboard_auth(
        &paths,
        first_id,
        first_hash,
        "approve",
        true,
        Some("Verified upstream source and MIT license"),
    )
    .expect("review v1 license");
    assert!(matches!(
        activate_master_import_after_dashboard_auth(&paths, first_id, &"0".repeat(64)),
        Err(LkeError::Conflict(_))
    ));
    activate_master_import_after_dashboard_auth(&paths, first_id, first_hash).expect("activate v1");
    assert_eq!(master_counts(&paths).expect("active count").3, 16);
    let inventory = master_skill_inventory(&paths, 50).expect("complete skill inventory");
    assert_eq!(inventory["active_packs"], 2);
    assert_eq!(
        inventory["skills"]
            .as_array()
            .expect("inventory skills")
            .len(),
        16
    );
    assert!(
        inventory["packs"]
            .as_array()
            .expect("pack inventory")
            .iter()
            .any(|pack| pack["pack_id"] == "external-pack" && pack["active"] == true)
    );
    assert!(
        inventory["skills"]
            .as_array()
            .expect("inventory skills")
            .iter()
            .any(|skill| skill["stable_key"] == "external-pack::debugging.systematic")
    );

    let first_page = master_skill_inventory_page(&paths, 0, 1, None).expect("first page");
    let second_page = master_skill_inventory_page(&paths, 1, 1, None).expect("second page");
    assert_eq!(first_page["next_offset"], 1);
    assert_eq!(second_page["offset"], 1);
    assert_ne!(
        first_page["skills"][0]["stable_key"],
        second_page["skills"][0]["stable_key"]
    );
    let filtered =
        master_skill_inventory_page(&paths, 0, 50, Some("evidence-first")).expect("filter");
    assert_eq!(filtered["skill_count"], 1);
    assert_eq!(
        filtered["skills"][0]["stable_key"],
        "external-pack::debugging.systematic"
    );

    let resource_v1 = get_active_skill_resource(
        &paths,
        "external-pack::debugging.systematic",
        "1.0.0",
        "checklist",
    )
    .expect("read explicit active skill resource");
    assert_eq!(resource_v1["media_type"], "text/markdown");
    assert_eq!(resource_v1["execution"], "text_only");
    assert_eq!(
        resource_v1["content"],
        "# Checklist\n\nCapture the failing command and expected result."
    );

    let routed_v1 = route_skills(
        &paths,
        "personal",
        "Debugging a failing MCP test",
        Some("Rust"),
        Some("debug"),
        3,
        8192,
    )
    .expect("route v1");
    let selected_v1 = routed_v1["selected"].as_array().expect("selected skills");
    let imported_v1 = selected_v1
        .iter()
        .find(|skill| skill["key"] == "external-pack::debugging.systematic")
        .expect("external v1 selected");
    assert_eq!(imported_v1["license_state"], "owner_reviewed");
    assert_eq!(imported_v1["license_identifier"], "MIT");

    let mut second = first.clone();
    second.version = "2.0.0".into();
    second.skills[0].content_markdown =
        "# Systematic debugging v2\n\nCapture the failing test and isolate one regression.".into();
    let staged_second =
        stage_master_import_after_dashboard_auth(&paths, &second).expect("stage v2");
    let second_id = staged_second["import_id"].as_str().expect("v2 import ID");
    let second_hash = staged_second["manifest_sha256"].as_str().expect("v2 hash");
    review_master_import_after_dashboard_auth(
        &paths,
        second_id,
        second_hash,
        "approve",
        true,
        Some("Verified new immutable version and license"),
    )
    .expect("review v2 license");
    activate_master_import_after_dashboard_auth(&paths, second_id, second_hash)
        .expect("activate v2");
    assert_eq!(master_counts(&paths).expect("v2 active count").3, 16);
    assert_eq!(
        get_master_import_after_dashboard_auth(&paths, first_id).expect("v1 state")["status"],
        "approved_pending_activation"
    );

    let rollback = rollback_master_import_after_dashboard_auth(&paths, second_id, second_hash)
        .expect("rollback to v1");
    assert_eq!(rollback["active_version"], "1.0.0");
    assert_eq!(
        get_master_import_after_dashboard_auth(&paths, first_id).expect("restored v1")["status"],
        "activated"
    );
    assert_eq!(
        get_master_import_after_dashboard_auth(&paths, second_id).expect("rolled v2")["status"],
        "approved_pending_activation"
    );
    let routed_after_rollback = route_skills(
        &paths,
        "personal",
        "Debugging a failing MCP test",
        Some("Rust"),
        Some("debug"),
        3,
        8192,
    )
    .expect("route after rollback");
    assert!(
        routed_after_rollback["selected"]
            .as_array()
            .expect("selected after rollback")
            .iter()
            .any(|skill| skill["revision"] == "1.0.0")
    );

    let no_prior = rollback_master_import_after_dashboard_auth(&paths, first_id, first_hash)
        .expect("disable first imported version");
    assert_eq!(no_prior["active"], false);
    assert_eq!(master_counts(&paths).expect("starter remains active").3, 15);
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn owner_correction_keeps_history_and_refuses_stale_secret_and_master_writes() {
    let (paths, project, _agent, current) = conflict_setup("owner-correct");
    let correct = |scope: &str, revision: i64, content: &str| {
        correct_memory_after_dashboard_auth(
            &paths,
            scope,
            &current.id,
            revision,
            "Service endpoint",
            content,
            None,
        )
    };
    assert!(matches!(
        correct(&project.scope, current.revision + 1, "Port 9090."),
        Err(LkeError::Conflict(_))
    ));
    assert!(matches!(
        correct(&project.scope, current.revision, "password: hunter2"),
        Err(LkeError::Input(_))
    ));
    assert!(matches!(
        correct("personal", current.revision, "Port 9090."),
        Err(LkeError::NotFound(_))
    ));
    assert!(matches!(
        correct("master", current.revision, "Port 9090."),
        Err(LkeError::NotFound(_))
    ));
    let corrected = correct(&project.scope, current.revision, "Port 9090.").expect("correct");
    assert_eq!(corrected.revision, current.revision + 1);
    assert_eq!(corrected.state, "active");
    let history = node_revisions(&paths, &project.scope, &current.id, 5).expect("history");
    assert!(history.iter().any(|entry| entry.content == current.content));
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn owner_archive_respects_pins_blocks_agent_writes_and_restores_as_draft() {
    let (paths, project, _agent, current) = conflict_setup("owner-archive");
    let archive = || {
        archive_memory_after_dashboard_auth(
            &paths,
            &project.scope,
            &current.id,
            current.revision,
            "obsolete",
        )
    };
    pin_node_after_dashboard_auth(&paths, &project.scope, &current.id, "keep").expect("pin");
    assert!(matches!(archive(), Err(LkeError::Conflict(_))));
    unpin_node_after_dashboard_auth(&paths, &project.scope, &current.id).expect("unpin");
    archive().expect("archive");
    let found = search(&paths, &project.scope, "port", true, 10).expect("search");
    assert!(found.is_empty());
    let mut update = write_input(
        &project.scope,
        "service.endpoint",
        "Service endpoint",
        "The service listens on port 7000.",
        "owner-archive-update",
    );
    update.expected_revision = Some(current.revision);
    assert!(matches!(write(&paths, update), Err(LkeError::Conflict(_))));
    assert!(matches!(
        review_after_dashboard_auth(&paths, &project.scope, &current.id, current.revision),
        Err(LkeError::Conflict(_))
    ));
    restore_memory_after_dashboard_auth(&paths, &project.scope, &current.id, current.revision)
        .expect("restore");
    let restored = get(&paths, &project.scope, &current.id).expect("read restored");
    assert_eq!(restored.state, "draft");
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn owner_lists_are_scoped_literal_and_never_expose_credentials() {
    let (paths, project, agent, current) = conflict_setup("owner-lists");
    let page = owner_list_memories(&paths, &project.scope, "8080", "active", 0, 25).expect("list");
    assert_eq!(page.total, 1);
    assert_eq!(page.memories[0].id, current.id);
    let other = owner_list_memories(&paths, "personal", "8080", "", 0, 25).expect("other scope");
    assert_eq!(other.total, 0);
    let wildcard = owner_list_memories(&paths, &project.scope, "%", "", 0, 25).expect("literal");
    assert_eq!(wildcard.total, 0);
    assert!(owner_list_memories(&paths, &project.scope, "", "superseded", 0, 25).is_err());
    assert!(owner_list_memories(&paths, &project.scope, "", "", 0, 51).is_err());
    let agents = owner_list_agents(&paths, 10).expect("agents");
    let encoded = serde_json::to_string(&agents).expect("encode agents");
    assert!(encoded.contains(&agent.agent_id));
    assert!(!encoded.contains(&agent.token));
    assert!(!encoded.contains(&sha(agent.token.as_bytes())));
    let name = backup_after_dashboard_auth(&paths).expect("backup");
    let backups = owner_list_backups(&paths).expect("backups");
    assert!(backups.backups.iter().any(|file| file.name == name));
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn chat_history_is_scoped_bounded_redacted_and_removed_by_delete_and_purge() {
    let (paths, project, _agent, _current) = conflict_setup("chat-history");
    let slot = begin_chat_exchange(&paths, &project.scope, None, "first question").expect("begin");
    assert!(slot.history.is_empty());
    append_chat_exchange(
        &paths,
        &project.scope,
        &slot.thread_id,
        "first question",
        "password: contoh",
        "claude",
        1,
    )
    .expect("store exchange");
    let messages =
        chat_thread_messages(&paths, &project.scope, &slot.thread_id).expect("read messages");
    assert_eq!(messages.len(), 2);
    assert!(!messages[1].body.contains("contoh"));
    assert!(matches!(
        chat_thread_messages(&paths, "personal", &slot.thread_id),
        Err(LkeError::NotFound(_))
    ));
    assert!(matches!(
        begin_chat_exchange(&paths, "personal", Some(&slot.thread_id), "x"),
        Err(LkeError::NotFound(_))
    ));
    let again = begin_chat_exchange(&paths, &project.scope, Some(&slot.thread_id), "next")
        .expect("continue");
    assert_eq!(again.history.len(), 2);
    discard_empty_chat(&paths, &project.scope, &slot.thread_id).expect("keep non-empty chat");
    assert_eq!(
        list_chat_threads(&paths, &project.scope)
            .expect("list")
            .len(),
        1
    );
    for _ in 1..MAX_CHAT_THREADS {
        begin_chat_exchange(&paths, &project.scope, None, "filler").expect("fill");
    }
    assert!(matches!(
        begin_chat_exchange(&paths, &project.scope, None, "one too many"),
        Err(LkeError::Quota(_))
    ));
    delete_chat_after_dashboard_auth(&paths, &project.scope, &slot.thread_id).expect("delete");
    assert!(matches!(
        append_chat_exchange(
            &paths,
            &project.scope,
            &slot.thread_id,
            "a",
            "b",
            "codex",
            0
        ),
        Err(LkeError::NotFound(_))
    ));
    let preview = scope_purge_preview(&paths, &project.scope).expect("preview");
    assert_eq!(
        preview["counts"]["chat_threads"].as_i64(),
        Some(MAX_CHAT_THREADS - 1)
    );
    purge_scope_after_dashboard_auth(
        &paths,
        &project.scope,
        preview["expected_hash"].as_str().expect("hash"),
        &format!("PURGE SCOPE {}", project.scope),
    )
    .expect("purge");
    assert!(
        list_chat_threads(&paths, &project.scope)
            .expect("list after purge")
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(paths.root);
}

fn routed_keys(paths: &DataPaths, scope: &str, task: &str, task_type: Option<&str>) -> Vec<String> {
    route_skills(paths, scope, task, None, task_type, 8, 8192).expect("route skills")["selected"]
        .as_array()
        .expect("selected array")
        .iter()
        .map(|item| item["key"].as_str().expect("skill key").to_string())
        .collect()
}

fn activate_starter(paths: &DataPaths) {
    let inventory = master_skill_inventory(paths, 50).expect("starter inventory");
    let manifest = inventory["pack"]["manifest_sha256"]
        .as_str()
        .expect("starter manifest");
    approve_bundled_skills_after_dashboard_auth(paths, manifest).expect("activate starter");
}

#[test]
fn skill_routing_matches_triggers_and_stable_keys() {
    let paths = fixture("skill-routing-metadata");
    init(&paths).expect("init");
    let task = "redesign a web dashboard UI";
    assert!(routed_keys(&paths, "personal", task, None).is_empty());
    activate_starter(&paths);

    let selected = routed_keys(&paths, "personal", task, None);
    assert_eq!(
        selected,
        [
            "ui-ux.accessibility",
            "ui-ux.design-tokens",
            "ui-ux.visual-hierarchy"
        ]
    );
    assert_eq!(selected, routed_keys(&paths, "personal", task, None));
    // Trigger only ("unexplained behavior") and stable key only ("workflow", "ai").
    assert!(
        routed_keys(&paths, "personal", "unexplained crash", None)
            .contains(&"workflow.systematic-debugging".to_string())
    );
    assert!(
        routed_keys(&paths, "personal", "ai", None).contains(&"ai.context-budgeting".to_string())
    );
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn skill_routing_ignores_filler_boilerplate_and_task_type_alone() {
    let paths = fixture("skill-routing-unrelated");
    init(&paths).expect("init");
    activate_starter(&paths);
    for task in [
        "bake a chocolate cake",
        "book a new holiday for any of my long weekends",
        "find the original receipt and some guidance",
        "what is the weather in Jakarta",
    ] {
        assert!(
            routed_keys(&paths, "personal", task, None).is_empty(),
            "unrelated task selected skills: {task}"
        );
    }
    for task_type in ["implement", "review", "debug", "design", "test", "plan"] {
        assert!(
            routed_keys(&paths, "personal", "water the garden", Some(task_type)).is_empty(),
            "task type alone selected skills: {task_type}"
        );
    }
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn skill_routing_metadata_matches_respect_state_and_project_exceptions() {
    let paths = fixture("skill-routing-filters");
    init(&paths).expect("init");
    let root = paths.root.join("routing-project");
    std::fs::create_dir_all(&root).expect("create project root");
    let project = project(
        &paths,
        root.to_str().expect("UTF-8 project path"),
        Some("routing-filter-project"),
    )
    .expect("register project");
    activate_starter(&paths);
    write(
        &paths,
        write_input(
            &project.scope,
            "project.ui.policy",
            "Project UI policy",
            "Use the project-specific hierarchy rules.",
            "project-ui-policy",
        ),
    )
    .expect("create project evidence");
    create_project_skill_exception_after_dashboard_auth(
        &paths,
        &project.scope,
        "ui-ux.visual-hierarchy",
        "1.0.0",
        "src/config.rs:10",
        "The project has its own hierarchy rules.",
    )
    .expect("create exception");
    let connection = rusqlite::Connection::open(paths.database()).expect("open database");
    connection
        .execute(
            "UPDATE master_skills SET active=0 WHERE skill_id='ui-ux.design-tokens'",
            [],
        )
        .expect("deactivate one skill");

    let task = "redesign a web dashboard UI";
    assert_eq!(
        routed_keys(&paths, &project.scope, task, None),
        ["ui-ux.accessibility"]
    );
    assert_eq!(
        routed_keys(&paths, "personal", task, None),
        ["ui-ux.accessibility", "ui-ux.visual-hierarchy"]
    );
    connection
        .execute(
            "UPDATE master_skills SET trust_state='review_required'
             WHERE skill_id='ui-ux.accessibility'",
            [],
        )
        .expect("withdraw approval");
    assert!(routed_keys(&paths, &project.scope, task, None).is_empty());
    drop(connection);
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn note_publication_is_explicit_scoped_and_snapshot_based() {
    let paths = fixture("published-notes");
    init(&paths).expect("init");
    let root = paths.root.join("other-project");
    std::fs::create_dir_all(&root).expect("project root");
    let project = project(&paths, root.to_str().expect("path"), Some("other-project"))
        .expect("register project");
    let note = create_note(&paths, "personal", "Plan", "---\nstatus: active\n---\n\nFirst draft", &[])
        .expect("draft");
    assert!(search_published_notes(&paths, "personal", "First", 5).expect("search").is_empty());
    assert_eq!(list_notes_filtered(&paths, "personal", "", Some("status"), Some("active"), 0, 10)
        .expect("property filter").total, 1);
    assert_eq!(list_notes_filtered(&paths, "personal", "", Some("status"), Some("inactive"), 0, 10)
        .expect("property filter").total, 0);
    let published = set_note_published(&paths, "personal", &note.id, note.revision, true)
        .expect("publish").expect("snapshot");
    assert_eq!(published.body, note.body);
    assert_eq!(published.trust, "owner-authored-note-unverified");
    assert!(matches!(get_published_note(&paths, &project.scope, &note.id), Err(LkeError::NotFound(_))));
    let updated = save_note(&paths, "personal", &note.id, note.revision, "Plan", "Changed draft", &[])
        .expect("edit draft");
    assert_eq!(get_published_note(&paths, "personal", &note.id).expect("old snapshot").body, note.body);
    assert!(matches!(set_note_published(&paths, "personal", &note.id, note.revision, true), Err(LkeError::Conflict(_))));
    set_note_published(&paths, "personal", &note.id, updated.revision, true).expect("republish");
    assert_eq!(get_published_note(&paths, "personal", &note.id).expect("new snapshot").body, "Changed draft");
    set_note_archived(&paths, "personal", &note.id, updated.revision, true).expect("archive");
    assert!(matches!(get_published_note(&paths, "personal", &note.id), Err(LkeError::NotFound(_))));
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn recovery_draft_never_publishes_and_requires_owner_action() {
    let paths = fixture("note-recovery");
    init(&paths).expect("init");
    let note = create_note(&paths, "personal", "Draft", "Saved", &[]).expect("draft");
    save_note_recovery(&paths, "personal", &note.id, Some(note.revision), "Draft", "Unsaved", &[])
        .expect("recovery");
    assert_eq!(get_note_recovery(&paths, "personal", &note.id).expect("read").expect("recovery").body, "Unsaved");
    assert_eq!(note_detail(&paths, "personal", &note.id).expect("canonical").note.body, "Saved");
    assert!(search_published_notes(&paths, "personal", "Unsaved", 5).expect("search").is_empty());
    clear_note_recovery(&paths, "personal", &note.id, Some(("Draft", "different", &[]))).expect("guarded clear");
    assert!(get_note_recovery(&paths, "personal", &note.id).expect("still exists").is_some());
    clear_note_recovery(&paths, "personal", &note.id, Some(("Draft", "Unsaved", &[]))).expect("clear");
    assert!(get_note_recovery(&paths, "personal", &note.id).expect("removed").is_none());
    let _ = std::fs::remove_dir_all(paths.root);
}

#[test]
fn project_inbox_requires_explicit_promotion_and_context_publication() {
    let paths=fixture("project-workflow"); init(&paths).expect("init");
    let root=paths.root.join("workflow-project"); std::fs::create_dir_all(&root).expect("root");
    let registered=project(&paths,root.to_str().expect("path"),Some("workflow")).expect("project");
    let scope=&registered.scope;
    assert!(matches!(capture_inbox(&paths,"personal","Private","Text",""),Err(LkeError::Input(_))));
    let captured=capture_inbox(&paths,scope,"QRIS fee","Charge end customer","meeting:2026-12-04").expect("capture");
    assert!(get_active_context_pack(&paths,scope).expect("pack").is_none());
    assert!(list_work_items(&paths,scope).expect("items").is_empty());
    let decision=promote_inbox(&paths,scope,&captured.id,"decision").expect("promote");
    let task=create_task_for_decision(&paths,scope,&decision.id,"Update payment","Implement fee").expect("task");
    assert_eq!(task.linked_decision_id.as_deref(),Some(decision.id.as_str()));
    assert_eq!(decision.source_inbox_id.as_deref(),Some(captured.id.as_str()));
    assert!(list_inbox(&paths,scope).expect("inbox").is_empty());
    assert!(matches!(promote_inbox(&paths,scope,&captured.id,"task"),Err(LkeError::Conflict(_))));
    let selection=[ContextSelection{kind:"work".into(),id:decision.id.clone()}];
    let preview=preview_context_pack(&paths,scope,"FDI handover",&selection).expect("preview");
    assert!(matches!(publish_context_pack(&paths,scope,"FDI handover",&selection,"stale"),Err(LkeError::Conflict(_))));
    let second=update_work_item(&paths,scope,&decision.id,decision.revision,"QRIS fee","Adjusted decision","active").expect("changed after preview");
    assert!(matches!(publish_context_pack(&paths,scope,"FDI handover",&selection,&preview.expected_hash),Err(LkeError::Conflict(_))));
    let refreshed=preview_context_pack(&paths,scope,"FDI handover",&selection).expect("fresh preview");
    let pack=publish_context_pack(&paths,scope,"FDI handover",&selection,&refreshed.expected_hash).expect("publish");
    assert_eq!(pack.items[0].body,"Adjusted decision");
    let other_root=paths.root.join("second-workflow-project"); std::fs::create_dir_all(&other_root).expect("other root");
    let other=project(&paths,other_root.to_str().expect("other path"),Some("other-workflow")).expect("other project");
    assert!(get_active_context_pack(&paths,&other.scope).expect("other scope").is_none());
    assert!(matches!(preview_context_pack(&paths,&other.scope,"Other",&selection),Err(LkeError::NotFound(_))));
    assert!(matches!(get_active_context_pack(&paths,"personal"),Err(LkeError::Input(_))));
    let newer=update_work_item(&paths,scope,&decision.id,second.revision,"QRIS fee","Updated decision","active").expect("update");
    assert_eq!(pack.items[0].body,"Adjusted decision");
    assert_eq!(get_active_context_pack(&paths,scope).expect("snapshot").expect("pack").items[0].body,"Adjusted decision");
    assert!(matches!(update_work_item(&paths,scope,&decision.id,decision.revision,"QRIS fee","stale","active"),Err(LkeError::Conflict(_))));
    assert_eq!(newer.revision,decision.revision+2);
    revoke_context_pack(&paths,scope,pack.revision).expect("revoke");
    assert!(get_active_context_pack(&paths,scope).expect("revoked").is_none());
    let _=std::fs::remove_dir_all(paths.root);
}

#[test]
fn context_pack_withdraws_if_source_note_is_unpublished() {
    let paths=fixture("context-note-withdraw"); init(&paths).expect("init");
    let root=paths.root.join("workflow-project"); std::fs::create_dir_all(&root).expect("root");
    let registered=project(&paths,root.to_str().expect("path"),Some("workflow")).expect("project");
    let scope=&registered.scope;
    let note=create_note(&paths,scope,"Meeting","Decision details",&[]).expect("note");
    set_note_published(&paths,scope,&note.id,note.revision,true).expect("publish note");
    let selection=[ContextSelection{kind:"note".into(),id:note.id.clone()}];
    let preview=preview_context_pack(&paths,scope,"Handover",&selection).expect("preview");
    publish_context_pack(&paths,scope,"Handover",&selection,&preview.expected_hash).expect("pack");
    set_note_published(&paths,scope,&note.id,note.revision,false).expect("unpublish note");
    assert!(get_active_context_pack(&paths,scope).expect("withdrawn").is_none());
    let _=std::fs::remove_dir_all(paths.root);
}
