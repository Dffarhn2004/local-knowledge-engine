"use strict";
/* Owner notes are a separate plane from agent memory. All content is inert text. */
let noteCurrent = null, noteDirty = false, noteOffset = 0, noteGraphMode = "local", noteMore = null;
let noteLinks = [], vaultAttached = false, noteViewMode = "edit";

function resetNotes() {
  noteCurrent = null; noteDirty = false; noteOffset = 0; noteMore = null; noteLinks = []; noteGraphMode = "local"; vaultAttached = false;
  $("note-form").hidden = true;
  $("note-preview").hidden = true;
  $("note-view-modes").hidden = true;
  $("note-placeholder").hidden = false;
  $("note-heading").textContent = "Pilih catatan";
  $("note-title").value = ""; $("note-body").value = ""; $("note-tags").value = "";
  $("note-search").value = "";
  $("vault-path").value = ""; $("vault-attach").hidden = false;
  $("vault-detach").hidden = true; $("vault-scan").hidden = true;
  $("note-media-button").hidden = true;
  $("note-suggestions").replaceChildren(); $("note-suggestions").hidden = true;
  $("note-graph-status").textContent = ""; $("note-plot").replaceChildren();
  $("note-count").textContent = ""; $("note-more").hidden = true;
}

async function loadNotes(append = false) {
  if (!scope) return;
  const s = scope, current = token("notes");
  if (!append) { noteOffset = 0; $("note-list").replaceChildren(el("p", "Memuat…", "muted")); }
  try {
    const r = await api("/api/v1/workspace/notes?" + query({scope_id: s, query: $("note-search").value.trim(), offset: String(noteOffset), limit: "30"}));
    if (!current()) return;
    const rows = r.notes.map(n => {
      const b = button(n.title, () => openNote(n.id));
      b.className = "note-entry";
      if (noteCurrent?.id === n.id) b.setAttribute("aria-current", "true");
      b.append(el("small", n.state === "archived" ? "Diarsipkan" : "Draf · r" + n.revision, "muted"));
      return b;
    });
    if (append) $("note-list").append(...rows);
    else $("note-list").replaceChildren(...(rows.length ? rows : [empty("Belum ada catatan. Mulai dari + Baru.")]));
    noteMore = r.next_offset;
    $("note-more").hidden = noteMore == null;
    $("note-count").textContent = r.total + " catatan dalam scope ini";
    if (!append && !noteCurrent) await loadNoteGraph();
  } catch (e) { if (current()) $("note-list").replaceChildren(errorState(e, () => loadNotes())); }
}

function noteFormChanged() {
  noteDirty = true;
  $("note-heading").textContent = ($("note-title").value.trim() || "Catatan baru") + " · belum disimpan";
}
async function leaveNote() {
  return !noteDirty || await ask("Perubahan catatan belum disimpan. Lanjutkan dan buang perubahan?", {title: "Perubahan belum disimpan", ok: "Buang perubahan", danger: true});
}

async function newNote() {
  if (!await leaveNote()) return;
  noteCurrent = null; noteDirty = false; noteLinks = [];
  $("note-form").hidden = false; $("note-placeholder").hidden = true;
  $("note-view-modes").hidden = false;
  $("note-title").value = ""; $("note-body").value = ""; $("note-tags").value = "";
  $("note-heading").textContent = "Catatan baru"; $("note-state").textContent = "Draf lokal";
  for (const field of ["note-title", "note-body", "note-tags"]) $(field).readOnly = false;
  $("note-save").disabled = false;
  $("note-archive").hidden = true; $("note-restore").hidden = true;
  $("note-promote").hidden = true;
  $("note-media-button").hidden = true;
  setNoteMode("edit");
  $("note-links").replaceChildren(); $("note-backlinks").replaceChildren(); $("note-history").replaceChildren();
  $("note-title").focus();
  await loadNoteGraph();
}

