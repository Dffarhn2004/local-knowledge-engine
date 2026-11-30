# Portable graph export and import

LKE graph bundles are versioned, text-only JSON files for transferring Personal or Project memory graphs.

## Transfer workflow

Run LKE initialization first. Export writes a new file and refuses to replace an existing path:

```powershell
cargo run --locked -- graph export personal .\personal.lke-graph.json
```

Review an import against an existing Personal or Project scope:

```powershell
$targetScopeId = "paste-target-scope-id-from-project-list"
cargo run --locked -- graph import $targetScopeId .\personal.lke-graph.json --dry-run
```

The preview reports node, revision, edge, evidence, and open-conflict counts. It also lists canonical-key collisions and capacity problems. The plan must report `"can_apply": true` before applying. It also sets `"requires_owner_review": true`; imported claims are not trusted automatically.

```powershell
cargo run --locked -- graph import $targetScopeId .\personal.lke-graph.json --apply
```

The apply step repeats validation and collision checks inside a write transaction, creates and verifies a full database backup, then imports all records atomically. If the target changed since the preview, the transaction aborts. Node, edge, and evidence IDs are regenerated; graph links and revision histories are retained.

## Bundle contents

Schema version 1 uses the `lke.portable-graph` format. It contains:

- Node IDs used only to link records in the bundle, canonical keys, types, and creation times.
- All revisions, their text, source state and verification status, content SHA-256, and evidence references.
- Edges, relations, and their evidence references.
- Open project conflict candidates so imported disputed nodes remain resolvable.

The bundle does not contain the Master registry, agents or credentials, project paths and aliases, sessions, checkpoints, audit logs, feedback, pins, or pending maintenance plans. It contains no executable files or activation instructions. Imported content remains text in the memory database.

## Import trust rule

An import is treated as untrusted input even when it came from another LKE installation. Every imported revision is stored as `observed`; a current revision marked `active` in the bundle is stored as `draft`. Open conflict records remain disputed and can be resolved in the target Project scope. Database creation timestamps are rebased to the local import time so an untrusted bundle cannot move records outside the target's retention window. Review draft memories in the owner dashboard before relying on them as active knowledge.

## Validation and limits

The importer rejects unknown JSON fields, unsupported format versions, invalid relationships, missing endpoints, bad content hashes, secret-like or unsafe evidence references, malformed open conflicts, and duplicate IDs, keys, or edges. Import is additive: an existing canonical key is reported as a collision and blocks the whole import. Nothing is silently merged or overwritten.

Bundles are limited to 64 MiB, 20,000 nodes, 40,000 edges, 100,000 revisions, 200,000 evidence references, and 100,000 open conflicts. The target scope also remains subject to its existing storage quota and 20,000-node limit. Master is excluded as an export source and import destination.

On Unix, exported files are created with owner-only permissions. The export command never overwrites an existing file. Import files are read as data and their contents are never executed.
