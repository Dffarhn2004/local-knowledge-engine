"use strict";
/* Scoped editor workflow. Unsaved note bodies never enter browser storage. */
let noteSaving = null, noteAutosaveTimer = null, noteSession = 0;
let noteConflictLatest = null, noteAutosavePaused = false, notePublishedRevision = null;
let noteTemplates = [], notePaletteSequence = 0, notePaletteIndex = 0;
let noteRecoveryTimer = null, noteRecoverySaving = Promise.resolve(), noteRecoveryCandidate = null;
let noteCreatedFromNew = false;

function cancelNoteAutosave() {
  if (noteAutosaveTimer) clearTimeout(noteAutosaveTimer);
  noteAutosaveTimer = null;
}
function resetNoteWorkflow() {
  noteSession++; cancelNoteAutosave(); noteConflictLatest = null; noteAutosavePaused = false;
  if (noteRecoveryTimer) clearTimeout(noteRecoveryTimer);
  noteRecoveryTimer = null; noteRecoveryCandidate = null;
  noteCreatedFromNew = false;
  notePublishedRevision = null; noteTemplates = []; notePaletteSequence++;
  $("note-conflict").hidden = true;
  $("note-recovery-banner").hidden = true;
  for (const id of ["note-palette", "note-publish-dialog"]) if ($(id).open) $(id).close();
  $("note-save-status").textContent = "Siap.";
}
function startNoteSession() { resetNoteWorkflow(); }
function noteFormSnapshot() {
  return JSON.stringify([$("note-title").value.trim(), $("note-body").value, $("note-tags").value]);
}
function scheduleNoteRecovery() {
  if (noteRecoveryTimer) clearTimeout(noteRecoveryTimer);
  noteRecoveryTimer = setTimeout(saveNoteRecovery, 180);
}
function saveNoteRecovery() {
  if (noteRecoveryTimer) clearTimeout(noteRecoveryTimer);
  noteRecoveryTimer = null;
  if (!scope || !noteDirty) return noteRecoverySaving;
  const s = scope, session = noteSession;
  const payload = {scope_id:s, note_id:noteCurrent?.id || "", base_revision:noteCurrent?.revision ?? null,
    title:$("note-title").value.trim(), body:$("note-body").value,
    tags:$("note-tags").value.split(",").map(t => t.trim()).filter(Boolean)};
  noteRecoverySaving = noteRecoverySaving.catch(() => {}).then(async () => {
    try { await post("/api/v1/workspace/notes/recovery", payload); }
    catch (error) { if (s === scope && session === noteSession) $("note-save-status").textContent = "Draf pemulihan belum tersimpan: " + error.message; }
  });
  return noteRecoverySaving;
}
async function clearNoteRecovery(s, id, expected = null) {
  await noteRecoverySaving.catch(() => {});
  await post("/api/v1/workspace/notes/recovery/clear", {scope_id:s,note_id:id,
    expected_body:expected?.body ?? null,expected_title:expected?.title ?? null,expected_tags:expected?.tags ?? null});
}
async function discardNoteRecovery(id) {
  const s = scope;
  try { await clearNoteRecovery(s,id); if (s === scope) { noteRecoveryCandidate = null; $("note-recovery-banner").hidden = true; if (!id) $("note-recovery-new").hidden = true; } }
  catch (error) { fail(error); }
}
async function loadNewRecovery() {
  const s = scope;
  if (!s) return;
  try {
    const result = await api("/api/v1/workspace/notes/recovery?" + query({scope_id:s,note_id:""}));
    if (s === scope) $("note-recovery-new").hidden = !result.recovery;
  } catch (error) { if (s === scope) fail(error); }
}
async function loadNoteRecovery(id) {
  const s = scope, session = noteSession;
  try {
    const result = await api("/api/v1/workspace/notes/recovery?" + query({scope_id:s,note_id:id}));
    if (s !== scope || session !== noteSession || noteCurrent?.id !== id) return;
    const recovery = result.recovery;
    if (!recovery) return;
    if (recovery.body === noteCurrent.body && recovery.title === noteCurrent.title && JSON.stringify(recovery.tags) === JSON.stringify(noteCurrent.tags)) {
      clearNoteRecovery(s,id,recovery).catch(() => {}); return;
    }
    noteRecoveryCandidate = recovery;
    $("note-recovery-message").textContent = "Draf lokal yang belum menjadi revisi ditemukan (dasar r" + recovery.base_revision + "). Pulihkan untuk membandingkan atau melanjutkan.";
    $("note-recovery-banner").hidden = false;
  } catch (error) { if (s === scope && session === noteSession) fail(error); }
}
async function restoreNoteRecovery() {
  const candidate = noteRecoveryCandidate;
  if (!candidate) return;
  if (!candidate.note_id) {
    await newNote();
    if (noteCurrent) return;
  } else if (noteCurrent?.id !== candidate.note_id) {
    await openNote(candidate.note_id);
    if (noteCurrent?.id !== candidate.note_id) return;
  }
  $("note-title").value = candidate.title;
  $("note-body").value = candidate.body;
  $("note-tags").value = candidate.tags.join(", ");
  noteRecoveryCandidate = null; $("note-recovery-banner").hidden = true;
  if (!candidate.note_id) $("note-recovery-new").hidden = true;
  noteDirty = true;
  if (noteCurrent && candidate.base_revision !== noteCurrent.revision) {
    noteConflictLatest = {note:noteCurrent,published_revision:notePublishedRevision};
    $("note-conflict-local").value = "# " + candidate.title + "\nTags: " + candidate.tags.join(", ") + "\n\n" + candidate.body;
    $("note-conflict-server").value = "# " + noteCurrent.title + "\nTags: " + noteCurrent.tags.join(", ") + "\n\n" + noteCurrent.body;
    $("note-conflict").hidden = false;
  } else { scheduleNoteAutosave(); }
  $("note-body").focus(); setNoteMode("edit");
}
function scheduleNoteAutosave() {
  cancelNoteAutosave();
  if (noteConflictLatest || noteAutosavePaused || !scope || $("note-title").value.trim() === "") {
    $("note-save-status").textContent = noteConflictLatest ? "Konflik: bandingkan dua versi sebelum menyimpan." : "Isi judul agar draf dapat disimpan otomatis.";
    return;
  }
  $("note-save-status").textContent = "Perubahan belum tersimpan…";
  noteAutosaveTimer = setTimeout(() => { persistNote(true); }, 1100);
}
function updatePublicationControls() {
  const current = noteCurrent, archived = current?.state === "archived";
  $("note-state").textContent = archived ? "Diarsipkan" : notePublishedRevision
    ? "Terbit r" + notePublishedRevision + (current?.revision !== notePublishedRevision ? " · perubahan belum diterbitkan" : "")
    : "Draf lokal";
  $("note-publish").hidden = !current || archived || notePublishedRevision === current.revision;
  $("note-unpublish").hidden = !current || archived || !notePublishedRevision;
}