async function openNote(id, force = false) {
  if (noteCurrent?.id === id && !noteDirty && !force) return;
  if (!await leaveNote()) return;
  const s = scope, current = token("note-detail");
  try {
    const d = await api("/api/v1/workspace/notes/" + enc(id) + "?" + query({scope_id: s}));
    if (!current()) return;
    noteCurrent = d.note; noteDirty = false; noteLinks = d.links;
    if (desktopMode) try { localStorage.setItem("lke-desktop-note:" + s, id); } catch (_) {}
    $("note-form").hidden = false; $("note-placeholder").hidden = true;
    $("note-view-modes").hidden = false;
    $("note-title").value = d.note.title; $("note-body").value = d.note.body;
    $("note-tags").value = d.note.tags.join(", ");
    $("note-heading").textContent = d.note.title;
    $("note-state").textContent = d.note.state === "archived" ? "Diarsipkan" : "Draf lokal";
    for (const field of ["note-title", "note-body", "note-tags"]) $(field).readOnly = d.note.state === "archived";
    $("note-archive").hidden = d.note.state === "archived";
    $("note-restore").hidden = d.note.state !== "archived";
    $("note-promote").hidden = d.note.state === "archived";
    $("note-media-button").hidden = !vaultAttached || d.note.state === "archived";
    $("note-save").disabled = d.note.state === "archived";
    setNoteMode(noteViewMode);
    $("note-links").replaceChildren(el("h4", "Tautan keluar"), ...(d.links.length ? d.links.map(l => {
      const b = button(l.title || l.raw_target + " · belum terhubung", () => followNoteLink(l));
      b.disabled = !l.target_id;
      return b;
    }) : [meta("Belum ada tautan.")]));
    $("note-backlinks").replaceChildren(el("h4", "Backlink"), ...(d.backlinks.length ? d.backlinks.map(l => button(l.title, () => openNote(l.id))) : [meta("Belum dirujuk catatan lain.")]));
    $("note-history").replaceChildren(...d.revisions.map(([revision, title, at]) => meta("r" + revision + " · " + title + " · " + when(at))));
    document.querySelectorAll(".note-entry").forEach(b => b.setAttribute("aria-current", String(b.firstChild?.textContent === d.note.title)));
    await loadNoteGraph();
  } catch (e) {
    if (current()) {
      if (desktopMode && e.status === 404) try { localStorage.removeItem("lke-desktop-note:" + s); } catch (_) {}
      else fail(e);
    }
  }
}

async function restoreDesktopNote() {
  if (!desktopMode || parseRoute().view !== "knowledge" || noteCurrent || !scope) return;
  let id;
  try { id = localStorage.getItem("lke-desktop-note:" + scope); } catch (_) { return; }
  if (id && /^[0-9a-f-]{36}$/i.test(id)) await openNote(id);
}

async function loadVaultStatus() {
  if (!scope) return;
  const s = scope, current = token("vault-status");
  try {
    const v = await api("/api/v1/workspace/vault?" + query({scope_id: s}));
    if (!current()) return;
    const attached = Boolean(v.root_path);
    vaultAttached = attached;
    $("note-media-button").hidden = !attached || !noteCurrent || noteCurrent.state === "archived";
    $("vault-attach").hidden = attached; $("vault-detach").hidden = !attached; $("vault-scan").hidden = !attached;
    $("vault-path").disabled = attached;
    if (attached) $("vault-path").value = v.root_path;
    $("vault-status").replaceChildren(...[
      meta(attached ? "Terhubung: " + v.root_path : "Belum ada vault yang terhubung."),
      attached ? meta(v.synced + " sinkron · " + v.conflicts + " konflik · " + v.missing + " file hilang") : null,
      v.last_error ? el("p", v.last_error, "warning") : null
    ].filter(Boolean));
    const rows = v.attention.map(item => {
      const card = record(item.relative_path, badge(item.state === "missing" ? "File hilang" : "Konflik", "warn"));
      const actions = make("div", "bar");
      if (item.state === "conflict" && item.disk_sha256) actions.append(button("Pakai isi file", () => resolveVault(item, "use_file")));
      actions.append(button(item.state === "missing" ? "Pulihkan file" : "Pakai isi LKE", () => resolveVault(item, "use_note")));
      card.append(actions);
      return card;
    });
    $("vault-conflicts").replaceChildren(...rows);
  } catch (e) { if (current()) $("vault-status").replaceChildren(errorState(e, loadVaultStatus)); }
}

