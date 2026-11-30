# External skill import and review

External skill packs are imported through the authenticated local owner dashboard. The import path accepts one JSON manifest containing bounded Markdown text. It does not download the listed URL, unpack archives, read arbitrary filesystem paths, or execute scripts.

## Owner workflow

1. Paste the complete manifest into **External skill quarantine**.
2. Choose **Validate without storing**. This endpoint validates format, lengths, path, hash, quota, source URL syntax, license candidate, and duplicate pack version. It does not write a database row.
3. Compare the preview with the source you reviewed. Choose **Stage in quarantine** only for the exact text that was validated.
4. Inspect the stored manifest in the quarantine list. Confirm the upstream revision and the license terms for the exact contents.
5. Record the license review. Approval changes the status only to `approved_pending_activation`; it does not make the content available to agents.
6. Activate the exact manifest hash as a separate action. Activation creates an immutable external pack version with namespaced skill IDs and `text_only` execution. The owner can later activate a reviewed version or roll back the active version.
7. Rollback restores the latest earlier installed version of that pack when one exists. If no earlier installed version exists, the imported version is disabled. A version marked rolled back is not silently reconsidered as the previous version on a later rollback.
8. Revoke an installed external version when its source or license must no longer be used. Revocation immediately removes its skills from routing, marks the exact version rejected/revoked, and cannot be undone through import activation. Other approved versions require their own explicit review and activation.

Every mutating dashboard request requires the owner session and CSRF token. Review and activation are bound to the canonical manifest SHA-256. While a manifest is still quarantined, the owner may correct it with the expected old hash; this replaces the staged text, clears any previous review, records both hashes in audit, and requires fresh inspection and license review.

## Export an active skill in Agent Skills format

Use `lke skill list` to find active skill keys, then export one owner-approved skill:

```powershell
lke skill export "<active-skill-key>" .\agent-skills
lke skill export-all .\\agent-skills
```

The output parent may be created if needed. LKE creates a new skill directory whose name matches the required frontmatter `name`, and refuses to overwrite an existing directory. The generated `SKILL.md` contains YAML frontmatter, the skill instructions, and LKE provenance in string-valued `metadata`. Stored text resources are included under their validated `resources/`, `references/`, or `assets/` paths after size and SHA-256 checks.

Use `lke skill export-all .\\agent-skills` to write the complete active, owner-approved inventory under a chosen output parent. It preflights all exports, stops before writing if any target exists, and is capped at 500 skills and 25 MiB.

LKE only exports active, owner-approved skills. It exports text content and never creates or executes scripts or binaries. It includes a license field only when the active skill has an explicit license identifier; an undecided license is not replaced with an invented grant. A skill with a description longer than 1024 characters is rejected because it cannot meet the Agent Skills frontmatter limit without changing its metadata.

To convert a repository folder containing several skill directories, use the batch command:

```powershell
lke skill manifests .\skills my-repo 1.0.0 "https://github.com/owner/repo/tree/<commit>/skills" "<commit>" MIT .\manifests
```

The batch folder must contain only direct skill directories, each named to match its `SKILL.md` frontmatter. A batch is capped at 20 skills. LKE validates and converts every directory before writing any output, then creates a new `<pack-id-prefix>-<version>-manifests` directory containing one JSON manifest per skill. The generated pack IDs are `<pack-id-prefix>-<skill-name>`, preserving a separate source path and review decision per skill. Existing output directories are never overwritten. Run `lke skill preview-batch .\manifests\my-repo-1.0.0-manifests` to validate the complete set against current duplicate checks and aggregate quarantine capacity. This is read-only. Stage and review each manifest separately through the owner dashboard; batch generation and preview do not stage or activate anything.

Before generating files, audit a batch folder without writing manifests or persisting skill text:

```powershell
lke skill inspect-folder .\\skills my-repo 1.0.0 "https://github.com/owner/repo/tree/<commit>/skills" "<commit>" MIT
```

The report lists every valid skill and resource path with byte counts, and returns a per-directory error for invalid skills so one issue does not hide the rest of the batch. It excludes instruction and resource contents. This checks the same converter rules and provenance fields used by `lke skill manifests`; it does not check current quarantine duplicates or quota. Follow it with `lke skill manifests` and `lke skill preview-batch` when the folder is ready. If some folders need changes and you want to prepare the others now, use `lke skill manifests-valid-only` with the same provenance arguments plus an output parent. It writes one manifest for each valid folder and a `REPORT.json` listing the skipped directories and validation errors. The report contains no skill text; generated manifests contain the validated text and are local files only. This never stages or activates them. It creates a new `agent-skills-manifests` directory and refuses to overwrite an existing one, so use a fresh output parent for another run. Review the report, then run `lke skill preview-batch .\\manifests\\agent-skills-manifests\\manifests` on the nested `manifests/` directory before dashboard submission; the `REPORT.json` stays beside it and is not treated as a manifest.


