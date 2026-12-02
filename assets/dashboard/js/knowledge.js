"use strict";
async function graph(reset) {
  const current = token("graph"), s = scope;
  if (reset) { nodes = []; edges = []; offset = 0; }
  if (!s) { draw(); return; }
  $("more").disabled = true;
  $("graph-status").textContent = "Memuat peta…";
  try {
    const p = await api("/api/v1/graph?" + query({scope_id: s, offset: String(offset), limit: "50"}));
    if (!current()) return;
    total = p.total_nodes;
    nodes = nodes.concat(p.nodes);
    edges = edges.concat(p.edges);
    offset = p.next_offset == null ? -1 : p.next_offset;
    $("graph-status").textContent = total ? "" : "Belum ada memori di sini.";
    $("count").textContent = nodes.length + " dari " + total + " memori dimuat";
    draw();
  } catch (e) {
    if (!current()) return;
    draw();
    $("graph-status").textContent = "Peta gagal dimuat: " + e.message + " Tekan Muat ulang semua untuk mencoba lagi.";
  }
}

function syncMore() {
  const capped = nodes.length >= MAX_GRAPH_NODES;
  $("more").disabled = offset <= 0 || capped;
  $("more-reason").textContent = capped
    ? "Batas tampilan " + MAX_GRAPH_NODES + " memori tercapai."
    : offset < 0 ? "Semua sudah dimuat." : "";
}

const statusClass = status => ["active", "draft", "disputed"].includes(status) ? "s-" + status : "s-other";

/* Deterministic force layout over the loaded page only (at most MAX_GRAPH_NODES). */
function layout(items, links, width, height) {
  const n = items.length;
  const pts = items.map((item, i) => {
    const r = Math.sqrt((i + .5) / n), a = i * 2.399963;
    return {id: item.id, x: r * Math.cos(a), y: r * Math.sin(a), dx: 0, dy: 0};
  });
  const byId = new Map(pts.map(p => [p.id, p]));
  const springs = links.map(e => [byId.get(e.source_id), byId.get(e.target_id)]).filter(([a, b]) => a && b && a !== b);
  const k = 1.6 / Math.sqrt(Math.max(1, n));
  for (let step = 0; step < 160; step++) {
    pts.forEach(p => { p.dx = -p.x * k; p.dy = -p.y * k; });
    for (let i = 0; i < n; i++) {
      for (let j = i + 1; j < n; j++) {
        const a = pts[i], b = pts[j], x = a.x - b.x, y = a.y - b.y, f = k * k / Math.max(1e-4, x * x + y * y);
        a.dx += x * f; a.dy += y * f; b.dx -= x * f; b.dy -= y * f;
      }
    }
    springs.forEach(([a, b]) => {
      const x = a.x - b.x, y = a.y - b.y, f = Math.hypot(x, y) / k * .5;
      a.dx -= x * f; a.dy -= y * f; b.dx += x * f; b.dy += y * f;
    });
    const limit = .12 * (1 - step / 160);
    pts.forEach(p => {
      const d = Math.hypot(p.dx, p.dy) || 1, m = Math.min(d, limit) / d;
      p.x += p.dx * m; p.y += p.dy * m;
    });
  }
  /* Stretch to the canvas, then push apart boxes that would overlap their labels. */
  const padX = Math.min(90, width / 6), padTop = 28, padBottom = 40;
  const place = (key, from, to) => {
    const values = pts.map(p => p[key]), low = Math.min(...values), span = Math.max(...values) - low;
    pts.forEach(p => { p[key] = span ? from + (p[key] - low) / span * (to - from) : (from + to) / 2; });
  };
  place("x", padX, width - padX);
  place("y", padTop, height - padBottom);
  const labelled = n <= MAX_LABELLED_NODES, boxW = labelled ? 160 : 26, boxH = labelled ? 44 : 26;
  const clamp = (v, low, high) => Math.min(high, Math.max(low, v));
  for (let pass = 0; pass < 80; pass++) {
    let moved = false;
    for (let i = 0; i < n; i++) {
      for (let j = i + 1; j < n; j++) {
        const a = pts[i], b = pts[j];
        const ox = boxW - Math.abs(a.x - b.x), oy = boxH - Math.abs(a.y - b.y);
        if (ox <= 0 || oy <= 0) continue;
        moved = true;
        if (ox / boxW < oy / boxH) {
          const push = (a.x < b.x ? -1 : 1) * ox / 2;
          a.x = clamp(a.x + push, padX, width - padX); b.x = clamp(b.x - push, padX, width - padX);
        } else {
          const push = (a.y < b.y ? -1 : 1) * oy / 2;
          a.y = clamp(a.y + push, padTop, height - padBottom); b.y = clamp(b.y - push, padTop, height - padBottom);
        }
      }
    }
    if (!moved) break;
  }
  return byId;
}

