# Deferred validation matrix

Snapshot date: 2026-12-01  
Current branch: main  
Note: `codex/phase-0-bootstrap` was merged; continue validation against `main`.

## Current evidence boundary

The broad passing CI run recorded in docs/PROGRESS.md is run 46347828193 on commit e6ab871c512e8fd5cd34c8d3d5e431ebf02751fe. It predates current `main` and the latest capture hooks, semantic reviews, maintenance jobs, embeddings, similarity review, graph-merge-undo, and Q0 hardening changes. Do not transfer that pass result to current HEAD.

Local compile-only evidence on the modular tree: `CARGO_TARGET_DIR=./target cargo check --locked` exit 0 (0 warnings). Full fmt/clippy/test/CI remain NOT RUN unless a newer exact result is added to docs/PROGRESS.md.

## Rust and supply-chain gates — deferred

Run only after the owner ends the blind-code phase:

~~~sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
cargo audit
cargo deny check
~~~

Record each command and exit code. Do not turn a missing tool or platform into a pass.

## Feature-specific checks for latest code — NOT RUN

### Migration v15 and exact graph-merge undo

- Initialize a new database at the current schema.
- Upgrade a v14 database and verify integrity and migration checksum behavior.
- Merge an exact duplicate with edges, edge evidence, revision evidence, and pins on both nodes.
- Undo and compare the restored graph to the pre-merge fixture.
- Verify a verified pre-undo backup exists and an audit entry is recorded.
- Try stale hash, wrong confirmation, wrong scope, Master scope, missing redirect, and repeated undo; each must refuse safely.
- Change a target revision, pin, edge, or evidence link after merge and verify undo refuses without mutation.
- Mutate a revision title, content hash, or verification class after merge and verify undo refuses without mutation.
- Add or remove a revision after merge and verify the revision-count guard refuses undo.
- Exercise edge/evidence count caps, 4 MiB snapshot cap, 100-active-undo cap, and snapshot clearing after successful undo.
- Purge a scope with available and completed undo records; validate FK-safe deletion and purge preview counts.

### Capture CLI and handover

- Exercise template creation and refusal to overwrite an existing file.
- Exercise start, first checkpoint at sequence 0, next checkpoint, partial end, and complete end.
- Verify missing environment variable, invalid variable name, missing read/write grant, wrong scope, stale sequence, retry with same idempotency key, and reused key with changed body.
- Verify summary file byte cap, symlink refusal, invalid JSON, unsupported fields, secret-like values, and no summary/token leakage in CLI output for `start`/`checkpoint`/`end`.
- Confirm invalid summary JSON errors are generic and do not echo file contents.
- Verify `handover`/`handovers` require read grants, print validated summary JSON only, and stay scoped.
- Verify handover list ordering, 1–50 limit, and isolation between scopes and agents.

### Optional embeddings and hybrid search (FR-13)

- Run `lke init` and confirm schema version 16 / migration checksum.
- `lke model status` with no pack installed reports lexical default and `network_download=false`.
- `lke model pack-create` then `install` validates hash/license/dimensions and refuses symlinks, oversized packs, and hash mismatch.
- Activate reports disk/memory cost; search without reindex remains safe; `reindex` batches <=100 and stays scope-bound.
- With an active model, hybrid mode returns fused hits; deactivate returns lexical-only.
- Corrupt weights, incompatible dimensions, Master scope search/reindex, and path escape under models/ must refuse safely.
- Confirm no outbound network is used for pack create/install/activate/search.

### Similarity candidate review

- Verify only the selected Personal/Project scope is searched; Master is refused.
- Verify at most 250 nodes are scanned and at most 50 candidates returned.
- Verify archived, redirected, conflicted, pending-compaction, and open-semantic-review nodes are excluded.
- Verify exact duplicates do not appear and candidate ordering is stable for equal scores.
- Confirm API fields `read_only=true` and `auto_merge=false`, excerpts are bounded, shared tokens / basis explain why a pair was surfaced, and dashboard labels remain heuristic/read-only.
- Confirm similarity has no direct merge action; only “Open owner review”.
- Record false-positive and false-negative behavior; this heuristic is not an embedding.

### Client capture hooks (FR-14)

- Install each adapter manually from `adapters/` using documented env vars; uninstall cleanly; confirm no-hook CLI fallback still works.
- Confirm hook stdin schemas for Cursor/Codex/Claude start/checkpoint/end boundaries; never open `transcript_path`.
- Confirm credentials only via named env var; refuse multi-write-scope credentials; stable idempotency across retries.
- Confirm missing summary skips checkpoint/end; cadence defers by time/size; no background harvester process exists.

### Semantic review (FR-15)

- Open a review from a similarity candidate; bind revisions + stale hash.
- Resolve keep_both without graph rewrite; mark_contradiction marks both disputed and creates `contradicts` with evidence after backup.
- Author merged assertion creates a new draft decision with `derived_from` edges; originals and pins remain.
- Stale hash / intervening edits refuse safely; Master scope refused; open queue capped at 50.

### Maintenance jobs (FR-16)

- `inventory` / `noop_probe` / `retention_apply` are owner-triggered only; no boot/background starter.
- Resource policy defers on battery/low-memory/high-load/busy DB (and `LKE_RESOURCE_DEFER` / run markers); one-shot override works.
- Cancel before run and during batched `noop_probe` / retention loops; history/queue bounds hold; failed jobs record sanitized errors.

## Platform, client, and operations — NOT RUN on current head

- Run the packaged Windows smoke script from an artifact built from the current commit.
- Build and launch on the target Windows laptop; verify LocalAppData permissions and second-instance behavior.
- Perform backup, restore-to-scratch, corruption detection, and a real restore drill using synthetic data.
- Configure Cursor, Codex CLI, and Claude Code with test credentials; verify initialize, tool discovery, scoped read/write, revoke, reconnect, and session handover.
- Test any client-specific capture hook only after its config is reviewed and installed manually.
- Run bounded performance and soak measurements on representative local data; record OS, CPU, RAM, disk, power state, commit, fixture hash, and response sizes.
- Verify automatic session bootstrap on the exact loopback origin, rejection of cross-site session bootstrap, CSRF-protected mutations, scope isolation, secret redaction, backup retention, and model-offline behavior. Confirm dashboard token entry is absent and same-user local process access is documented.
- Build the Windows ZIP, validate its checksum, confirm it contains current docs/scripts/binary, and record expiry.

## Acceptance rule

A row becomes PASS only when the exact current commit and evidence are recorded. A source change, old CI run, code inspection, generated example, or planned command is not a validation result.