To prepare a local folder for the existing quarantine flow, use:

```powershell
lke skill manifest .\skills\my-skill my-skill-pack 1.0.0 "https://github.com/owner/repo/tree/<commit>/my-skill" "<commit>" MIT .\manifest.json
lke skill preview .\manifest.json
```

Arguments are the skill directory, pack ID, version, upstream HTTPS URL, pinned upstream revision, reviewed license identifier, and a new output JSON file. An optional final argument is the SHA-256 of the license text reviewed for a `LicenseRef-...` identifier. If `SKILL.md` already declares `license`, it must match the supplied identifier. The source URL and revision are recorded only; LKE does not fetch them. After `lke init`, `lke skill preview <manifest.json>` validates the manifest and current quota without staging it. The output file is still not staged or activated: inspect it, then submit it in the owner dashboard quarantine flow. Before staging a new pack version, run `lke skill diff .\manifest.json` to compare it with the currently active version of that external pack. The report is read-only and includes added, changed, unchanged, and removed skills/resources, plus source revision, source path, and license metadata changes when an active imported version exists. The quarantine card provides the same comparison through **Compare with active version**.


The converter fails closed on unsupported content. Its frontmatter profile supports plain or quoted `name` and `description`, optional scalar `license`, `compatibility`, and `allowed-tools`, common `|`/`>` block scalar forms with `+`/`-` chomping and an optional indentation digit, and a simple two-space `metadata` string map. It does not accept nested metadata or unknown frontmatter keys. The directory name must match the required Agent Skills `name`; this converter currently accepts ASCII lowercase letters, digits, and single hyphens. The directory may contain `SKILL.md` and optional `resources/`, `references/`, or `assets/` directories; resource symlinks, scripts, binaries, images, and unsupported file types are rejected. Markdown, TXT, JSON, CSV, YAML, YML, and TOML text resources are included, with at most 100 files and 200 total filesystem entries across those folders. This constrained converter does not directly ingest every valid Agent Skills layout.


## Manifest v1

The exact schema is visible in the synthetic [external-skill-pack-v1.json](examples/external-skill-pack-v1.json).

- `schema_version` is `1`.
- `pack_id` and `version` use bounded ASCII identifiers.
- `source_url` must be an HTTPS URL. LKE records it but makes no network request.
- `upstream_revision` pins the reviewed source revision.
- `source_path` is a normalized relative Markdown path; absolute paths, drive prefixes, backslashes, empty components, `.`, and `..` are rejected.
- `license_identifier` and optional `license_text_sha256` record the license basis. A syntactically unknown license, `NOASSERTION`, or `LicenseRef` without a text hash cannot be approved.
- Each skill has a unique ID, title, description, and `content_markdown`. Optional `resources` contain inline, non-empty UTF-8 text records with `skill_id`, `resource_id`, a normalized `resources/`, `references/`, or `assets/` relative `path`, a matching `media_type`, and `content_text`. Resource skill IDs must refer to a skill in the same manifest. The path is provenance only and is never opened.

Limits: 20 skills per pack, 32 KiB Markdown per skill, 12 KiB per resource, 220 KiB combined skill and resource text, 100 resources per manifest, 256 KiB serialized manifest/request, 100 staged imports, and 25 MiB aggregate quarantine content. Resource paths must stay under `resources/`, `references/`, or `assets/`; supported extensions/media types are `.md`/`text/markdown`, `.txt`/`text/plain`, `.json`/`application/json`, and `.csv`/`text/csv`, and `.yaml`/`.yml`/`.toml` as `text/plain`. JSON resources must parse. Archives, binary resources, executable files, filesystem reads, and upstream fetches are not supported. Resources are stored as text-only records and are returned only for active owner-approved skill revisions.

License syntax validation is not a legal determination. The owner must check the source, exact revision, per-file license, attribution obligations, and content before marking the license reviewed. Content remains untrusted advisory text after activation; owner approval never makes it executable or higher-authority policy.

## API

All routes are local owner-dashboard routes under `/api/v1/skills/imports`:

| Method | Path | Effect |
|---|---|---|
| POST | `/preview` | Read-only validation and manifest hash |
| POST | `/` | Create a quarantined record |
| GET | `/?limit=20` | Bounded metadata list |
| GET | `/{import_id}` | Owner-only full manifest detail |
| PUT | `/{import_id}/manifest` | Correct a still-quarantined manifest with old-hash CAS; clears prior review |
| POST | `/{import_id}/review` | Approve license review or reject, with expected hash |
| POST | `/{import_id}/activate` | Activate an approved exact version |
| POST | `/{import_id}/rollback` | Restore an earlier installed version or disable it |
| POST | `/{import_id}/revoke` | Permanently revoke this exact installed external version; removes it from routing |

The database keeps quarantined/rejected manifest text bounded and the audit log stores hashes and decisions, not the full imported content. Imported text is not exposed through MCP until activation.