function applyZoom() {
  const z = Number($("zoom").value), box = $("graph").viewBox.baseVal;
  const x = box.width / 2, y = box.height / 2;
  $("plot").setAttribute("transform", "translate(" + x + " " + y + ") scale(" + z + ") translate(" + -x + " " + -y + ")");
}

function draw() {
  const g = $("plot");
  const focused = g.contains(document.activeElement) ? document.activeElement.getAttribute("data-id") : null;
  g.replaceChildren();
  const q = $("filter").value.toLowerCase();
  const visible = nodes.filter(n => (n.title + " " + n.key).toLowerCase().includes(q));
  /* One viewBox unit per CSS pixel keeps labels at a readable size. */
  const svg = $("graph"), width = svg.clientWidth || 800, height = svg.clientHeight || 450;
  svg.setAttribute("viewBox", "0 0 " + width + " " + height);
  svg.classList.toggle("dense", visible.length > MAX_LABELLED_NODES);
  applyZoom();
  const pos = layout(visible, edges, width, height);
  edges.forEach(e => {
    const a = pos.get(e.source_id), b = pos.get(e.target_id);
    if (!a || !b) return;
    const l = document.createElementNS(SVG_NS, "line");
    l.setAttribute("class", "edge");
    l.setAttribute("x1", a.x); l.setAttribute("y1", a.y);
    l.setAttribute("x2", b.x); l.setAttribute("y2", b.y);
    const relation = document.createElementNS(SVG_NS, "title");
    relation.textContent = e.relation;
    l.append(relation);
    g.append(l);
  });
  const rows = [];
  visible.forEach(n => {
    const p = pos.get(n.id), v = document.createElementNS(SVG_NS, "g");
    v.setAttribute("class", n.id === selectedNode ? "node selected" : "node");
    v.setAttribute("transform", "translate(" + p.x + " " + p.y + ")");
    v.setAttribute("tabindex", "0");
    v.setAttribute("role", "button");
    v.setAttribute("data-id", n.id);
    v.setAttribute("aria-label", n.title + ", " + label(n.status));
    if (n.id === selectedNode) v.setAttribute("aria-current", "true");
    const c = document.createElementNS(SVG_NS, "circle");
    c.setAttribute("r", "9");
    c.setAttribute("class", statusClass(n.status));
    const t = document.createElementNS(SVG_NS, "text");
    t.setAttribute("y", "24");
    t.textContent = n.title.length > 22 ? n.title.slice(0, 21) + "…" : n.title;
    const tip = document.createElementNS(SVG_NS, "title");
    tip.textContent = n.title;
    v.append(tip, c, t);
    v.addEventListener("click", () => selectNode(n.id));
    v.addEventListener("keydown", e => {
      if (e.key === "Enter" || e.key === " ") { e.preventDefault(); selectNode(n.id); }
    });
    g.append(v);
    if (n.id === focused) v.focus({preventScroll: true});
    const row = button(n.title + " · " + label(n.status), () => selectNode(n.id));
    row.dataset.id = n.id;
    if (n.id === selectedNode) row.setAttribute("aria-current", "true");
    rows.push(make("li", "", row));
  });
  if (nodes.length && !visible.length) rows.push(make("li", "", empty("Tidak ada memori yang cocok.")));
  $("node-list").replaceChildren(...rows);
  if (nodes.length) $("graph-status").textContent = visible.length ? "" : "Tidak ada yang cocok. Coba kata lain atau muat lagi.";
  syncMore();
}

