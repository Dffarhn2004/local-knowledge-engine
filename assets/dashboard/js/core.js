"use strict";
const $ = id => document.getElementById(id);
const desktopMode = new URLSearchParams(location.search).get("desktop") === "1";
if (desktopMode) document.documentElement.classList.add("desktop-mode");
const SVG_NS = "http://www.w3.org/2000/svg";
const MAX_GRAPH_NODES = 200;
const MAX_MANIFEST_BYTES = 262144;
const DEFAULT_TABS = {knowledge: "notes", reviews: "drafts", skills: "library", maintenance: "jobs"};
const VIEW_TITLES = {overview: "Ringkasan", knowledge: "Pengetahuan", reviews: "Tinjauan", skills: "Skill", chat: "Chat", agents: "Agent", maintenance: "Perawatan"};
const MAX_LABELLED_NODES = 60;
/* Display text for server state values. Logic always compares the raw value. */
const LABELS = {
  active: "Aktif", inactive: "Nonaktif", draft: "Draf", disputed: "Dipertentangkan", superseded: "Digantikan",
  archived: "Diarsipkan", review_required: "Perlu ditinjau", reviewed: "Sudah ditinjau", rejected: "Ditolak",
  revoked: "Dicabut", quarantined: "Dikarantina", queued: "Antre", running: "Berjalan", paused: "Dijeda",
  deferred: "Ditunda", completed: "Selesai", cancelled: "Dibatalkan", failed: "Gagal", retracted: "Ditarik",
  unverified: "Belum diverifikasi", observed: "Teramati", owner_confirmed: "Dikonfirmasi pemilik", inventory: "Inventaris", noop_probe: "Uji coba",
  retention_apply: "Terapkan retensi", original: "Bawaan", personal: "Pribadi", project: "Proyek"
};
const label = value => Object.hasOwn(LABELS, value) ? LABELS[value] : value;
const SCOPED_BOXES = ["drafts", "conflicts", "compactions", "semantic-reviews", "similarities", "merges", "merge-undos", "maintenance-jobs", "retention", "skill-evaluation", "skill-exceptions", "memory-list", "quota", "route-result", "note-list", "note-links", "note-backlinks", "note-history", "note-graph-list", "vault-status", "vault-conflicts"];
const GLOBAL_BOXES = ["stats", "stats-secondary", "master-skills", "skill-imports", "models", "audit-events", "agent-list", "backup-list", "providers"];
/* Requests for these stay valid when the selected scope changes. */
const GLOBAL_KEYS = new Set([...GLOBAL_BOXES, "import-validation"]);

let csrf = "", scope = "", epoch = 0, sessionEpoch = 0;
let offset = 0, skillOffset = 0, total = 0, nodes = [], edges = [], selectedNode = "";
let validatedImportText = "", validatedImportPreview = null, revisionImportId = "", revisionExpectedHash = "";
let pending = {};
let memoryOffset = 0, draftOffset = 0;
const sequences = new Map();

/* ---------- Helpers ---------- */

const esc = t => String(t == null ? "" : t);

async function api(url, opt = {}) {
  const h = new Headers(opt.headers || {});
  h.set("Accept", "application/json");
  if (opt.body) h.set("Content-Type", "application/json");
  if (csrf && ["POST", "PUT", "PATCH", "DELETE"].includes((opt.method || "GET").toUpperCase())) h.set("X-LKE-CSRF", csrf);
  const r = await fetch(url, {...opt, headers: h, credentials: "same-origin"});
  let j = {};
  try { j = await r.json(); } catch (_) {}
  if (!r.ok) {
    if (r.status === 401) {
      clearSession();
      window.location.reload();
    }
    throw Object.assign(Error(j.error?.message || "Permintaan gagal"), {status: r.status});
  }
  return j.data || j;
}
const post = (url, body) => api(url, {method: "POST", body: JSON.stringify(body)});
const query = params => new URLSearchParams(params);
const enc = encodeURIComponent;

function el(tag, value, cls) {
  const e = document.createElement(tag);
  e.textContent = esc(value);
  if (cls) e.className = cls;
  return e;
}
function make(tag, cls, ...children) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  e.append(...children.filter(Boolean));
  return e;
}
const meta = text => el("p", text, "meta");
const badge = (text, tone) => el("span", text, tone ? "badge " + tone : "badge");
const empty = text => el("p", text, "empty");
const hint = text => el("span", text, "hint");