async function attachVault() {
  const s = scope, path = $("vault-path").value.trim();
  if (!path) return notify("Isi path folder vault yang sudah ada.", true);
  if (!await ask("Folder kosong ini akan ditautkan ke scope terpilih. Saat LKE berjalan, perubahan catatan di kedua sisi akan disinkronkan. Perubahan serentak ditahan sebagai konflik.",
    {title: "Hubungkan vault lokal", ok: "Hubungkan"})) return;
  try {
    await post("/api/v1/workspace/vault", {scope_id: s, path});
    if (s !== scope) return;
    notify("Vault terhubung. Sinkronisasi dimulai saat server berjalan.");
    await loadVaultStatus();
    await scanVault();
  } catch (e) { fail(e); }
}
async function detachVault() {
  const s = scope;
  if (!await ask("Sinkronisasi folder dihentikan. File di folder dan catatan di LKE tetap ada.", {title: "Putuskan vault", ok: "Putuskan"})) return;
  try {
    await api("/api/v1/workspace/vault?" + query({scope_id: s}), {method: "DELETE"});
    if (s !== scope) return;
    $("vault-path").value = ""; $("vault-path").disabled = false;
    await loadVaultStatus(); notify("Vault diputuskan tanpa menghapus file.");
  } catch (e) { fail(e); }
}
async function scanVault() {
  const s = scope;
  try {
    await post("/api/v1/workspace/vault/scan", {scope_id: s});
    if (s !== scope) return;
    await loadVaultStatus(); await loadNotes();
    if (noteCurrent && !noteDirty) await openNote(noteCurrent.id, true);
    notify("Folder vault diperiksa.");
  } catch (e) { fail(e); }
}
async function resolveVault(item, action) {
  const s = scope;
  if (!await ask("Konflik " + item.relative_path + ". Pilihan ini menimpa sisi lain sesuai versi yang saat ini ditampilkan. Periksa isinya sebelum lanjut.",
    {title: "Selesaikan konflik vault", ok: action === "use_file" ? "Pakai file" : "Pakai LKE"})) return;
  try {
    await post("/api/v1/workspace/vault/resolve", {scope_id: s, note_id: item.note_id, action,
      expected_revision: item.revision, expected_disk_sha: item.disk_sha256});
    if (s !== scope) return;
    await loadVaultStatus(); await loadNotes();
    if (noteCurrent?.id === item.note_id && !noteDirty) await openNote(item.note_id, true);
    notify("Konflik diselesaikan.");
  } catch (e) { fail(e); await loadVaultStatus(); }
}

async function uploadNoteMedia() {
  const file = $("note-media-input").files?.[0], id = noteCurrent?.id, s = scope;
  $("note-media-input").value = "";
  if (!file || !id) return;
  if (!file.size || file.size > 8 * 1024 * 1024) return notify("Maksimum lampiran 8 MiB.", true);
  try {
    const url = "/api/v1/workspace/vault/upload?" + query({scope_id: s, note_id: id, filename: file.name});
    const response = await fetch(url, {method: "POST", body: file, credentials: "same-origin",
      headers: {"X-LKE-CSRF": csrf}});
    const result = await response.json();
    if (!response.ok) throw Error(result.error?.message || "Unggah gagal");
    if (s !== scope || noteCurrent?.id !== id) return;
    const input = $("note-body"), cursor = input.selectionStart;
    const token = "\n![[" + result.data.path + "]]\n";
    input.setRangeText(token, cursor, input.selectionEnd, "end");
    input.focus(); noteFormChanged();
    if (!$("note-preview").hidden) renderNoteMarkdown($("note-preview"), input.value,
      noteLinks, followNoteLink, {scope, noteId: noteCurrent?.id});
    notify("Lampiran masuk vault. Simpan catatan untuk menyimpan embed.");
  } catch (e) { fail(e); }
}

function followNoteLink(link) {
  if (link.target_kind === "note") return openNote(link.target_id);
  if (link.target_kind === "memory") { location.hash = "#/knowledge/list"; return selectNode(link.target_id); }
}

async function saveNote(e) {
  e.preventDefault();
  const s = scope, id = noteCurrent?.id;
  const body = {
    scope_id: s, expected_revision: noteCurrent?.revision ?? null,
    title: $("note-title").value.trim(), body: $("note-body").value,
    tags: $("note-tags").value.split(",").map(t => t.trim()).filter(Boolean)
  };
  try {
    const n = id ? await post("/api/v1/workspace/notes/" + enc(id), body)
      : await post("/api/v1/workspace/notes", body);
    if (s !== scope) return;
    noteCurrent = null; noteDirty = false;
    notify("Catatan disimpan sebagai draf lokal.");
    await loadNotes();
    await openNote(n.id);
  } catch (err) {
    if (err.status === 409) notify("Catatan berubah atau judul sudah dipakai. Teks Anda tetap ada; tinjau sebelum menyimpan lagi.", true);
    else fail(err);
  }
}