function resetDetail() {
  sequences.set("detail", (sequences.get("detail") || 0) + 1);
  $("detail").replaceChildren(el("h3", "Detail memori"), el("p", "Pilih memori dari daftar atau peta untuk melihat isi, bukti, relasi, dan riwayatnya.", "help"));
}

async function selectNode(id) {
  selectedNode = id;
  document.querySelectorAll(".node").forEach(v => {
    const on = v.getAttribute("data-id") === id;
    v.classList.toggle("selected", on);
    if (on) v.setAttribute("aria-current", "true"); else v.removeAttribute("aria-current");
  });
  document.querySelectorAll("#node-list button, #memory-list button[data-id]").forEach(row => {
    if (row.dataset.id === id) row.setAttribute("aria-current", "true"); else row.removeAttribute("aria-current");
  });
  await detail(id);
  if (window.matchMedia("(max-width:1100px)").matches) $("detail").scrollIntoView({block: "start"});
}

async function detail(id) {
  const box = $("detail"), current = token("detail"), s = scope;
  if (box.querySelector("[data-node]")?.dataset.node !== id) box.replaceChildren(el("p", "Memuat…", "muted"));
  box.setAttribute("aria-busy", "true");
  try {
    const d = await api("/api/v1/nodes/" + enc(id) + "?scope_id=" + enc(s));
    if (!current()) return;
    const n = d.node;
    const heading = el("h3", n.title);
    heading.dataset.node = id;
    heading.tabIndex = -1;
    const tags = make("div", "bar",
      badge("r" + n.revision),
      badge(label(n.state), n.state === "active" ? "ok" : n.state === "draft" ? "warn" : n.state === "disputed" ? "bad" : ""),
      badge(label(d.verification)),
      d.kind ? badge(d.kind) : null,
      badge(d.pinned ? "Disematkan" : "Tidak disematkan", d.pinned ? "info" : "")
    );
    const archived = n.state === "archived";
    const actions = make("div", "bar", archived ? null : button(d.pinned ? "Lepas sematan" : "Sematkan memori", async () => {
      try {
        if (d.pinned) await api("/api/v1/nodes/" + enc(id) + "/pin?scope_id=" + enc(s), {method: "DELETE"});
        else await post("/api/v1/nodes/" + enc(id) + "/pin", {scope_id: s, reason: "Pinned from owner dashboard"});
        notify(d.pinned ? "Sematan dilepas." : "Memori disematkan.");
        await load();
      } catch (e) { fail(e); }
    }));
    if (n.state === "draft") actions.append(button("Konfirmasi revisi", async () => {
      try {
        await post("/api/v1/nodes/" + enc(id) + "/review?scope_id=" + enc(s), {scope_id: s, expected_revision: n.revision});
        notify("Revisi diaktifkan.");
        await load();
      } catch (e) { fail(e); }
    }, "primary"));
    if (archived) actions.append(button("Pulihkan sebagai draf", async () => {
      if (!await ask("Memori kembali menjadi draf dan perlu dikonfirmasi lagi sebelum dipakai.", {title: "Pulihkan memori", ok: "Pulihkan"})) return;
      try {
        await post("/api/v1/nodes/" + enc(id) + "/restore", {scope_id: s, expected_revision: n.revision});
        notify("Memori dipulihkan sebagai draf.");
        await load();
      } catch (e) { fail(e); }
    }, "primary"));
    const editable = n.state === "active" || n.state === "draft";
    const sources = el("ul", "");
    d.sources.forEach(x => sources.append(el("li", x)));
    if (!d.sources.length) sources.append(el("li", "Belum ada sumber tercatat"));
    const history = make("div", "list");
    d.revisions.forEach(r => {
      const a = record("r" + r.revision, badge(label(r.status)));
      a.append(meta(r.title));
      const extra = [r.verification ? "Verifikasi: " + label(r.verification) : "", r.created_at ? "Dibuat " + when(r.created_at) : ""].filter(Boolean);
      if (extra.length) a.append(meta(extra.join(" · ")));
      if (r.sources && r.sources.length) a.append(meta("Bukti: " + r.sources.join(" · ")));
      if (r.content) a.append(disclosure("Lihat isi", el("div", r.content, "content")));
      history.append(a);
    });
    const hadFocus = box.contains(document.activeElement);
    box.replaceChildren(heading, meta(n.key), tags, actions, el("h4", "Isi saat ini"), el("div", n.content, "content"),
      el("h4", "Bukti"), sources, el("h4", "Relasi"), relationList(d.relations),
      el("h4", "Riwayat revisi (5 terbaru)"), history,
      ...(editable ? [correctionForm(s, n), archiveForm(s, n, d.pinned)] : []));
    box.removeAttribute("aria-busy");
    if (hadFocus) heading.focus({preventScroll: true});
  } catch (e) {
    if (!current()) return;
    box.removeAttribute("aria-busy");
    box.replaceChildren(errorState(e, () => detail(id)));
  }
}