/* Guards against double submission without disabling (and unfocusing) the control. */
function guard(target, handler) {
  target.addEventListener("click", async () => {
    if (target.getAttribute("aria-busy") === "true") return;
    target.setAttribute("aria-busy", "true");
    try { await handler(); } finally { target.removeAttribute("aria-busy"); }
  });
}
function button(label, handler, cls) {
  const b = el("button", label, cls);
  b.type = "button";
  guard(b, handler);
  return b;
}
function record(title, ...badges) {
  const a = make("article", "record");
  a.append(make("div", "record-head", el("h4", title), ...badges));
  return a;
}
function disclosure(label, ...children) {
  return make("details", "", el("summary", label), make("div", "body", ...children));
}
function field(label, input, wide) {
  return make("label", wide ? "field wide" : "field", document.createTextNode(label), input);
}

function notify(text, isError) {
  $("message").textContent = esc(text);
  $("toast").classList.toggle("is-empty", !text);
  $("toast").classList.toggle("is-error", Boolean(isError));
}
const fail = error => notify(error.message, true);

/* Resolves true only when the owner presses the confirm button. Escape, Cancel, navigation, and sign-out cancel. */
function openDialog(text, options) {
  const dialog = $("dialog");
  if (dialog.open) return Promise.resolve(false);
  const {title = "Konfirmasi", ok = "Lanjutkan", danger = false, phrase = ""} = options;
  $("dialog-title").textContent = title;
  $("dialog-text").textContent = text;
  $("dialog-prompt").hidden = !phrase;
  $("dialog-phrase").textContent = phrase;
  $("dialog-input").value = "";
  $("dialog-ok").textContent = ok;
  $("dialog-ok").className = danger ? "destructive" : "primary";
  dialog.returnValue = "";
  dialog.showModal();
  (phrase ? $("dialog-input") : $("dialog-cancel")).focus();
  return new Promise(resolve => {
    dialog.addEventListener("close", () => resolve(dialog.returnValue === "ok"), {once: true});
  });
}
const ask = (text, options = {}) => openDialog(text, options);
/* Returns the typed text, or null when cancelled. The caller compares it with the phrase. */
async function askPhrase(text, phrase, options = {}) {
  return await openDialog(text, {...options, phrase}) ? $("dialog-input").value : null;
}
function closeDialog() {
  if ($("dialog").open) $("dialog").close("");
}

/* Returns a check that is true only while this is the newest request for the key. */
function token(key) {
  const n = (sequences.get(key) || 0) + 1;
  const stamp = () => GLOBAL_KEYS.has(key) ? String(sessionEpoch) : sessionEpoch + ":" + epoch;
  const started = stamp();
  sequences.set(key, n);
  return () => sequences.get(key) === n && stamp() === started;
}

/* Replaces a container's content, keeping keyboard focus nearby if it was inside. */
function fill(box, children) {
  const hadFocus = box.contains(document.activeElement);
  box.replaceChildren(...children);
  box.removeAttribute("aria-busy");
  if (hadFocus) box.focus({preventScroll: true});
}
function loading(box) {
  box.setAttribute("aria-busy", "true");
  if (!box.hasChildNodes()) box.append(el("p", "Memuat…", "muted"));
}
function errorState(error, retry) {
  const wrap = make("div", "bar", el("p", error.message, "error"));
  if (retry) wrap.append(button("Coba lagi", retry));
  return wrap;
}

/* Shared load cycle: loading state, stale-response rejection, error with retry. */
async function loadInto(id, render, retry, onError) {
  const box = $(id), current = token(id);
  loading(box);
  try {
    const children = await render();
    if (current()) fill(box, children);
  } catch (e) {
    if (!current()) return;
    fill(box, [errorState(e, retry)]);
    if (onError) onError();
  }
}

function size(n) {
  if (n < 1024) return n + " B";
  if (n < 1048576) return (n / 1024).toFixed(1) + " KiB";
  return (n / 1048576).toFixed(1) + " MiB";
}
const when = seconds => new Date(seconds * 1000).toLocaleString("id-ID");

/* ---------- Scope, navigation, and overview ---------- */

function scopeName() {
  const select = $("project");
  if (!scope) return "Belum dipilih";
  if (scope === "personal") return "Memori pribadi";
  return select.selectedOptions[0] ? select.selectedOptions[0].textContent : scope;
}

function renderScope() {
  const personal = scope === "personal";
  const tag = $("scope-badge");
  tag.textContent = personal ? "Pribadi" : scope ? "Proyek" : "Kosong";
  tag.className = personal ? "badge personal" : "badge info";
  document.querySelectorAll('[data-applies="scope"]').forEach(e => { e.textContent = "Menampilkan: " + scopeName(); });
  $("scope-summary").textContent = personal
    ? "Anda melihat memori pribadi, terpisah dari semua proyek."
    : "Anda melihat " + scopeName() + ". Antrean dan peta hanya menampilkan proyek ini.";
}