async function changeNoteState(archived) {
  if (!noteCurrent || noteDirty) return notify("Simpan atau buang perubahan dahulu.", true);
  if (archived && !await ask("Catatan akan diarsipkan dan tetap ada dalam riwayat.", {title: "Arsipkan catatan", ok: "Arsipkan", danger: true})) return;
  const id = noteCurrent.id, s = scope;
  try {
    await post("/api/v1/workspace/notes/" + enc(id) + (archived ? "/archive" : "/restore"),
      {scope_id: s, expected_revision: noteCurrent.revision});
    if (s !== scope) return;
    noteCurrent = null;
    await loadNotes(); await openNote(id);
    notify(archived ? "Catatan diarsipkan." : "Catatan dipulihkan sebagai draf.");
  } catch (e) { fail(e); }
}

async function promoteNote() {
  if (!noteCurrent || noteDirty) return notify("Simpan catatan sebelum membuat memori agent.", true);
  if (noteCurrent.state !== "draft") return;
  const accepted = await ask("Isi catatan akan disalin ke formulir memori dalam scope ini. Periksa fakta dan sumbernya sebelum menyimpan; memori yang disimpan langsung dapat dibaca agent.",
    {title: "Tinjau sebelum menjadi memori", ok: "Buka formulir"});
  if (!accepted) return;
  location.hash = "#/knowledge/list";
  openCreate();
  $("create-kind").value = "concept";
  $("create-title").value = noteCurrent.title;
  $("create-content").value = noteCurrent.body;
  $("create-source").value = "workspace-note:" + noteCurrent.id;
  $("create-title").focus();
}

function setNoteMode(mode) {
  if (!["edit", "read", "split"].includes(mode)) return;
  noteViewMode = mode;
  const preview = $("note-preview");
  $("note-form").hidden = mode === "read";
  preview.hidden = mode === "edit";
  $("note-form").parentElement.dataset.noteMode = mode;
  for (const [name, id] of [["edit", "note-mode-edit"], ["read", "note-mode-read"], ["split", "note-mode-split"]]) {
    $(id).setAttribute("aria-pressed", String(name === mode));
  }
  if (!preview.hidden) renderNoteMarkdown(preview, $("note-body").value, noteLinks, followNoteLink,
    {scope, noteId: noteCurrent?.id});
}