function relationList(relations) {
  const items = relations?.items || [];
  if (!items.length) return meta("Belum ada relasi.");
  const list = make("ul", "rows");
  items.forEach(r => {
    const open = button("", () => selectNode(r.node_id));
    open.append(el("strong", r.title),
      meta((r.direction === "outgoing" ? "memori ini → " : "← memori ini · ") + r.relation + " · " + label(r.state) + " · bukti: " + r.evidence_count));
    list.append(make("li", "", open));
  });
  if (relations.truncated) list.append(make("li", "", meta("Hanya 20 relasi pertama yang ditampilkan.")));
  return list;
}

function correctionForm(s, n) {
  const title = document.createElement("input"), content = document.createElement("textarea"), source = document.createElement("input");
  title.maxLength = 512; title.value = n.title;
  content.rows = 8; content.maxLength = 16384; content.value = n.content;
  source.maxLength = 1024;
  const save = button("Simpan koreksi", async () => {
    if (!title.value.trim() || !content.value.trim()) return notify("Judul dan isi wajib diisi.", true);
    if (title.value === n.title && content.value === n.content) return notify("Tidak ada perubahan untuk disimpan.", true);
    if (!await ask("Koreksi disimpan sebagai revisi baru yang aktif dan dikonfirmasi pemilik. Revisi lama tetap tersimpan.", {title: "Simpan koreksi", ok: "Simpan"})) return;
    try {
      await post("/api/v1/nodes/" + enc(n.id) + "/correct", {scope_id: s, expected_revision: n.revision, title: title.value, content: content.value, source_ref: source.value.trim() || null});
      notify("Koreksi disimpan sebagai revisi baru.");
      await load();
    } catch (e) { fail(e); }
  }, "primary");
  const box = disclosure("Koreksi isi", field("Judul", title), field("Isi", content),
    field("Referensi bukti (opsional)", source), make("div", "bar", save));
  box.className = "form-block";
  return box;
}

function archiveForm(s, n, pinned) {
  const reason = document.createElement("input");
  reason.maxLength = 512;
  const go = button("Arsipkan memori", async () => {
    if (!reason.value.trim()) return notify("Alasan pengarsipan wajib diisi.", true);
    if (!await ask("Memori tidak lagi muncul di pencarian agent. Revisi dan bukti tidak dihapus, dan bisa dipulihkan.", {title: "Arsipkan memori", ok: "Arsipkan", danger: true})) return;
    try {
      await post("/api/v1/nodes/" + enc(n.id) + "/archive", {scope_id: s, expected_revision: n.revision, reason: reason.value.trim()});
      notify("Memori diarsipkan.");
      await load();
    } catch (e) { fail(e); }
  }, "danger");
  go.disabled = pinned;
  const box = disclosure("Arsipkan", meta(pinned ? "Lepas sematan dulu sebelum mengarsipkan." : "Ditolak bila masih ada tinjauan yang terbuka untuk memori ini."),
    field("Alasan", reason), make("div", "bar", go));
  box.className = "form-block";
  return box;
}

/* ---------- Owner entry ---------- */

function closeCreate() {
  $("create-form").reset();
  $("create-form").hidden = true;
  $("create-open").hidden = false;
}

function openCreate() {
  if (!scope) return notify("Pilih memori pribadi atau sebuah proyek dulu.", true);
  $("create-target").textContent = "Disimpan ke: " + scopeName();
  $("create-form").hidden = false;
  $("create-open").hidden = true;
  $("create-title").focus();
}