function count(key, value, more) {
  pending[key] = {value, more: Boolean(more)};
  renderPending();
}
function countText(entry) {
  return entry && entry.value ? entry.value + (entry.more ? "+" : "") : "";
}
function renderPending() {
  [["drafts"], ["conflicts"], ["compactions"], ["semantic"], ["similarity"], ["merges"], ["starter"], ["imports"]].forEach(([key]) => {
    $("badge-" + key).textContent = countText(pending[key]);
  });
  const sum = keys => {
    const value = keys.reduce((n, k) => n + (pending[k]?.value || 0), 0);
    return countText({value, more: keys.some(k => pending[k]?.more)});
  };
  $("badge-reviews").textContent = sum(["drafts", "conflicts", "compactions", "semantic"]);
  $("badge-skills").textContent = sum(["starter", "imports"]);

  const tasks = [
    ["drafts", "#/reviews/drafts", "Draf menunggu konfirmasi"],
    ["conflicts", "#/reviews/conflicts", "Konflik terbuka"],
    ["compactions", "#/reviews/compactions", "Usulan pemadatan"],
    ["semantic", "#/reviews/semantic", "Keputusan makna"],
    ["similarity", "#/reviews/similarity", "Saran teks mirip (perkiraan)"],
    ["merges", "#/reviews/merges", "Duplikat persis"],
    ["starter", "#/skills/library", "Paket awal menunggu persetujuan"],
    ["imports", "#/skills/imports", "Paket impor menunggu tinjauan atau aktivasi"]
  ];
  const link = (href, label, action) => {
    const a = make("a", "", el("span", label), el("span", action, "go"));
    a.href = href;
    return make("li", "", a);
  };
  const items = tasks.filter(([key]) => pending[key]?.value)
    .map(([key, href, label]) => link(href, label + ": " + countText(pending[key]), "Tinjau"));
  const unknown = tasks.filter(([key]) => !pending[key]);
  if (!items.length) {
    items.push(make("li", "", empty(unknown.length
      ? "Sebagian antrean masih dimuat atau gagal dimuat. Buka Tinjauan atau Skill untuk memeriksa."
      : "Tidak ada yang menunggu tinjauan Anda.")));
  } else if (unknown.length) {
    items.push(make("li", "", hint("Sebagian antrean masih dimuat atau gagal dimuat.")));
  }
  items.push(link("#/knowledge", "Lihat memori, bukti, dan relasi", "Buka"));
  $("next-steps").replaceChildren(...items);
}

function parseRoute() {
  const [, view, tab] = location.hash.split("/");
  const name = Object.hasOwn(VIEW_TITLES, view) ? view : "overview";
  return {view: name, tab};
}

function route(moveFocus) {
  const {view, tab} = parseRoute();
  const previous = document.querySelector("[data-view]:not([hidden])");
  document.querySelectorAll("[data-view]").forEach(section => { section.hidden = section.dataset.view !== view; });
  document.querySelectorAll("[data-nav]").forEach(a => {
    if (a.dataset.nav === view) a.setAttribute("aria-current", "page"); else a.removeAttribute("aria-current");
  });
  const section = document.querySelector('[data-view="' + view + '"]');
  const links = Array.from(section.querySelectorAll("[data-tab]"));
  if (links.length) {
    const active = links.some(a => a.dataset.tab === tab) ? tab : DEFAULT_TABS[view];
    links.forEach(a => {
      if (a.dataset.tab === active) a.setAttribute("aria-current", "true"); else a.removeAttribute("aria-current");
    });
    section.querySelectorAll("[data-panel]").forEach(p => { p.hidden = p.dataset.panel !== active; });
    if (view === "knowledge") $("memory-workspace").hidden = active === "notes" || active === "workflow";
  }
  document.title = VIEW_TITLES[view] + " · Kaitnalar";
  const lostFocus = document.activeElement === document.body || (previous && previous !== section && previous.contains(document.activeElement));
  if (moveFocus && previous !== section) {
    window.scrollTo(0, 0);
    if (lostFocus) section.querySelector("h2").focus({preventScroll: true});
  }
}

