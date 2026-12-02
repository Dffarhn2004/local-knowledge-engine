"use strict";
const MCP_URL = "http://127.0.0.1:7890/mcp";
const CLIENTS = {
  claude: {label: "Claude Code", name: "claude-code", env: "LKE_CLAUDE_TOKEN"},
  codex: {label: "Codex CLI", name: "codex-cli", env: "LKE_CODEX_TOKEN"},
  cursor: {label: "Cursor", name: "cursor", env: "LKE_CURSOR_TOKEN"}
};

/* Configuration only ever names an environment variable, never the credential. */
function clientSteps(client) {
  const env = CLIENTS[client].env;
  const setEnv = {title: "Buka PowerShell di folder proyek, jalankan ini, lalu tempel kredensial", code: "$env:" + env + " = Read-Host \"Tempel kredensial agent\""};
  const config = headers => JSON.stringify({mcpServers: {lke: {...(client === "claude" ? {type: "http"} : {}), url: MCP_URL, headers: {Authorization: headers}}}}, null, 2);
  if (client === "codex") return [
    setEnv,
    {title: "Daftarkan server (cukup sekali per komputer)", code: "codex mcp add lke --url " + MCP_URL + " --bearer-token-env-var " + env},
    {title: "Jalankan Codex dari PowerShell yang sama", code: "codex"}
  ];
  if (client === "cursor") return [
    {title: "Simpan sebagai .cursor/mcp.json di folder proyek (gabungkan jika file sudah ada)", code: config("Bearer ${env:" + env + "}")},
    setEnv,
    {title: "Tutup Cursor, lalu buka dari PowerShell yang sama", code: "cursor ."}
  ];
  return [
    {title: "Simpan sebagai .mcp.json di folder proyek (gabungkan jika file sudah ada)", code: config("Bearer ${" + env + "}")},
    setEnv,
    {title: "Jalankan Claude Code dari PowerShell yang sama, setujui server lke, lalu cek dengan /mcp", code: "claude"}
  ];
}

async function copyText(value, what) {
  try {
    await navigator.clipboard.writeText(value);
    notify(what + " disalin.");
  } catch (_) {
    notify("Browser menolak menyalin. Pilih teksnya lalu salin manual.", true);
  }
}

function closeConnect() {
  $("connect-form").reset();
  $("connect-form").hidden = true;
  $("connect-folder").hidden = true;
  $("connect-scope").replaceChildren();
  $("connect-result").replaceChildren();
  $("connect-result").hidden = true;
  $("connect-open").hidden = false;
}

async function openConnect() {
  const session = csrf;
  let projects;
  try { projects = await api("/api/v1/projects"); } catch (e) { fail(e); return; }
  if (session !== csrf) return;
  closeConnect();
  const select = $("connect-scope");
  projects.forEach(p => select.append(new Option(p.name + " · " + p.project_id.slice(0, 8), p.scope_id)));
  select.append(new Option("Memori pribadi", "personal"), new Option("Daftarkan folder proyek baru…", "new"));
  select.value = projects.some(p => p.scope_id === scope) ? scope : projects.length ? projects[0].scope_id : "new";
  $("connect-name").value = CLIENTS[$("connect-client").value].name;
  $("connect-form").hidden = false;
  $("connect-open").hidden = true;
  syncConnect();
  select.focus();
}

function syncConnect() {
  $("connect-folder").hidden = $("connect-scope").value !== "new";
}

function showCredential(issued, client, target) {
  const secret = document.createElement("input");
  secret.type = "password";
  secret.readOnly = true;
  secret.autocomplete = "off";
  secret.value = issued.credential;
  const reveal = button("Tampilkan", () => {
    secret.type = secret.type === "password" ? "text" : "password";
    reveal.textContent = secret.type === "password" ? "Tampilkan" : "Sembunyikan";
  });
  const card = record("Kredensial untuk " + CLIENTS[client].label + " dibuat", badge("Tampil sekali", "warn"));
  card.append(
    meta("Akses: " + target + (issued.skills ? " · boleh membaca skill" : "")),
    field("Kredensial", secret, true),
    make("div", "bar", reveal, button("Salin kredensial", () => copyText(secret.value, "Kredensial"), "primary")),
    el("p", "Salin sekarang. Setelah ditutup atau pindah halaman, kredensial tidak bisa dilihat lagi. Jangan menempelkannya ke file proyek atau chat.", "hint")
  );
  const steps = clientSteps(client).map((step, index) => {
    const block = record((index + 1) + ". " + step.title);
    block.append(el("pre", step.code, "content"), make("div", "bar", button("Salin", () => copyText(step.code, "Perintah"))));
    return block;
  });
  const done = button("Selesai, sudah saya salin", () => { closeConnect(); $("connect-open").focus(); });
  $("connect-result").replaceChildren(card, ...steps, meta("Server LKE harus tetap berjalan saat agent dipakai."), make("div", "bar", done));
  $("connect-form").hidden = true;
  $("connect-result").hidden = false;
  $("connect-result").focus();
}

