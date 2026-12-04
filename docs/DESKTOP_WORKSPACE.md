# Windows desktop workspace and UX review

Status: coded on `codex/obsidian-workspace`, not built or visually verified on Windows. This desktop entry point uses the installed Microsoft Edge in app mode. It creates a dedicated local window and starts/stops the existing loopback server. It does not yet package a native WebView2 host or silently install startup tasks.

## Launch and shortcut

Run `powershell -NoProfile -File .\scripts\lke-desktop.ps1` after building `lke.exe`. The script finds a release binary, initializes only a missing store, starts the server if port 7890 is free, waits for health, opens `#/knowledge/notes` in an app window with a dedicated local profile, then stops only the server it started after the window closes. An existing store needs an explicit backed-up `lke init` for schema upgrades. `-InstallShortcut` creates a Desktop shortcut on owner request; use `-LkeExe` for a binary elsewhere. No auto-start is installed.

## UI review and changes

| Finding | Change | Remaining check |
|---|---|---|
| Browser tab and address bar interrupt a local workspace | Dedicated app window, Desktop shortcut option, notes as entry view | Windows Edge launch and close behavior NOT RUN |
| Reopening loses the current project and note | Restore the last selected scope and note ID in the desktop profile only | Restart and deleted-note behavior NOT RUN |
| Editor preview required repeated scrolling and toggling | Tulis, Baca, Bagi modes; wide desktop split view; Ctrl+E switches between reading and editing | Focus and narrow-window visual QA NOT RUN |
| Vault settings competed with note context | Settings and preview plugins grouped in collapsible panels | Visual hierarchy and screen reader QA NOT RUN |
| Media in Markdown had no insertion workflow | Owner-only attachment button in saved notes; local media endpoint and embeds | Upload, playback, PDF compatibility NOT RUN |
| Math appeared as source code | Bundled KaTeX with bounded, untrusted TeX rendering | Equation rendering and font loading NOT RUN |

## Plugin boundary

`preview-plugins.js` registers trusted bundled browser processors for math, local media and bounded same-scope note transclusion. Each can be toggled in the owner UI; preferences contain only plugin IDs and enable state in local browser storage. The desktop profile also stores the last scope and note ID, never note content or credentials. This registration point allows a future reviewed extension to be compiled into LKE. The dashboard does not load JavaScript from Markdown, the attached vault, `.obsidian/plugins`, or remote URLs. Obsidian community plugins depend on the Obsidian API and are not binary compatible. They still work in Obsidian itself when it opens the attached Markdown folder.

## Media and math boundaries

KaTeX 0.16.28 (MIT) is embedded with its CSS and WOFF2 fonts; options use `trust:false`, bounded expansion and size, and no shared macros. The only media request reads from an owner-attached folder after scope, note binding, canonical path, extension, regular-file and size checks. Image, audio and video tags point to the same-origin authenticated route; PDF uses a sandboxed same-origin frame. Raw HTML, SVG and remote media are inert. Media attachments do not enter agent retrieval; copies in the vault and backups need separate retention handling.

## Before release

- Build on Windows and check migration/backup, owner session, KaTeX assets, media MIME, upload bounds, scope traversal and symlink refusal.
- Open/close from a shortcut and from an existing server; verify no server is killed that the launcher did not start.
- Exercise keyboard, focus, high contrast, dark mode, 850–1600 px widths, media loading, PDF fallback and reduced motion with real notes.
- If a standalone WebView2 executable is still preferred, add a versioned native host and package the runtime after the Rust toolchain and Windows build environment are available. Do not call this Edge shell a native binary.
