# Deferred validation matrix

Snapshot date: 2026-11-30  
Current branch: codex/phase-0-bootstrap  
Current snapshot HEAD: ef8b6f5e2978814a516ae6936bc9450aa19d2bb5

## Current evidence boundary

The broad passing CI run recorded in docs/PROGRESS.md is run 46347828193 on commit e6ab871c512e8fd5cd34c8d3d5e431ebf02751fe. It predates the current branch head and the latest capture, similarity review, and graph-merge-undo changes. Do not transfer that pass result to current HEAD.

The owner asked that builds, tests, and verification be skipped while coding continues. Therefore every current-head check below is NOT RUN unless a newer exact result is added to docs/PROGRESS.md.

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
- Exercise edge/evidence count caps, 4 MiB snapshot cap, 100-active-undo cap, and snapshot clearing after successful undo.
- Purge a scope with available and completed undo records; validate FK-safe deletion and purge preview counts.

### Capture CLI and handover

- Exercise template creation and refusal to overwrite an existing file.
- Exercise start, first checkpoint at sequence 0, next checkpoint, partial end, and complete end.
- Verify missing environment variable, invalid variable name, missing read/write grant, wrong scope, stale sequence, retry with same idempotency key, and reused key with changed body.
- Verify summary file byte cap, symlink refusal, invalid JSON, unsupported fields, secret-like values, and no summary/token leakage in CLI output.
- Verify handover list ordering, 1–50 limit, read-grant enforcement, and isolation between scopes and agents.

### Similarity candidate review

- Verify only the selected Personal/Project scope is searched; Master is refused.
- Verify at most 250 nodes are scanned and at most 50 candidates returned.
- Verify archived, redirected, conflicted, and pending-compaction nodes are excluded.
- Verify exact duplicates do not appear and candidate ordering is stable for equal scores.
- Confirm output is read-only, excerpts are bounded, Unicode and Indonesian text tokenize safely, and dashboard renders text as text.
- Record false-positive and false-negative behavior; this heuristic is not an embedding.

## Platform, client, and operations — NOT RUN on current head

- Run the packaged Windows smoke script from an artifact built from the current commit.
- Build and launch on the target Windows laptop; verify LocalAppData permissions and second-instance behavior.
- Perform backup, restore-to-scratch, corruption detection, and a real restore drill using synthetic data.
- Configure Cursor, Codex CLI, and Claude Code with test credentials; verify initialize, tool discovery, scoped read/write, revoke, reconnect, and session handover.
- Test any client-specific capture hook only after its config is reviewed and installed manually.
- Run bounded performance and soak measurements on representative local data; record OS, CPU, RAM, disk, power state, commit, fixture hash, and response sizes.
- Review security headers, CSRF, scope isolation, secret redaction, backup retention, and model-offline behavior.
- Build the Windows ZIP, validate its checksum, confirm it contains current docs/scripts/binary, and record expiry.

## Acceptance rule

A row becomes PASS only when the exact current commit and evidence are recorded. A source change, old CI run, code inspection, generated example, or planned command is not a validation result.