async function submitConnect() {
  const form = $("connect-form");
  if (form.getAttribute("aria-busy") === "true") return;
  const client = $("connect-client").value, name = $("connect-name").value.trim(), skills = $("connect-skills").checked;
  let target = $("connect-scope").value;
  const folder = $("connect-path").value.trim(), projectName = $("connect-project-name").value.trim();
  if (!name) return notify("Isi nama agent.", true);
  if (target === "new" && !folder) return notify("Isi alamat folder proyek.", true);
  const where = target === "new" ? "folder " + folder : $("connect-scope").selectedOptions[0].textContent;
  const session = csrf;
  form.setAttribute("aria-busy", "true");
  try {
    if (!await ask("Buat kredensial \"" + name + "\" dengan akses baca dan tulis draf ke " + where + (skills ? ", ditambah izin membaca skill" : "") + "?", {title: "Sambungkan agent", ok: "Buat kredensial"})) return;
    let label = where;
    if (target === "new") {
      let project;
      try {
        project = await post("/api/v1/projects", {path: folder, name: projectName || null});
      } catch (e) {
        return notify("Folder tidak bisa didaftarkan. Pastikan alamatnya lengkap dan foldernya ada.", true);
      }
      if (session !== csrf) return;
      target = project.scope_id;
      label = project.name + " (" + (project.created ? "baru didaftarkan" : "sudah terdaftar") + ")";
      await loadProjects();
    }
    const issued = await post("/api/v1/agents", {scope_id: target, name, skills});
    if (session !== csrf) return;
    showCredential(issued, client, label);
    notify("Kredensial dibuat.");
    await loadAgents();
    await loadStats();
  } catch (e) { fail(e); }
  finally { form.removeAttribute("aria-busy"); }
}

async function loadAgents() {
  await loadInto("agent-list", async () => {
    const r = await api("/api/v1/agents");
    if (!r.agents.length) return [empty("Belum ada agent terdaftar.")];
    const out = r.agents.map(agent => {
      const revoked = agent.revoked_at != null;
      const a = record(agent.name, badge(revoked ? "Dicabut" : "Aktif", revoked ? "bad" : "ok"));
      const grants = agent.grants.map(g => (g.plane === "personal" ? "Memori pribadi" : g.plane === "master" ? "Master Brain" : g.project_name || g.scope_id)
        + (g.can_write ? " (baca, tulis)" : " (baca)"));
      a.append(meta("Akses: " + (grants.join(" · ") || "tidak ada")),
        meta("Dibuat " + when(agent.created_at) + (revoked ? " · dicabut " + when(agent.revoked_at) : "")),
        meta("Sesi terakhir: " + (agent.last_session_at ? when(agent.last_session_at) : "belum tercatat")
          + " · tulisan tercatat: " + agent.recorded_writes + (agent.last_write_at ? " (terakhir " + when(agent.last_write_at) + ")" : "")),
        meta("ID " + agent.agent_id));
      if (!revoked) {
        const actions = make("div", "bar");
        const reads = agent.grants.some(g => g.plane === "master");
        if (agent.grants.some(g => g.plane !== "master")) actions.append(button(reads ? "Cabut izin skill" : "Izinkan baca skill", async () => {
          const text = reads
            ? "Agent " + agent.name + " tidak lagi bisa membaca skill. Akses memorinya tetap."
            : "Agent " + agent.name + " akan bisa membaca semua skill yang sudah Anda setujui. Hanya baca.";
          if (!await ask(text, {title: reads ? "Cabut izin skill" : "Izinkan baca skill", ok: "Lanjutkan"})) return;
          try {
            await post("/api/v1/agents/" + enc(agent.agent_id) + "/skills", {enabled: !reads});
            notify(reads ? "Izin skill dicabut." : "Agent sekarang bisa membaca skill.");
          } catch (e) { fail(e); }
          await loadAgents();
        }));
        actions.append(button("Cabut akses", async () => {
          if (!await ask("Cabut akses " + agent.name + "? Kredensialnya langsung berhenti berlaku dan tidak bisa diaktifkan lagi.", {title: "Cabut akses agent", ok: "Cabut akses", danger: true})) return;
          try {
            await api("/api/v1/agents/" + enc(agent.agent_id) + "/revoke", {method: "POST"});
            notify("Akses " + agent.name + " dicabut.");
          } catch (e) { fail(e); }
          await loadAgents();
          await loadStats();
        }, "danger"));
        a.append(actions);
      }
      return a;
    });
    if (r.truncated) out.push(meta("Hanya 100 agent pertama yang ditampilkan."));
    return out;
  }, loadAgents);
}

