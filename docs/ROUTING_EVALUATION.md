# Routing evaluation

Use a local JSON fixture to measure deterministic skill routing against labeled tasks. The evaluator does not save fixture cases or evaluation results. It uses the current active skill registry, project exceptions, feedback signals, and the standard 4-skill / 4 KiB routing limits.

## Run

```powershell
cargo run --locked -- skill evaluate .\routing-evaluation.json
```

For a repeatable Windows run, use the collector after building or downloading `lke.exe`:

```powershell
.\scripts\benchmark-routing.ps1 -FixturePath .\routing-evaluation.json -LkeExecutable .\target\release\lke.exe -Repeats 5 -OutputPath .\routing-benchmark.json
```

It records one summary per process run, fixture and executable SHA-256 hashes, Windows/CPU/RAM/disk/power metadata when available, routing quality, in-process route latency, and total process wall time. It writes only aggregate evaluation output and refuses to overwrite the output file. The fixture remains local; task text is not copied into the report. Running this script is still required to produce measured results.

The fixture scope must be `personal` or a registered project scope. Case IDs must be unique. Keep task descriptions representative of requests you actually want the router to handle; raw task text is read locally and is not included in the report.

Use `lke skill list` to copy active stable keys into `expected_skills`. Inactive or unknown keys are reported as unavailable and count as retrieval misses.

## Fixture schema

```json
{
  "schema_version": 1,
  "scope_id": "personal",
  "cases": [
    {
      "id": "rust-api-debug",
      "task": "Find why a Rust API handler returns a stale value after an update.",
      "stack": "Rust, SQLite",
      "task_type": "debug",
      "expected_skills": ["engineering.rust-debugging"]
    }
  ]
}
```

- `schema_version` is currently `1`.
- `cases` must contain 1–500 tasks. Each task is at most 4,000 bytes.
- `task_type` is optional and must be one of `implement`, `review`, `debug`, `design`, `test`, or `plan`.
- `expected_skills` contains stable skill keys. A case may use an empty array when no skill should be selected. Labels for inactive or unknown skills are reported as unavailable and count as misses.

## Report

The JSON output includes macro precision@4, macro recall for cases with positive labels, exact-match rate, label availability, selected-skill counts, response size, truncation, conflict counts, and in-process routing time per case. Aggregate timing includes average, p50, p95, and maximum microseconds. The timer covers only each routing call; it excludes process startup, fixture loading, disk warm-up, and client transport. The report does not print task text.

This is a retrieval evaluation only. It does not measure whether a downstream agent solved the task, real Cursor/Codex/Claude compatibility, semantic-model quality, or the full application’s resource use and concurrent-load performance. Use a reviewed labeled set across catalog domains and record the fixture revision with any benchmark report.
