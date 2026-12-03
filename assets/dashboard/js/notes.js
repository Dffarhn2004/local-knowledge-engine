"use strict";
/* Owner notes are a separate plane from agent memory. All content is inert text. */
let noteCurrent = null, noteDirty = false, noteOffset = 0, noteGraphMode = "local", noteMore = null;
let noteLinks = [];

function resetNotes() {
  noteCurrent = null; noteDirty = false; noteOffset = 0; noteMore = null; noteLinks = []; noteGraphMode = "local";
  $("note-form").hidden = true;
  $("note-preview").hidden = true;
  $("note-placeholder").hidden = false;
  $("note-heading").textContent = "Pilih catatan";
  $("note-title").value = ""; $("note-body").value = ""; $("note-tags").value = "";
  $("note-search").value = "";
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
  $("note-title").value = ""; $("note-body").value = ""; $("note-tags").value = "";
  $("note-heading").textContent = "Catatan baru"; $("note-state").textContent = "Draf lokal";
  for (const field of ["note-title", "note-body", "note-tags"]) $(field).readOnly = false;
  $("note-save").disabled = false;
  $("note-archive").hidden = true; $("note-restore").hidden = true;
  $("note-promote").hidden = true;
  $("note-preview").hidden = true; $("note-preview-toggle").textContent = "Pratinjau";
  $("note-links").replaceChildren(); $("note-backlinks").replaceChildren(); $("note-history").replaceChildren();
  $("note-title").focus();
  await loadNoteGraph();
}

async function openNote(id) {
  if (noteCurrent?.id === id && !noteDirty) return;
  if (!await leaveNote()) return;
  const s = scope, current = token("note-detail");
  try {
    const d = await api("/api/v1/workspace/notes/" + enc(id) + "?" + query({scope_id: s}));
    if (!current()) return;
    noteCurrent = d.note; noteDirty = false; noteLinks = d.links;
    $("note-form").hidden = false; $("note-placeholder").hidden = true;
    $("note-title").value = d.note.title; $("note-body").value = d.note.body;
    $("note-tags").value = d.note.tags.join(", ");
    $("note-heading").textContent = d.note.title;
    $("note-state").textContent = d.note.state === "archived" ? "Diarsipkan" : "Draf lokal";
    for (const field of ["note-title", "note-body", "note-tags"]) $(field).readOnly = d.note.state === "archived";
    $("note-archive").hidden = d.note.state === "archived";
    $("note-restore").hidden = d.note.state !== "archived";
    $("note-promote").hidden = d.note.state === "archived";
    $("note-save").disabled = d.note.state === "archived";
    $("note-preview").hidden = true; $("note-preview-toggle").textContent = "Pratinjau";
    $("note-links").replaceChildren(el("h4", "Tautan keluar"), ...(d.links.length ? d.links.map(l => {
      const b = button(l.title || l.raw_target + " · belum terhubung", () => followNoteLink(l));
      b.disabled = !l.target_id;
      return b;
    }) : [meta("Belum ada tautan.")]));
    $("note-backlinks").replaceChildren(el("h4", "Backlink"), ...(d.backlinks.length ? d.backlinks.map(l => button(l.title, () => openNote(l.id))) : [meta("Belum dirujuk catatan lain.")]));
    $("note-history").replaceChildren(...d.revisions.map(([revision, title, at]) => meta("r" + revision + " · " + title + " · " + when(at))));
    document.querySelectorAll(".note-entry").forEach(b => b.setAttribute("aria-current", String(b.firstChild?.textContent === d.note.title)));
    await loadNoteGraph();
  } catch (e) { if (current()) fail(e); }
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

function notePreview() {
  const box = $("note-preview"), show = box.hidden;
  box.hidden = !show; $("note-preview-toggle").textContent = show ? "Tutup pratinjau" : "Pratinjau";
  if (!show) return;
  const lines = $("note-body").value.split("\n");
  box.replaceChildren();
  for (const line of lines) {
    const heading = line.match(/^(#{1,4})\s+(.+)$/);
    const tag = heading ? "h" + Math.min(heading[1].length + 1, 5) : line.startsWith("- ") ? "p" : "p";
    const row = document.createElement(tag);
    if (line.startsWith("- ")) row.className = "note-bullet";
    const content = heading ? heading[2] : line.startsWith("- ") ? line.slice(2) : line;
    let last = 0;
    for (const match of content.matchAll(/\[\[([^\[\]]+)\]\]/g)) {
      row.append(document.createTextNode(content.slice(last, match.index)));
      const target = match[1].split("|")[0].trim(), display = match[1].split("|")[1] || target;
      const link = noteLinks.find(l => l.raw_target === target);
      if (link?.target_id) row.append(button(display, () => followNoteLink(link), "note-inline-link"));
      else row.append(el("span", display, "note-unresolved"));
      last = match.index + match[0].length;
    }
    row.append(document.createTextNode(content.slice(last)));
    box.append(row);
  }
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
$("note-body").addEventListener("keydown", e => { if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") { e.preventDefault(); $("note-form").requestSubmit(); } });
$("note-preview-toggle").addEventListener("click", notePreview);
$("note-archive").addEventListener("click", () => changeNoteState(true));
$("note-restore").addEventListener("click", () => changeNoteState(false));
$("note-promote").addEventListener("click", promoteNote);
$("note-graph-local").addEventListener("click", () => { noteGraphMode = "local"; loadNoteGraph(); });
$("note-graph-all").addEventListener("click", () => { noteGraphMode = "all"; loadNoteGraph(); });
document.addEventListener("keydown", e => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "o" && parseRoute().view === "knowledge") {
    e.preventDefault();
    location.hash = "#/knowledge/notes";
    $("note-search").focus();
  }
});
