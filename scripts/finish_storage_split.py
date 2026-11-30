#!/usr/bin/env python3
"""Finish the storage module split: mod.rs, tests, path fixes, cleanup."""
from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "src"
STORAGE = SRC / "storage"
MONO = SRC / "storage.rs"


def main() -> None:
    # Fix migration include paths (src/storage/*.rs -> ../../migrations)
    db = STORAGE / "db.rs"
    db.write_text(
        db.read_text(encoding="utf-8").replace(
            'include_str!("../migrations/',
            'include_str!("../../migrations/',
        ),
        encoding="utf-8",
    )

    # types.rs needs PathBuf + move MasterHit here later
    types = STORAGE / "types.rs"
    types_text = types.read_text(encoding="utf-8")
    if "use std::path::PathBuf" not in types_text:
        types_text = "use std::path::PathBuf;\nuse serde::{Deserialize, Serialize};\n\n" + types_text.replace(
            "use serde::{Deserialize, Serialize};\n\n", ""
        )
    # Make private type aliases pub(crate)
    types_text = types_text.replace(
        "type HandoverRow =", "pub(crate) type HandoverRow ="
    )
    types.write_text(types_text, encoding="utf-8")

    # Move MasterHit from memory.rs into types.rs if present
    memory = STORAGE / "memory.rs"
    mem_text = memory.read_text(encoding="utf-8")
    m = re.search(
        r"\n#\[derive\(Debug, Serialize, Deserialize\)\]\npub struct MasterHit \{.*?\n\}\n",
        mem_text,
        re.S,
    )
    if m:
        hit = m.group(0)
        mem_text = mem_text.replace(hit, "\n")
        memory.write_text(mem_text, encoding="utf-8")
        types_text = types.read_text(encoding="utf-8")
        if "pub struct MasterHit" not in types_text:
            types.write_text(types_text.rstrip() + "\n" + hit, encoding="utf-8")

    # Drop duplicate remove_sqlite_files from master.rs
    master = STORAGE / "master.rs"
    master_text = master.read_text(encoding="utf-8")
    master_text = re.sub(
        r"\npub\(crate\) fn remove_sqlite_files\(path: &Path\) \{.*?\n\}\n",
        "\n",
        master_text,
        count=1,
        flags=re.S,
    )
    master.write_text(master_text, encoding="utf-8")

    # Expand common helper imports used across modules
    helper_imports = """use super::db::{
    audit, canonical_root, check_idempotency_quota, check_quota, ensure_agent_grant_tx,
    idempotency_replay, idempotency_store, migrate, now, open, safe_evidence_ref, sensitive, sha,
    validate_idempotency_key, validate_session_actor_scope, validate_session_metadata,
    validate_session_summary, LATEST_SCHEMA_VERSION, MIGRATIONS,
};
"""
    for name in [
        "access.rs",
        "bootstrap.rs",
        "sessions.rs",
        "lifecycle.rs",
        "graph.rs",
        "memory.rs",
        "retrieval.rs",
        "master.rs",
        "ops.rs",
    ]:
        path = STORAGE / name
        text = path.read_text(encoding="utf-8")
        text = re.sub(
            r"use super::db::\{.*?\};\n",
            helper_imports,
            text,
            count=1,
            flags=re.S,
        )
        # bootstrap/ops need validate_database cross-import
        path.write_text(text, encoding="utf-8")

    # ops.rs: import validate_database from bootstrap; remove unused
    ops = STORAGE / "ops.rs"
    ops_text = ops.read_text(encoding="utf-8")
    if "use super::bootstrap::validate_database" not in ops_text:
        ops_text = ops_text.replace(
            "use super::types::*;\n",
            "use super::bootstrap::validate_database;\nuse super::types::*;\n",
        )
    ops.write_text(ops_text, encoding="utf-8")

    # memory.rs may call upsert_embedding_for_memory from retrieval
    mem_text = memory.read_text(encoding="utf-8")
    if "upsert_embedding_for_memory" in mem_text and "use super::retrieval::" not in mem_text:
        mem_text = mem_text.replace(
            "use super::types::*;\n",
            "use super::retrieval::upsert_embedding_for_memory;\nuse super::types::*;\n",
        )
        memory.write_text(mem_text, encoding="utf-8")

    # sessions need validate_* already in helper_imports
    # graph may need resolve from memory for redirects in merge? check later via cargo

    # Extract tests from monolith
    if MONO.exists():
        mono = MONO.read_text(encoding="utf-8")
        idx = mono.find("#[cfg(test)]\nmod tests {")
        if idx < 0:
            raise SystemExit("tests module not found in storage.rs")
        body = mono[idx + len("#[cfg(test)]\nmod tests {") :]
        # strip final closing brace of mod tests
        body = body.rstrip()
        if body.endswith("}"):
            body = body[:-1]
        (STORAGE / "tests.rs").write_text("use super::*;\n\n" + body.lstrip() + "\n", encoding="utf-8")
        MONO.unlink()
        print("extracted tests and removed storage.rs")
    elif not (STORAGE / "tests.rs").exists():
        (STORAGE / "tests.rs").write_text("use super::*;\n", encoding="utf-8")

    mod_rs = """//! SQLite-backed storage and domain operations.
//!
//! Public callers keep using `crate::storage::...` through re-exports.

mod access;
mod bootstrap;
mod db;
mod graph;
mod lifecycle;
mod master;
mod memory;
mod ops;
mod retrieval;
mod sessions;
mod types;

#[cfg(test)]
mod tests;

pub use access::*;
pub use bootstrap::*;
pub use graph::*;
pub use lifecycle::*;
pub use master::*;
pub use memory::*;
pub use ops::*;
pub use retrieval::*;
pub use sessions::*;
pub use types::*;
"""
    (STORAGE / "mod.rs").write_text(mod_rs, encoding="utf-8")
    print("wrote storage/mod.rs")
    print("modules:", sorted(p.name for p in STORAGE.glob("*.rs")))


if __name__ == "__main__":
    main()