async function submitCreate() {
  const form = $("create-form"), s = scope, session = csrf;
  if (form.getAttribute("aria-busy") === "true") return;
  const title = $("create-title").value.trim(), content = $("create-content").value;
  if (!title || !content.trim()) return notify("Judul dan isi wajib diisi.", true);
  form.setAttribute("aria-busy", "true");
  try {
    const r = await post("/api/v1/memories", {scope_id: s, kind: $("create-kind").value, title, content, source_ref: $("create-source").value.trim() || null});
    if (session !== csrf || s !== scope) return;
    closeCreate();
    $("memory-query").value = "";
    $("memory-state").value = "";
    memoryOffset = 0;
    selectedNode = r.node.id;
    notify("Pengetahuan disimpan.");
    await load();
  } catch (e) {
    if (e.status === 409) notify("Sudah ada memori dengan judul itu. Ubah judulnya, atau koreksi memori yang lama.", true);
    else if (e.status === 400) notify("Ditolak. Periksa panjang isi, jangan pakai alamat absolut sebagai sumber, dan jangan masukkan rahasia.", true);
    else fail(e);
  }
  finally { form.removeAttribute("aria-busy"); }
}

/* ---------- Memory list ---------- */

async function loadMemories() {
  const s = scope;
  await loadInto("memory-list", async () => {
    if (!s) return [empty("Pilih memori pribadi atau sebuah proyek.")];
    const params = query({scope_id: s, offset: String(memoryOffset), limit: "25"});
    const text = $("memory-query").value.trim(), state = $("memory-state").value;
    if (text) params.set("query", text);
    if (state) params.set("state", state);
    const r = await api("/api/v1/memories?" + params);
    const turn = to => () => { memoryOffset = to; return loadMemories(); };
    if (!r.memories.length) {
      const out = [empty(text || state ? "Tidak ada memori yang cocok." : "Belum ada memori di sini.")];
      if (memoryOffset) out.push(make("div", "bar", button("Kembali ke awal", turn(0))));
      return out;
    }
    const list = make("ul", "rows");
    r.memories.forEach(m => {
      const open = button("", () => selectNode(m.id));
      open.dataset.id = m.id;
      if (m.id === selectedNode) open.setAttribute("aria-current", "true");
      open.append(
        make("span", "", el("strong", m.title),
          badge(label(m.state), m.state === "active" ? "ok" : m.state === "draft" ? "warn" : m.state === "disputed" ? "bad" : ""),
          m.pinned ? badge("Disematkan") : null),
        meta(m.excerpt),
        meta(m.kind + " · " + m.key + " · r" + m.revision + " · " + when(m.updated_at)));
      list.append(make("li", "", open));
    });
    const pager = make("div", "bar",
      meta((memoryOffset + 1) + "–" + (memoryOffset + r.memories.length) + " dari " + r.total));
    if (memoryOffset) pager.append(button("Sebelumnya", turn(Math.max(0, memoryOffset - 25))));
    if (r.next_offset != null) pager.append(button("Berikutnya", turn(r.next_offset)));
    return [list, pager];
  }, loadMemories);
}

/* ---------- Draft queue ---------- */

/* A draft that changed underneath the owner is reloaded, never acted on blindly. */
async function draftAction(request, done) {
  const session = csrf, s = scope;
  try {
    await request();
    notify(done);
  } catch (e) {
    if (e.status === 409) notify("Draf ini tidak bisa diproses, mungkin sudah berubah atau masih punya tinjauan terbuka. Daftar dimuat ulang.", true);
    else fail(e);
  }
  if (session === csrf && s === scope) await load();
}