async function presentNoteConflict(id, s, session) {
  if (!id) return;
  try {
    const latest = await api("/api/v1/workspace/notes/" + enc(id) + "?" + query({scope_id:s}));
    if (scope !== s || noteSession !== session) return;
    noteConflictLatest = latest;
    $("note-conflict-local").value = "# " + $("note-title").value + "\nTags: " + $("note-tags").value + "\n\n" + $("note-body").value;
    $("note-conflict-server").value = "# " + latest.note.title + "\nTags: " + latest.note.tags.join(", ") + "\n\n" + latest.note.body;
    $("note-conflict").hidden = false;
    $("note-save-status").textContent = "Konflik r" + (noteCurrent?.revision ?? "?") + " → r" + latest.note.revision + ". Isi Anda tetap di editor.";
  } catch (error) { fail(error); }
}

async function persistNote(silent = false) {
  cancelNoteAutosave();
  if (noteSaving) { await noteSaving; return noteDirty && !noteConflictLatest ? persistNote(silent) : !noteDirty; }
  if (!noteDirty || noteConflictLatest) return !noteDirty;
  const s = scope, id = noteCurrent?.id, session = noteSession, snapshot = noteFormSnapshot();
  const body = {scope_id:s, expected_revision:noteCurrent?.revision ?? null,
    title:$("note-title").value.trim(), body:$("note-body").value,
    tags:$("note-tags").value.split(",").map(t => t.trim()).filter(Boolean)};
  if (!body.title) { $("note-save-status").textContent = "Isi judul agar draf dapat disimpan."; return false; }
  noteSaving = (async () => {
    try {
      $("note-save-status").textContent = "Menyimpan…";
      await saveNoteRecovery();
      const saved = id ? await post("/api/v1/workspace/notes/" + enc(id), body)
        : await post("/api/v1/workspace/notes", body);
      if (!id) noteCreatedFromNew = true;
      try { await clearNoteRecovery(s, id || "", body); } catch (_) { /* A matching stale recovery is harmless. */ }
      if (noteCreatedFromNew && id) try { await clearNoteRecovery(s, "", body); } catch (_) {}
      if (s !== scope || session !== noteSession) return true;
      noteCurrent = saved;
      noteDirty = snapshot !== noteFormSnapshot();
      if (!noteDirty) noteCreatedFromNew = false;
      noteAutosavePaused = false;
      $("note-heading").textContent = saved.title + (noteDirty ? " · belum disimpan" : "");
      $("note-save-status").textContent = noteDirty ? "Ada perubahan baru; menyimpan lagi…" : "Tersimpan otomatis · r" + saved.revision;
      updatePublicationControls();
      loadNotes();
      if (noteDirty) scheduleNoteAutosave();
      else if (!silent) notify("Catatan tersimpan.");
      return !noteDirty;
    } catch (error) {
      if (s !== scope || session !== noteSession) return false;
      if (error.status === 409 && id) await presentNoteConflict(id, s, session);
      else {
        noteAutosavePaused = true;
        $("note-save-status").textContent = "Belum tersimpan: " + error.message + ". Perbaiki isi lalu coba lagi.";
        if (!silent) fail(error);
      }
      return false;
    } finally { noteSaving = null; }
  })();
  return noteSaving;
}

