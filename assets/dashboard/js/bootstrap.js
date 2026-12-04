"use strict";
/* ---------- Wiring ---------- */

$("project").addEventListener("change", async () => {
  const next = $("project").value;
  if (!await leaveNote()) { $("project").value = scope; return; }
  scope = next;
  if (desktopMode) try { localStorage.setItem("lke-desktop-scope", scope); } catch (_) {}
  resetScoped();
  loadScoped();
});

[
  ["refresh", load],
  ["refresh-conflicts", loadConflicts],
  ["refresh-compactions", loadCompactions],
  ["refresh-merges", loadMerges],
  ["refresh-merge-undos", loadMergeUndos],
  ["refresh-models", loadModels],
  ["refresh-similarities", loadSimilarityCandidates],
  ["refresh-semantic-reviews", loadSemanticReviews],
  ["refresh-maintenance-jobs", loadMaintenanceJobs],
  ["create-maintenance-job", createMaintenanceJob],
  ["probe-resources", probeResources],
  ["refresh-retention", loadRetention],
  ["retention-preview", previewRetention],
  ["purge-preview", previewScopePurge],
  ["refresh-audit", loadAudit],
  ["refresh-skills", () => loadSkills()],
  ["refresh-skill-evaluation", loadSkillEvaluation],
  ["add-skill-exception", addSkillException],
  ["refresh-skill-imports", loadSkillImports],
  ["validate-skill-import", validateSkillImport],
  ["stage-skill-import", stageSkillImport],
  ["update-staged-import", updateStagedImport],
  ["cancel-staged-import", () => { cancelImportState(); notify("Koreksi manifest dibatalkan."); }],
  ["more", () => { if (offset >= 0) return graph(false); }],
  ["refresh-memories", loadMemories],
  ["refresh-drafts", loadDrafts],
  ["create-open", openCreate],
  ["create-cancel", () => { closeCreate(); $("create-open").focus(); }],
  ["refresh-agents", loadAgents],
  ["connect-open", openConnect],
  ["connect-cancel", () => { closeConnect(); $("connect-open").focus(); }],
  ["refresh-providers", loadProviders],
  ["refresh-backups", loadBackups],
  ["create-backup", createBackup],
  ["route-preview", previewRoute]
].forEach(([id, handler]) => guard($(id), handler));

$("skill-filter").addEventListener("change", () => loadSkills());
$("skill-import-json").addEventListener("input", () => {
  token("import-validation");
  validatedImportText = "";
  validatedImportPreview = null;
  $("skill-import-json").removeAttribute("aria-invalid");
  $("skill-import-preview").classList.remove("validation-error");
  syncImport();
  $("skill-import-preview").textContent = revisionImportId
    ? "Koreksi berubah. Simpan dengan hash lama, lalu periksa dan tinjau manifest baru."
    : "Validasi manifest ini sebelum masuk karantina.";
});
$("filter").addEventListener("input", draw);
$("chat-form").addEventListener("submit", e => { e.preventDefault(); sendChat(); });
$("chat-input").addEventListener("keydown", e => {
  if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); sendChat(); }
});
/* Consent names the receiving company, so switching agent withdraws it everywhere. */
$("chat-provider").addEventListener("change", () => { chats.forEach(c => { c.consent = false; }); $("chat-consent").checked = false; syncConsent(); });
$("chat-new").addEventListener("click", () => { newChat(); $("chat-input").focus(); });
$("chat-delete").addEventListener("click", async () => {
  const chat = activeChat;
  if (!chat) return;
  if (chat.pending) return notify("Tunggu jawaban selesai sebelum menghapus.", true);
  if (chat.log.hasChildNodes() || chat.id) {
    if (!await ask("Percakapan ini dihapus permanen dari database. Backup yang sudah dibuat masih memuatnya.", {title: "Hapus chat", ok: "Hapus", danger: true})) return;
  }
  try {
    if (chat.id) await api("/api/v1/chat/threads/" + enc(chat.id) + "?" + query({scope_id: chat.scope}), {method: "DELETE"});
    chats = chats.filter(c => c !== chat);
    if (chat.scope !== scope) return;
    activeChat = null;
    const next = chats.find(c => c.scope === scope);
    if (next) openChat(next); else newChat();
  } catch (e) { fail(e); }
});
$("chat-consent").addEventListener("change", e => { if (activeChat) activeChat.consent = e.target.checked; });
$("chat-personal").addEventListener("change", e => { if (activeChat) activeChat.personal = e.target.checked; });
$("theme").addEventListener("click", () => {
  const order = Object.keys(THEMES);
  applyTheme(order[(order.indexOf(theme) + 1) % order.length], true);
});
$("memory-search").addEventListener("submit", e => { e.preventDefault(); memoryOffset = 0; loadMemories(); });
$("memory-state").addEventListener("change", () => { memoryOffset = 0; loadMemories(); });
$("zoom").addEventListener("input", applyZoom);
/* Redraw when the canvas gets a size (view shown) or the window changes. */
new ResizeObserver(entries => {
  if (entries[0].contentRect.width && nodes.length) draw();
}).observe($("graph"));
$("maintenance-override").addEventListener("change", syncOverride);
["maintenance-kind", "retention-days", "retention-keep"].forEach(id => $(id).addEventListener("input", syncRetentionNote));
$("dismiss-message").addEventListener("click", () => notify(""));
$("dialog-cancel").addEventListener("click", closeDialog);
window.addEventListener("hashchange", closeDialog);
/* A shown credential must not linger on a page the owner has left. */
window.addEventListener("hashchange", () => { if (parseRoute().view !== "agents") closeConnect(); });
$("create-form").addEventListener("submit", e => { e.preventDefault(); submitCreate(); });
$("connect-form").addEventListener("submit", e => { e.preventDefault(); submitConnect(); });
$("connect-scope").addEventListener("change", syncConnect);
$("connect-client").addEventListener("change", e => {
  if (Object.values(CLIENTS).some(c => c.name === $("connect-name").value)) $("connect-name").value = CLIENTS[e.target.value].name;
});
window.addEventListener("hashchange", () => { if (!$("app").hidden) route(true); });

try { applyTheme(localStorage.getItem("lke-theme"), false); } catch (_) { applyTheme("system", false); }
syncImport();
syncRetentionNote();
api("/api/v1/session").then(r => { csrf = r.csrf_token; showApp(); load(); }).catch(e => {
  showApp();
  notify("Dashboard belum siap: " + e.message, true);
});