async function loadBackups() {
  await loadInto("backup-list", async () => {
    const r = await api("/api/v1/backups");
    if (!r.backups.length) return [empty("Belum ada backup.")];
    const out = r.backups.map(b => {
      const a = record(b.name);
      a.append(meta(size(b.bytes) + " · " + when(b.modified_at)));
      return a;
    });
    out.unshift(meta("Total " + r.total + " file di folder backup." + (r.total > r.backups.length ? " Menampilkan " + r.backups.length + " terbaru." : "")));
    return out;
  }, loadBackups);
}

async function createBackup() {
  try {
    const r = await api("/api/v1/backups", {method: "POST"});
    notify("Backup terverifikasi dibuat: " + r.name);
    await loadBackups();
  } catch (e) { fail(e); }
}

async function previewRoute() {
  const s = scope, task = $("route-task").value.trim();
  if (!task) return notify("Isi deskripsi tugas dulu.", true);
  await loadInto("route-result", async () => {
    const r = await post("/api/v1/skills/route-preview", {scope_id: s, task, task_type: $("route-type").value || null});
    const out = r.selected.map(item => {
      const a = record(item.key, badge("v" + item.revision));
      a.append(meta("Alasan: " + item.reason));
      return a;
    });
    if (!out.length) out.push(empty("Tidak ada skill aktif yang cocok dengan tugas ini."));
    if (r.deferred.length) out.push(meta("Ditunda karena batas: " + r.deferred.join(", ")));
    if (r.conflicts.length) out.push(meta("Dilewati: " + r.conflicts.join(" · ")));
    if (r.exceptions.length) out.push(meta("Pengecualian proyek: " + r.exceptions.map(x => x.skill_id + " v" + x.version).join(", ")));
    return out;
  }, previewRoute);
}

/* ---------- Theme ---------- */

