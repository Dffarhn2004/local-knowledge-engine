# Local backup and restore operations

These commands never replace the active database.

## Create a verified backup

`lke backup` writes a timestamped SQLite backup under the configured data directory's `backups` folder. An explicit destination is accepted only when its parent directory already exists and the destination does not.

The generated file is checked with SQLite integrity and foreign-key checks and must match the binary's schema migration checksum.

## Preview a restore

`lke restore <backup-file> [scratch-destination]` validates the source database, copies it into the configured data directory's `scratch` folder, then validates the copy again. Relative destinations are resolved inside `scratch`. Absolute destinations are accepted only when they resolve inside `scratch`. Existing files and paths that escape scratch are rejected.

Inspect the restored copy with `lke doctor` after selecting it through a separate test data directory. The command intentionally does not swap, rename, or overwrite the live database.