function draftCard(s, d) {
  const previous = d.previous;
  const card = record(d.title, badge(d.kind), badge(previous ? "Mengubah r" + previous.revision : "Baru", previous ? "warn" : "info"));
  card.append(
    meta("r" + d.revision + " · " + label(d.verification) + " · " + when(d.created_at)),
    el("div", d.content, "content"),
    meta("Bukti: " + (d.sources.join(" · ") || "belum ada sumber tercatat"))
  );
  if (previous) {
    const before = disclosure("Teks sebelumnya (r" + previous.revision + " · " + label(previous.verification) + ")", meta(previous.title), el("div", previous.content, "content"));
    before.open = true;
    card.append(before);
  }
  const node = "/api/v1/nodes/" + enc(d.id);
  const actions = make("div", "bar", button("Konfirmasi", () => draftAction(
    () => post(node + "/review?scope_id=" + enc(s), {scope_id: s, expected_revision: d.revision}),
    "Draf dikonfirmasi dan sekarang aktif."), "primary"));
  if (previous) actions.append(button("Kembalikan teks sebelumnya", async () => {
    if (!await ask("Teks r" + previous.revision + " disimpan sebagai revisi baru yang aktif dan dikonfirmasi Anda. Draf ini tetap ada di riwayat.", {title: "Kembalikan teks sebelumnya", ok: "Kembalikan"})) return;
    await draftAction(() => post(node + "/correct", {scope_id: s, expected_revision: d.revision, title: previous.title, content: previous.content, source_ref: null}), "Teks sebelumnya dipakai kembali.");
  }));
  const reject = button("Arsipkan", async () => {
    const text = previous
      ? "Seluruh memori ini disembunyikan dari agent, termasuk teks sebelumnya. Jika hanya perubahannya yang salah, pakai Kembalikan teks sebelumnya. Bisa dipulihkan nanti."
      : "Draf ini disembunyikan dari agent. Isi dan bukti tidak dihapus, dan bisa dipulihkan.";
    if (!await ask(text, {title: "Arsipkan draf", ok: "Arsipkan", danger: true})) return;
    await draftAction(() => post(node + "/archive", {scope_id: s, expected_revision: d.revision, reason: "Draf ditolak saat tinjauan"}), "Draf diarsipkan.");
  }, "danger");
  reject.disabled = d.pinned;
  actions.append(reject, button("Lihat detail", () => { location.hash = "#/knowledge/list"; return selectNode(d.id); }));
  card.append(actions);
  if (d.pinned) card.append(meta("Memori disematkan. Lepas sematan di detail sebelum mengarsipkan."));
  return card;
}

async function loadDrafts() {
  const s = scope;
  await loadInto("drafts", async () => {
    if (!s) return [empty("Pilih memori pribadi atau sebuah proyek.")];
    const r = await api("/api/v1/drafts?" + query({scope_id: s, offset: String(draftOffset), limit: "10"}));
    if (s === scope) count("drafts", r.total);
    const turn = to => () => { draftOffset = to; return loadDrafts(); };
    if (!r.drafts.length) {
      const out = [empty("Tidak ada draf yang menunggu di sini.")];
      if (draftOffset) out.push(make("div", "bar", button("Kembali ke awal", turn(0))));
      return out;
    }
    const out = r.drafts.map(d => draftCard(s, d));
    const pager = make("div", "bar", meta((draftOffset + 1) + "–" + (draftOffset + r.drafts.length) + " dari " + r.total + ", terlama dulu"));
    if (draftOffset) pager.append(button("Sebelumnya", turn(Math.max(0, draftOffset - 10))));
    if (r.next_offset != null) pager.append(button("Berikutnya", turn(r.next_offset)));
    out.push(pager);
    return out;
  }, loadDrafts);
}

/* Scope draft count for the overview, and quota usage. */
async function loadScopeStats() {
  const s = scope;
  await loadInto("quota", async () => {
    if (!s) return [empty("Pilih memori pribadi atau sebuah proyek.")];
    const r = await api("/api/v1/memory-stats?" + query({scope_id: s}));
    if (s === scope) count("drafts", r.draft_nodes);
    const meter = (text, value, max) => {
      const bar = document.createElement("progress");
      bar.max = max; bar.value = value;
      bar.setAttribute("aria-label", text);
      return make("div", "list", meta(text), bar);
    };
    return [
      meter("Seluruh penyimpanan: " + size(r.global_used_bytes) + " dari " + size(r.quota_bytes), r.global_used_bytes, r.quota_bytes),
      meter("Jumlah memori di sini: " + r.total_nodes + " dari 20000", r.total_nodes, 20000),
      meta("Isi memori terpilih: " + size(r.scope_bytes) + " · relasi " + r.edges + " · sesi aktif " + r.active_sessions)
    ];
  }, loadScopeStats, forget("drafts"));
}

/* ---------- Agents and backups ---------- */