const THEMES = {system: "Sistem", light: "Terang", dark: "Gelap"};
let theme = "system";
function applyTheme(value, remember) {
  theme = Object.hasOwn(THEMES, value) ? value : "system";
  if (theme === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
  $("theme").textContent = "Tema: " + THEMES[theme];
  if (!remember) return;
  try { localStorage.setItem("lke-theme", theme); } catch (_) {}
}
function localThemeCommand(text) {
  const match = text.toLowerCase().trim().match(/^\/?(?:ganti ke |pakai )?(?:(?:mode|tema) (gelap|terang|sistem|malam)|(light|dark|night) mode)[.!]?$/);
  if (!match) return null;
  return {gelap: "dark", malam: "dark", dark: "dark", night: "dark", terang: "light", light: "light", sistem: "system"}[match[1] || match[2]];
}

/* ---------- Chat ---------- */

const PROVIDERS = {
  codex: {name: "Codex (ChatGPT)", company: "OpenAI", command: "codex login"}
};
/* Saved chats come from the server; id stays null until the first answer is stored. */
let chats = [], activeChat = null, chatSerial = 0;

function createChat(saved) {
  chatSerial += 1;
  const chat = {key: chatSerial, id: saved?.thread_id || null, scope, title: saved?.title || "Chat baru", count: saved?.messages || 0, loaded: !saved, pending: "", consent: false, personal: false, log: make("div", "chat-log")};
  chat.log.setAttribute("role", "log");
  chat.log.setAttribute("aria-live", "polite");
  chat.log.setAttribute("aria-label", "Percakapan");
  chat.log.tabIndex = 0;
  return chat;
}
function openChat(chat) {
  activeChat = chat;
  $("chat-input").value = "";
  renderChat();
  if (chat && !chat.loaded) loadChatMessages(chat);
}
function newChat() {
  if (!scope) return;
  /* Reuse an untouched draft instead of piling up empty entries. */
  let draft = chats.find(c => c.scope === scope && !c.id && !c.pending && !c.log.hasChildNodes());
  if (!draft) { draft = createChat(); chats.unshift(draft); }
  openChat(draft);
}
/* Called when the selected memory changes; the list itself is fetched by loadChats. */
function showScopeChat() {
  activeChat = null;
  $("chat-input").value = "";
  renderChat();
}
async function loadChats() {
  const s = scope, current = token("chat-threads");
  if (!s) return;
  try {
    const saved = await api("/api/v1/chat/threads?" + query({scope_id: s}));
    if (!current()) return;
    const mine = chats.filter(c => c.scope === s);
    const merged = saved.map(item => {
      const known = mine.find(c => c.id === item.thread_id);
      if (!known) return createChat(item);
      known.title = item.title;
      known.count = item.messages;
      return known;
    });
    const unsaved = mine.filter(c => !c.id);
    chats = [...unsaved, ...merged, ...chats.filter(c => c.scope !== s)];
    if (!activeChat || !chats.includes(activeChat) || activeChat.scope !== s) {
      const first = chats.find(c => c.scope === s);
      if (first) openChat(first); else newChat();
    } else renderChat();
  } catch (e) {
    if (!current()) return;
    $("chat-status").textContent = "Riwayat gagal dimuat: " + e.message;
    if (!activeChat) newChat();
  }
}
async function loadChatMessages(chat) {
  chat.loaded = true;
  chat.loading = true;
  chat.log.replaceChildren(el("p", "Memuat…", "muted"));
  try {
    const messages = await api("/api/v1/chat/threads/" + enc(chat.id) + "?" + query({scope_id: chat.scope}));
    if (!chats.includes(chat)) return;
    chat.loading = false;
    chat.log.replaceChildren();
    messages.forEach(m => {
      const box = bubble(chat, m.role, m.body);
      if (m.role === "agent") box.append(meta((PROVIDERS[m.provider]?.name || "Assistant sebelumnya") + " · " + when(m.created_at)
        + (m.proposals ? " · " + m.proposals + " usulan tidak disimpan, minta lagi bila perlu" : "")));
    });
  } catch (e) {
    if (!chats.includes(chat)) return;
    chat.loading = false;
    chat.loaded = false;
    chat.log.replaceChildren(errorState(e, () => loadChatMessages(chat)));
  }
}
function renderChat() {
  const chat = activeChat;
  $("chat-list").replaceChildren(...chats.filter(c => c.scope === scope).map(c => {
    const open = button("", () => openChat(c));
    if (c === chat) open.setAttribute("aria-current", "true");
    open.append(el("strong", c.title), meta(c.pending ? "Menunggu jawaban…" : c.count ? c.count / 2 + " tanya jawab" : "Belum disimpan"));
    return make("li", "", open);
  }));
  $("chat-title").textContent = chat ? chat.title : "Chat";
  $("chat-log").replaceChildren(...(chat ? [chat.log] : []));
  $("chat-consent").checked = Boolean(chat?.consent);
  $("chat-personal").checked = Boolean(chat?.personal);
  $("chat-personal-row").hidden = scope !== "personal";
  $("chat-send").disabled = !chat || Boolean(chat.pending);
  $("chat-status").textContent = chat?.pending || "";
}
function syncConsent() {
  const provider = PROVIDERS[$("chat-provider").value];
  $("chat-consent-text").textContent = "Saya setuju pesan dan cuplikan memori terpilih dikirim ke " + (provider ? provider.company : "penyedia agent");
}
function bubble(chat, who, text) {
  const box = make("div", who === "owner" ? "bubble owner" : "bubble", el("p", text));
  chat.log.append(box);
  chat.log.scrollTop = chat.log.scrollHeight;
  return box;
}

function providerCard(p) {
  const info = PROVIDERS[p.id];
  const ready = p.available && p.subscription;
  const a = record(info.name, badge(ready ? "Siap dipakai" : !p.available ? "Tidak ditemukan" : p.logged_in ? "Bukan langganan" : "Belum login", ready ? "ok" : "warn"));
  if (!p.available) {
    a.append(meta("Pasang aplikasinya di komputer ini, lalu tekan Periksa ulang."));
    return a;
  }
  a.append(meta(ready ? "Login dengan langganan" + (p.plan ? " (" + p.plan + ")" : "")
    : p.logged_in ? "Login saat ini memakai API berbayar, jadi tidak dipakai untuk chat." : "Tekan Login, lalu selesaikan di browser."));
  a.append(make("div", "bar", button(p.logged_in ? "Login ulang" : "Login", async () => {
    if (!await ask("Membuka halaman login " + info.company + " di browser. Akun yang dipilih akan dipakai " + info.name + " di komputer ini, termasuk di luar LKE.", {title: "Login " + info.name, ok: "Buka login"})) return;
    try {
      await api("/api/v1/chat/providers/" + p.id + "/login", {method: "POST"});
      notify("Selesaikan login di browser, lalu tekan Periksa ulang.");
    } catch (e) { fail(e); }
  }, ready ? "" : "primary")));
  a.append(disclosure("Login lewat terminal", meta("Jika browser tidak terbuka, jalankan:"), el("div", info.command, "content")));
  return a;
}

async function loadProviders() {
  await loadInto("providers", async () => {
    const list = await api("/api/v1/chat/providers");
    const select = $("chat-provider"), previous = select.value;
    select.replaceChildren(...list.map(p => {
      const ready = p.available && p.subscription;
      const option = new Option(PROVIDERS[p.id].name + (ready ? "" : " · belum siap"), p.id);
      option.disabled = !ready;
      return option;
    }));
    const usable = list.filter(p => p.available && p.subscription).map(p => p.id);
    select.value = usable.includes(previous) ? previous : usable[0] || "";
    syncConsent();
    return list.map(providerCard);
  }, loadProviders);
}

async function sendChat() {
  const chat = activeChat, text = $("chat-input").value.trim();
  if (!chat || !text || chat.pending || chat.loading) return;
  const local = localThemeCommand(text);
  if (local) {
    applyTheme(local, true);
    bubble(chat, "owner", text);
    bubble(chat, "agent", "Tema diganti ke " + THEMES[local] + ".");
    $("chat-input").value = "";
    return;
  }
  const provider = $("chat-provider").value;
  if (!provider) return notify("Belum ada agent yang siap. Buka halaman Agent untuk login.", true);
  if (!chat.consent) return notify("Centang persetujuan pengiriman data dulu.", true);
  if (chat.scope === "personal" && !chat.personal) return notify("Memori pribadi perlu izin terpisah.", true);
  if (!chat.count) chat.title = text.slice(0, 40);
  chat.pending = "Menunggu " + PROVIDERS[provider].name + "… bisa beberapa menit.";
  bubble(chat, "owner", text);
  $("chat-input").value = "";
  renderChat();
  try {
    const r = await post("/api/v1/chat", {scope_id: chat.scope, provider, message: text, thread_id: chat.id, consent: true, allow_personal: chat.personal});
    if (!chats.includes(chat)) return;
    const box = bubble(chat, "agent", r.reply);
    r.actions.forEach(action => box.append(proposalCard(chat.scope, action)));
    box.append(meta(PROVIDERS[r.provider].name + " · " + r.sent_memories + " memori dikirim" + (r.dropped_actions ? " · " + r.dropped_actions + " usulan tidak sah dibuang" : "")));
    if (r.saved) { chat.id = r.thread_id; chat.count += 2; }
    else notify("Jawaban tidak disimpan karena chat sudah dihapus.", true);
  } catch (e) {
    if (!chats.includes(chat)) return;
    bubble(chat, "agent", "Gagal: " + e.message);
    if (chat === activeChat) $("chat-input").value = text;
  } finally {
    chat.pending = "";
    if (chats.includes(chat)) {
      const draft = $("chat-input").value;
      renderChat();
      $("chat-input").value = draft;
      if (chat === activeChat) chat.log.scrollTop = chat.log.scrollHeight;
    }
  }
}
/* One card per proposal. Nothing changes until its button is pressed and confirmed. */
function proposalCard(s, action) {
  const card = make("div", "proposal");
  const run = (name, work, cls) => {
    const control = button(name, async () => {
      if (s !== scope) return notify("Pilihan memori sudah berganti; minta usulan baru.", true);
      try {
        if (await work() === false) return;
        control.disabled = true;
        control.textContent = "Selesai";
      } catch (e) { fail(e); }
    }, cls || "primary");
    return make("div", "bar", control);
  };
  const input = (value, max) => {
    const e = document.createElement("input");
    e.value = value; e.maxLength = max;
    return e;
  };
  if (action.type === "theme") {
    card.append(el("h4", "Ganti tema ke " + THEMES[action.value]), run("Terapkan", async () => applyTheme(action.value, true)));
  } else if (action.type === "navigate") {
    card.append(el("h4", "Buka " + action.to.slice(2)), run("Buka", async () => { location.hash = action.to; return false; }));
  } else if (action.type === "create_backup") {
    card.append(el("h4", "Buat backup database"), run("Buat backup", async () => {
      if (!await ask("Buat backup terverifikasi seluruh database?", {title: "Buat backup", ok: "Buat"})) return false;
      const r = await api("/api/v1/backups", {method: "POST"});
      notify("Backup dibuat: " + r.name);
      await loadBackups();
    }));
  } else if (action.type === "rewrite_memory") {
    const title = input(action.title, 512), content = document.createElement("textarea");
    content.rows = 6; content.maxLength = 16384; content.value = action.content;
    card.append(el("h4", "Tulis ulang: " + action.current_title),
      disclosure("Isi sekarang (r" + action.expected_revision + ")", el("div", action.current_content, "content")),
      field("Judul baru", title), field("Isi baru (periksa, bisa diedit)", content),
      run("Setujui sebagai revisi baru", async () => {
        if (!await ask("Teks usulan agent disimpan sebagai revisi baru yang Anda konfirmasi. Revisi lama tetap tersimpan.", {title: "Setujui penulisan ulang", ok: "Simpan"})) return false;
        await post("/api/v1/nodes/" + enc(action.node_id) + "/correct", {scope_id: s, expected_revision: action.expected_revision, title: title.value, content: content.value, source_ref: null});
        notify("Revisi baru disimpan.");
        await load();
      }));
  } else if (action.type === "archive_memory") {
    const reason = input(action.reason, 512);
    card.append(el("h4", "Arsipkan: " + action.current_title), field("Alasan", reason),
      run("Arsipkan", async () => {
        if (!await ask("Arsipkan " + action.current_title + "? Tidak ada yang dihapus.", {title: "Arsipkan memori", ok: "Arsipkan", danger: true})) return false;
        await post("/api/v1/nodes/" + enc(action.node_id) + "/archive", {scope_id: s, expected_revision: action.expected_revision, reason: reason.value.trim()});
        notify("Memori diarsipkan.");
        await load();
      }, "danger"));
  } else if (action.type === "skill_exception") {
    const reason = input(action.reason, 1000), evidence = input(action.evidence_ref, 512);
    card.append(el("h4", "Matikan skill untuk proyek ini: " + action.title), meta(action.skill_id + " v" + action.version),
      field("Alasan", reason), field("Referensi bukti (periksa)", evidence),
      run("Catat pengecualian", async () => {
        if (!reason.value.trim() || !evidence.value.trim()) { notify("Alasan dan referensi bukti wajib diisi.", true); return false; }
        if (!await ask("Skill ini berhenti dipakai hanya di proyek ini.", {title: "Pengecualian proyek", ok: "Catat"})) return false;
        await post("/api/v1/skills/exceptions", {scope_id: s, skill_id: action.skill_id, version: action.version, evidence_ref: evidence.value.trim(), reason: reason.value.trim()});
        notify("Pengecualian dicatat.");
        await loadSkillEvaluation();
      }));
  } else if (action.type === "draft_skill") {
    card.append(el("h4", "Draf skill: " + action.title), el("p", action.description), disclosure("Isi draf", el("div", action.content_markdown, "content")),
      meta("Sumber dan lisensi sengaja dikosongkan; isi sendiri sebelum validasi."),
      run("Buka di formulir impor", async () => {
        if ($("skill-import-json").value.trim() && !await ask("Isi formulir impor yang sekarang akan diganti.", {title: "Ganti isi formulir", ok: "Ganti"})) return false;
        cancelImportState();
        $("skill-import-json").value = JSON.stringify({
          schema_version: 1, pack_id: action.pack_id, version: action.version, source_url: "", upstream_revision: "",
          source_path: "skills/" + action.pack_id + "/SKILL.md", license_identifier: "", license_text_sha256: null,
          skills: [{id: action.pack_id, title: action.title, description: action.description, content_markdown: action.content_markdown}]
        }, null, 2);
        $("import-form").open = true;
        location.hash = "#/skills/imports";
        notify("Isi source_url, upstream_revision, dan license_identifier, lalu validasi.");
        return false;
      }));
  }
  return card;
}

/* ---------- Reviews ---------- */

const needsScope = () => !scope || scope === "master";
const forget = key => () => { delete pending[key]; renderPending(); };