async function suggestNoteLinks() {
  const input = $("note-body"), before = input.value.slice(0, input.selectionStart);
  const match = before.match(/\[\[([^\[\]\n]{0,100})$/);
  const box = $("note-suggestions");
  if (!match || !scope) { token("note-suggest"); box.hidden = true; return; }
  const s = scope, current = token("note-suggest");
  try {
    const rows = await api("/api/v1/workspace/notes/suggest?" + query({scope_id: s, query: match[1]}));
    if (!current()) return;
    box.replaceChildren(...rows.map(([kind, id, title]) => button(title + " · " + (kind === "note" ? "Catatan" : "Memori"), () => {
      const head = input.value.slice(0, input.selectionStart), tail = input.value.slice(input.selectionStart);
      const token = "[[" + kind + ":" + id + "|" + title + "]]";
      input.value = head.slice(0, -match[0].length) + token + tail;
      input.focus(); input.selectionStart = input.selectionEnd = head.length - match[0].length + token.length;
      box.hidden = true; noteFormChanged();
    })));
    box.hidden = !rows.length;
  } catch (_) { if (current()) box.hidden = true; }
}

async function loadNoteGraph() {
  const s = scope, center = noteGraphMode === "local" ? noteCurrent?.id : null, current = token("note-graph");
  if (!s) return;
  try {
    const g = await api("/api/v1/workspace/graph?" + query({scope_id: s, ...(center ? {center} : {})}));
    if (!current()) return;
    const svg = $("note-graph"), plot = $("note-plot");
    plot.replaceChildren();
    const width = svg.clientWidth || 320, height = svg.clientHeight || 280;
    svg.setAttribute("viewBox", "0 0 " + width + " " + height);
    const items = g.nodes.map(([id, title]) => ({id, title}));
    const positions = items.length ? layout(items, g.edges.map(([source_id, target_id]) => ({source_id, target_id})), width, height) : new Map();
    for (const [source, target] of g.edges) {
      const a = positions.get(source), b = positions.get(target);
      if (!a || !b) continue;
      const line = document.createElementNS(SVG_NS, "line");
      line.setAttribute("class", "edge");
      for (const [key, value] of [["x1", a.x], ["y1", a.y], ["x2", b.x], ["y2", b.y]]) line.setAttribute(key, value);
      plot.append(line);
    }
    for (const item of items) {
      const p = positions.get(item.id), n = document.createElementNS(SVG_NS, "g");
      n.setAttribute("class", "node" + (item.id === center ? " selected" : ""));
      n.setAttribute("transform", "translate(" + p.x + " " + p.y + ")");
      n.setAttribute("role", "button"); n.setAttribute("tabindex", "0"); n.setAttribute("aria-label", item.title);
      const circle = document.createElementNS(SVG_NS, "circle"); circle.setAttribute("r", "8"); circle.setAttribute("class", "s-draft");
      const title = document.createElementNS(SVG_NS, "title"); title.textContent = item.title;
      n.append(title, circle);
      n.addEventListener("click", () => openNote(item.id));
      n.addEventListener("keydown", e => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); openNote(item.id); } });
      plot.append(n);
    }
    $("note-graph-list").replaceChildren(...items.map(n => make("li", "", button(n.title, () => openNote(n.id)))));
    $("note-graph-status").textContent = (center ? "Sekitar catatan · " : "Semua catatan · ") + items.length + " ditampilkan" + (g.truncated ? " · dibatasi, gunakan pencarian" : "");
  } catch (e) { if (current()) $("note-graph-status").textContent = "Peta gagal dimuat: " + e.message; }
}

$("note-new").addEventListener("click", newNote);
$("note-search-form").addEventListener("submit", e => { e.preventDefault(); loadNotes(); });
$("note-more").addEventListener("click", () => { if (noteMore != null) { noteOffset = noteMore; loadNotes(true); } });
$("note-form").addEventListener("submit", saveNote);
for (const id of ["note-title", "note-body", "note-tags"]) $(id).addEventListener("input", noteFormChanged);
$("note-body").addEventListener("input", suggestNoteLinks);
$("note-body").addEventListener("input", () => {
  if (!$("note-preview").hidden) renderNoteMarkdown($("note-preview"), $("note-body").value,
    noteLinks, followNoteLink, {scope, noteId: noteCurrent?.id});
});
$("note-body").addEventListener("keydown", e => { if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") { e.preventDefault(); $("note-form").requestSubmit(); } });
for (const mode of ["edit", "read", "split"]) $("note-mode-" + mode).addEventListener("click", () => setNoteMode(mode));
$("note-media-button").addEventListener("click", () => $("note-media-input").click());
$("note-media-input").addEventListener("change", uploadNoteMedia);
$("note-archive").addEventListener("click", () => changeNoteState(true));
$("note-restore").addEventListener("click", () => changeNoteState(false));
$("note-promote").addEventListener("click", promoteNote);
$("note-graph-local").addEventListener("click", () => { noteGraphMode = "local"; loadNoteGraph(); });
$("note-graph-all").addEventListener("click", () => { noteGraphMode = "all"; loadNoteGraph(); });
$("vault-attach").addEventListener("click", attachVault);
$("vault-detach").addEventListener("click", detachVault);
$("vault-scan").addEventListener("click", scanVault);
setInterval(() => {
  if (!scope || $("app").hidden || document.hidden) return;
  loadVaultStatus();
  if (!noteDirty && parseRoute().view === "knowledge") {
    loadNotes();
    if (noteCurrent) openNote(noteCurrent.id, true);
  }
}, 7000);
document.addEventListener("keydown", e => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "e" && parseRoute().view === "knowledge") {
    e.preventDefault(); setNoteMode(noteViewMode === "edit" ? "read" : "edit");
  }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "o" && parseRoute().view === "knowledge") {
    e.preventDefault();
    location.hash = "#/knowledge/notes";
    $("note-search").focus();
  }
});