/* Removes everything that belongs to the previously selected scope. */
function resetScoped() {
  epoch += 1;
  nodes = []; edges = []; offset = 0; total = 0; selectedNode = "";
  SCOPED_BOXES.forEach(id => { $(id).replaceChildren(); $(id).removeAttribute("aria-busy"); });
  ["drafts", "conflicts", "compactions", "semantic", "similarity", "merges"].forEach(k => delete pending[k]);
  memoryOffset = 0;
  draftOffset = 0;
  /* Unsaved text must not follow the owner into another scope. */
  closeCreate();
  resetNotes();
  resetWorkflow();
  showScopeChat();
  $("memory-query").value = "";
  $("memory-state").value = "";
  $("route-task").value = "";
  $("filter").value = "";
  $("zoom").value = "1";
  $("plot").removeAttribute("transform");
  $("graph-status").textContent = "";
  $("count").textContent = "";
  $("skill-exception-skill").replaceChildren();
  $("skill-exception-evidence").value = "";
  $("skill-exception-reason").value = "";
  $("purge-preview-result").replaceChildren(empty("Buat pratinjau untuk melihat apa yang akan dihapus. Pratinjau tidak menghapus apa pun."));
  resetDetail();
  draw();
  notify("");
  renderScope();
  renderPending();
}

function clearSession() {
  closeDialog();
  closeConnect();
  chats = [];
  sessionEpoch += 1;
  csrf = ""; scope = ""; pending = {};
  $("project").replaceChildren();
  resetScoped();
  GLOBAL_BOXES.forEach(id => $(id).replaceChildren());
  pending = {};
  $("skill-filter").value = "";
  $("maintenance-policy").textContent = "";
  $("maintenance-override").checked = false;
  syncOverride();
  cancelImportState();
}

function showApp() {
  document.body.classList.add("signed-in");
  $("app").hidden = false;
  $("nav").hidden = false;
  $("shell-scope").hidden = false;
  route(false);
}

/* ---------- Loading ---------- */

async function loadStats() {
  const current = token("stats");
  try {
    const s = await api("/api/v1/stats");
    if (!current()) return;
    const metric = (k, v, attention) => make("div", attention && v ? "metric attention" : "metric", el("small", k), el("b", v));
    $("stats").replaceChildren(
      metric("Memori aktif", s.active_nodes),
      metric("Draf", s.draft_nodes, true),
      metric("Dipertentangkan", s.disputed_nodes, true),
      metric("Disematkan", s.pinned_nodes),
      metric("Menunggu pemadatan", s.pending_compactions, true)
    );
    $("stats-secondary").replaceChildren(
      el("span", "Proyek: " + s.projects),
      el("span", "Relasi: " + s.edges),
      el("span", "Ukuran database: " + size(s.database_bytes)),
      el("span", "Diarsipkan: " + s.archived_nodes),
      el("span", "Agent aktif: " + s.active_agents)
    );
  } catch (e) {
    if (!current()) return;
    $("stats").replaceChildren(errorState(e, loadStats));
    $("stats-secondary").replaceChildren();
  }
}

async function loadProjects() {
  const projects = await api("/api/v1/projects");
  const select = $("project"), old = select.value;
  const personal = new Option("Memori pribadi", "personal");
  const group = document.createElement("optgroup");
  group.label = "Proyek";
  projects.forEach(p => group.append(new Option(p.name + " · " + p.project_id.slice(0, 8), p.scope_id)));
  select.replaceChildren(personal);
  if (projects.length) select.append(group);
  if (old && Array.from(select.options).some(o => o.value === old)) select.value = old;
  else if (desktopMode) {
    try {
      const last = localStorage.getItem("lke-desktop-scope");
      if (last && Array.from(select.options).some(o => o.value === last)) select.value = last;
    } catch (_) {}
  }
  if (scope !== select.value) {
    scope = select.value;
    resetScoped();
  }
  renderScope();
}

async function loadScoped() {
  const started = epoch;
  const steps = [loadNotes, loadNewRecovery, restoreDesktopNote, loadVaultStatus, loadWorkflow, loadChats, loadScopeStats, loadDrafts, loadMemories, () => graph(true), loadConflicts, loadCompactions, loadMerges, loadMergeUndos, loadSimilarityCandidates, loadMaintenanceJobs, loadRetention, loadSkillEvaluation];
  for (const step of steps) {
    if (started !== epoch) return;
    await step();
  }
  if (started === epoch && selectedNode) await detail(selectedNode);
}

async function load() {
  await loadStats();
  try { await loadProjects(); } catch (e) { fail(e); return; }
  const session = csrf;
  await loadScoped();
  for (const step of [loadProviders, loadModels, () => loadSkills(), loadSkillImports, loadAgents, loadBackups, loadAudit]) {
    if (session !== csrf) return;
    await step();
  }
}

/* ---------- Knowledge ---------- */