function useServerNote() {
  if (!noteConflictLatest) return;
  const d = noteConflictLatest;
  noteCurrent = d.note; noteLinks = d.links; notePublishedRevision = d.published_revision;
  $("note-title").value = d.note.title; $("note-body").value = d.note.body;
  $("note-tags").value = d.note.tags.join(", ");
  noteDirty = false; noteConflictLatest = null; noteAutosavePaused = false;
  $("note-conflict").hidden = true;
  $("note-heading").textContent = d.note.title;
  $("note-save-status").textContent = "Versi terbaru dipakai · r" + d.note.revision;
  updatePublicationControls(); setNoteMode(noteViewMode); loadNotes();
}
function mergeServerNote() {
  if (!noteConflictLatest) return;
  noteCurrent = noteConflictLatest.note; notePublishedRevision = noteConflictLatest.published_revision;
  noteConflictLatest = null; noteAutosavePaused = false;
  $("note-conflict").hidden = true;
  noteDirty = true; updatePublicationControls(); scheduleNoteAutosave();
}

async function loadNoteTemplates() {
  const s = scope, session = noteSession;
  if (!s) return;
  try {
    const list = await api("/api/v1/workspace/notes/templates?" + query({scope_id:s}));
    if (s !== scope || noteSession !== session) return;
    noteTemplates = list;
    $("note-template").replaceChildren(new Option("Pilih template", ""), ...list.map(t => new Option(t.title, t.id)));
  } catch (error) { if (s === scope && noteSession === session) fail(error); }
}
function localDay() { return new Intl.DateTimeFormat("sv-SE", {timeZone:"Asia/Jakarta",year:"numeric",month:"2-digit",day:"2-digit"}).format(new Date()); }
function expandTemplate(template, title) {
  const time = new Intl.DateTimeFormat("id-ID", {timeZone:"Asia/Jakarta",hour:"2-digit",minute:"2-digit",hourCycle:"h23"}).format(new Date());
  return template.replaceAll("{{title}}", title).replaceAll("{{date}}", localDay()).replaceAll("{{time}}", time);
}
async function applyNoteTemplate() {
  const selected = noteTemplates.find(t => t.id === $("note-template").value);
  if (!selected) return notify("Pilih catatan bertag template atau daily-template.", true);
  if ($("note-body").value && !await ask("Isi editor akan diganti oleh template. Lanjutkan?", {title:"Sisipkan template",ok:"Ganti isi"})) return;
  const result = expandTemplate(selected.body, $("note-title").value.trim());
  if (result.length > 16384) return notify("Template melebihi batas catatan 16 KiB.", true);
  $("note-body").value = result; $("note-body").dispatchEvent(new Event("input", {bubbles:true}));
}
async function openDailyNote() {
  const s = scope, day = localDay();
  if (!s) return;
  try {
    const result = await api("/api/v1/workspace/notes/by-title?" + query({scope_id:s,title:day}));
    if (s !== scope) return;
    const existing = result.note;
    if (existing) { await openNote(existing.id); return; }
    await newNote();
    if (s !== scope || noteCurrent) return;
    $("note-title").value = day;
    const daily = noteTemplates.find(t => t.tags.some(tag => tag.toLowerCase() === "daily-template"));
    $("note-body").value = expandTemplate(daily?.body || "# {{date}}\n\n## Catatan\n\n", day);
    $("note-title").dispatchEvent(new Event("input", {bubbles:true}));
    $("note-body").dispatchEvent(new Event("input", {bubbles:true}));
  } catch (error) { fail(error); }
}
function addNoteProperty() {
  const key = $("note-property-key").value.trim().toLowerCase(), value = $("note-property-value").value.trim();
  if (!/^[a-z][a-z0-9_-]{0,39}$/.test(key) || ["lke_id","lke_scope"].includes(key) || !value || value.length > 128 || /[\r\n"\\]/.test(value))
    return notify("Gunakan nama properti sederhana dan nilai satu baris (maksimum 128 karakter).", true);
  const input = $("note-body"), body = input.value;
  const line = key + ": " + JSON.stringify(value);
  let next;
  if (body.startsWith("---\n") && body.indexOf("\n---\n",4) <= 2052 && body.indexOf("\n---\n",4) >= 0) {
    const end = body.indexOf("\n---\n",4), lines = body.slice(4,end).split("\n");
    const at = lines.findIndex(row => row.split(":",1)[0].trim().toLowerCase() === key);
    if (at >= 0) lines[at] = line; else lines.push(line);
    next = "---\n" + lines.join("\n") + body.slice(end);
  } else next = "---\n" + line + "\n---\n\n" + body;
  if (next.length > 16384) return notify("Catatan melebihi batas 16 KiB.", true);
  input.value = next; input.dispatchEvent(new Event("input", {bubbles:true}));
  $("note-property-key").value = ""; $("note-property-value").value = "";
}

async function previewNotePublication() {
  if (!noteCurrent || noteCurrent.state !== "draft" || noteDirty || noteSaving || noteConflictLatest) return notify("Tunggu catatan tersimpan sebelum publikasi.", true);
  const id = noteCurrent.id, s = scope;
  try {
    const latest = await api("/api/v1/workspace/notes/" + enc(id) + "?" + query({scope_id:s}));
    if (s !== scope || noteCurrent?.id !== id) return;
    if (latest.note.revision !== noteCurrent.revision) { await presentNoteConflict(id,s,noteSession); return; }
    $("note-publish-meta").textContent = "Scope: " + $("project").selectedOptions[0].textContent + " · " + s + " · " + latest.note.title + " · revisi " + latest.note.revision + " · tag: " + (latest.note.tags.join(", ") || "—");
    $("note-publish-body").textContent = latest.note.body;
    $("note-publish-dialog").dataset.noteId = id;
    $("note-publish-dialog").dataset.revision = String(latest.note.revision);
    $("note-publish-dialog").showModal();
  } catch (error) { fail(error); }
}
async function confirmNotePublication() {
  const dialog = $("note-publish-dialog"), id = dialog.dataset.noteId, revision = Number(dialog.dataset.revision), s = scope;
  dialog.close();
  if (!noteCurrent || noteCurrent.id !== id || noteCurrent.revision !== revision || noteDirty) return;
  try {
    await post("/api/v1/workspace/notes/" + enc(id) + "/publish", {scope_id:s,expected_revision:revision});
    if (scope !== s || noteCurrent?.id !== id) return;
    notePublishedRevision = revision; updatePublicationControls(); loadNotes();
    notify("Revisi " + revision + " diterbitkan sebagai catatan pemilik yang belum diverifikasi.");
  } catch (error) { fail(error); }
}
async function unpublishNote() {
  if (!noteCurrent || !notePublishedRevision) return;
  if (noteDirty || noteSaving || noteConflictLatest) return notify("Tunggu catatan tersimpan atau selesaikan konflik sebelum menarik publikasi.", true);
  const s = scope, id = noteCurrent.id, revision = noteCurrent.revision;
  if (!await ask("Tarik snapshot catatan ini dari akses agent dalam scope ini? Memori agent yang terpisah tidak berubah.", {title:"Tarik publikasi",ok:"Tarik"})) return;
  try {
    await post("/api/v1/workspace/notes/" + enc(id) + "/unpublish", {scope_id:s,expected_revision:revision});
    if (scope !== s || noteCurrent?.id !== id) return;
    notePublishedRevision = null; updatePublicationControls(); loadNotes(); notify("Publikasi ditarik.");
  } catch (error) { fail(error); }
}

const noteCommands = [
  ["Catatan baru", () => newNote()], ["Catatan hari ini", () => openDailyNote()],
  ["Tangkap ke Inbox", () => {
    if (scope === "personal") return notify("Pilih proyek untuk menangkap ke Inbox.", true);
    location.hash = "#/knowledge/workflow"; route(false); $("workflow-capture-title").focus();
  }],
  ["Simpan sekarang", () => persistNote(false)], ["Publikasikan ke agent", () => previewNotePublication()],
  ["Buka pengaturan template", () => { $("note-template").focus(); }],
  ["Tampilan baca", () => setNoteMode("read")], ["Tampilan tulis", () => setNoteMode("edit")],
  ["Tampilan bagi", () => setNoteMode("split")], ["Filter properti", () => $("note-filter-key").focus()]
];
function closeNotePalette() { if ($("note-palette").open) $("note-palette").close(); }
function openNotePalette(commands = false) {
  if (!scope) return;
  location.hash = "#/knowledge/notes";
  route(false);
  requestAnimationFrame(() => {
    const dialog = $("note-palette");
    if (!dialog.open) dialog.showModal();
    $("note-palette-query").value = commands ? ">" : "";
    $("note-palette-query").focus(); updateNotePalette();
  });
}
function renderPalette(rows) {
  const box = $("note-palette-results"); notePaletteIndex = 0;
  box.replaceChildren(...(rows.length ? rows.map(([label, action], index) => {
    const b = button(label, async () => { closeNotePalette(); await action(); });
    b.setAttribute("role","option"); b.setAttribute("aria-selected",String(index === 0));
    return b;
  }) : [empty("Tidak ada hasil di scope ini.")]));
}
async function updateNotePalette() {
  const s = scope, seq = ++notePaletteSequence, raw = $("note-palette-query").value.trim();
  const commandsOnly = raw.startsWith(">"), term = (commandsOnly ? raw.slice(1) : raw).trim().toLowerCase();
  const commands = noteCommands.filter(([name]) => name.toLowerCase().includes(term)).map(([name, action]) => ["⌘ " + name, action]);
  if (commandsOnly) { renderPalette(commands); return; }
  try {
    const result = await api("/api/v1/workspace/notes?" + query({scope_id:s,query:raw,limit:"20",offset:"0"}));
    if (s !== scope || seq !== notePaletteSequence || !$("note-palette").open) return;
    renderPalette([...commands.slice(0, raw ? 2 : 4), ...result.notes.map(n => ["Catatan · " + n.title, () => openNote(n.id)])]);
  } catch (error) { if (seq === notePaletteSequence) renderPalette([["Gagal memuat: " + error.message, () => {}]]); }
}

$("note-quick").addEventListener("click", () => openNotePalette(false));
$("note-recovery-new").addEventListener("click", async () => {
  const s = scope;
  const result = await api("/api/v1/workspace/notes/recovery?" + query({scope_id:s,note_id:""}));
  if (s !== scope || !result.recovery) return;
  noteRecoveryCandidate = result.recovery; await restoreNoteRecovery();
});
$("note-recovery-restore").addEventListener("click", restoreNoteRecovery);
$("note-recovery-discard").addEventListener("click", () => { if (noteRecoveryCandidate) discardNoteRecovery(noteRecoveryCandidate.note_id); });
$("note-daily").addEventListener("click", openDailyNote);
$("note-filter-apply").addEventListener("click", () => loadNotes());
$("note-filter-clear").addEventListener("click", () => { $("note-filter-key").value = ""; $("note-filter-value").value = ""; loadNotes(); });
$("note-template-apply").addEventListener("click", applyNoteTemplate);
$("note-property-add").addEventListener("click", addNoteProperty);
$("note-conflict-reload").addEventListener("click", useServerNote);
$("note-conflict-merge").addEventListener("click", mergeServerNote);
$("note-publish").addEventListener("click", previewNotePublication);
$("note-unpublish").addEventListener("click", unpublishNote);
$("note-publish-cancel").addEventListener("click", () => $("note-publish-dialog").close());
$("note-publish-confirm").addEventListener("click", confirmNotePublication);
$("note-palette-close").addEventListener("click", closeNotePalette);
$("note-palette-query").addEventListener("input", updateNotePalette);
$("note-palette-query").addEventListener("keydown", e => {
  const options = [...$("note-palette-results").querySelectorAll("button[role=option]")];
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault(); if (!options.length) return;
    notePaletteIndex = (notePaletteIndex + (e.key === "ArrowDown" ? 1 : -1) + options.length) % options.length;
    options.forEach((b,i) => b.setAttribute("aria-selected",String(i === notePaletteIndex)));
    options[notePaletteIndex].scrollIntoView({block:"nearest"});
  } else if (e.key === "Enter" && options.length) { e.preventDefault(); options[notePaletteIndex].click(); }
});
document.addEventListener("keydown", e => {
  if ((e.ctrlKey || e.metaKey) && ["o","k"].includes(e.key.toLowerCase()) && !e.shiftKey) {
    e.preventDefault(); openNotePalette(e.key.toLowerCase() === "k");
  }
});
document.addEventListener("visibilitychange", () => { if (document.hidden && noteDirty && !noteConflictLatest) persistNote(true); });
window.addEventListener("beforeunload", e => { if (noteDirty) { e.preventDefault(); e.returnValue = ""; } });
