"use strict";
let workflowItems = [], workflowPreview = null, workflowPack = null, workflowNotes = [], workflowInvalidated = null;

function resetWorkflow() {
  workflowItems = []; workflowNotes = []; workflowPreview = null; workflowPack = null; workflowInvalidated = null;
  for (const id of ["workflow-inbox-list", "workflow-item-list", "workflow-context-choices", "workflow-context-current"]) $(id).replaceChildren();
  $("workflow-context-preview").hidden = true;
  $("workflow-capture-form").reset();
}

async function loadWorkflow() {
  const personal = !scope || scope === "personal", s = scope, current = token("project-workflow");
  $("workflow-project-only").hidden = !personal;
  $("workflow-workspace").querySelectorAll(":scope > section").forEach(panel => { panel.hidden = personal; });
  if (personal) return;
  try {
    const [inbox, items, notes, pack] = await Promise.all([
      api("/api/v1/workflow/inbox?" + query({scope_id:s})),
      api("/api/v1/workflow/items?" + query({scope_id:s})),
      api("/api/v1/workflow/context/candidates?" + query({scope_id:s})),
      api("/api/v1/workflow/context?" + query({scope_id:s}))
    ]);
    if (!current()) return;
    workflowItems = items; workflowNotes = notes; workflowPack = pack.pack; workflowInvalidated = pack.invalidated_revision;
    $("workflow-inbox-list").replaceChildren(...(inbox.length ? inbox.map(workflowInboxCard) : [empty("Inbox kosong.")]));
    $("workflow-item-list").replaceChildren(...(items.length ? items.map(workflowItemCard) : [empty("Belum ada keputusan atau tugas.")]));
    workflowRenderChoices(); workflowRenderPack();
  } catch (error) {
    if (current()) $("workflow-inbox-list").replaceChildren(errorState(error, loadWorkflow));
  }
}

function workflowInboxCard(entry) {
  const card = record(entry.title, badge("Inbox"));
  card.append(meta(entry.body || "Tanpa uraian"));
  if (entry.source_ref) card.append(meta("Sumber: " + entry.source_ref));
  const actions = make("div", "bar",
    button("Jadikan keputusan", () => workflowPromote(entry, "decision")),
    button("Jadikan tugas", () => workflowPromote(entry, "task")),
    button("Arsipkan", () => workflowDismiss(entry)));
  card.append(actions); return card;
}

function workflowItemCard(item) {
  const card = record(item.title, badge(item.kind === "decision" ? "Keputusan" : "Tugas"), badge(item.status));
  let expectedRevision = item.revision;
  const title = document.createElement("input"); title.value = item.title; title.maxLength = 200;
  const body = document.createElement("textarea"); body.value = item.body; body.maxLength = 8192; body.rows = 3;
  card.append(field("Judul ", title), field("Isi ", body, true));
  if (item.source_ref) card.append(meta("Sumber: " + item.source_ref));
  if (item.linked_decision_id) {
    const parent = workflowItems.find(w => w.id === item.linked_decision_id);
    card.append(meta("Berangkat dari keputusan: " + (parent?.title || item.linked_decision_id)));
  }
  const actions = make("div", "bar");
  const status = document.createElement("select");
  if (item.kind === "task") {
    for (const [value, text] of [["todo", "Akan dikerjakan"], ["doing", "Sedang dikerjakan"], ["done", "Selesai"]]) status.add(new Option(text, value));
    status.value = item.status; actions.append(field("Status ", status));
  } else status.add(new Option("Aktif", "active"));
  actions.append(button("Simpan perubahan", async () => {
    try {
      await post("/api/v1/workflow/items/" + enc(item.id), {scope_id:scope,expected_revision:expectedRevision,title:title.value,body:body.value,status:status.value});
      notify("Item proyek disimpan."); await loadWorkflow();
    } catch (error) {
      if (error.status !== 409) return fail(error);
      notify("Item berubah di tempat lain. Kedua versi ditampilkan; isi Anda tetap di form.", true);
      const s=scope;
      try {
        const list=await api("/api/v1/workflow/items?" + query({scope_id:s}));
        if (s!==scope) return;
        const latest=list.find(w=>w.id===item.id);
        if (!latest) return notify("Versi terbaru tidak ada dalam daftar. Salin isi Anda sebelum memuat ulang.",true);
        card.querySelector(".workflow-conflict")?.remove();
        const compare=make("div","note-conflict workflow-conflict",el("h4","Perubahan bersamaan"),
          meta("Versi Anda tetap ada di form. Versi server r" + latest.revision + ": " + latest.title + " · " + latest.status),
          el("pre",latest.body,"content"));
        compare.append(make("div","bar",
          button("Pakai versi server",()=>{
            title.value=latest.title; body.value=latest.body; status.value=latest.status;
            expectedRevision=latest.revision; compare.remove();
          }),
          button("Saya sudah gabungkan",()=>{
            expectedRevision=latest.revision; compare.remove();
            notify("Periksa isi gabungan di form, lalu klik Simpan perubahan.");
          })));
        card.append(compare);
      } catch (loadError) { fail(loadError); }
    }
  }));
  if (item.kind === "decision") actions.append(button("+ Tugas dari keputusan", () => {
    if (card.querySelector(".workflow-task-form")) return;
    const form = make("form", "list workflow-task-form");
    const newTitle = document.createElement("input"); newTitle.maxLength = 200; newTitle.required = true;
    newTitle.placeholder = "Contoh: Sesuaikan perhitungan QRIS";
    const newBody = document.createElement("textarea"); newBody.maxLength = 8192; newBody.rows = 3;
    form.append(field("Judul tugas ", newTitle), field("Rincian ", newBody, true));
    const save = el("button", "Buat tugas", "primary"); save.type = "submit"; form.append(save);
    form.addEventListener("submit", async event => {
      event.preventDefault(); const s=scope;
      try {
        await post("/api/v1/workflow/items/" + enc(item.id) + "/task", {scope_id:s,title:newTitle.value,body:newBody.value});
        if (s===scope) { notify("Tugas terhubung ke keputusan."); await loadWorkflow(); }
      } catch (error) { fail(error); }
    });
    card.append(form); newTitle.focus();
  }));
  card.append(actions); return card;
}

function workflowRenderChoices() {
  const choices = workflowItems.map(item => ({kind:"work",id:item.id,label:(item.kind === "decision" ? "Keputusan" : "Tugas") + " · " + item.title + " · " + item.status}));
  choices.push(...workflowNotes.map(([id,title,revision]) => ({kind:"note",id,label:"Catatan terbit r" + revision + " · " + title})));
  $("workflow-context-choices").replaceChildren(...(choices.length ? choices.map(choice => {
    const checkbox = document.createElement("input"); checkbox.type = "checkbox";
    checkbox.dataset.kind = choice.kind; checkbox.value = choice.id;
    return make("label", "workflow-choice", checkbox, document.createTextNode(" " + choice.label));
  }) : [empty("Buat keputusan/tugas atau terbitkan catatan terlebih dahulu.")]));
}

function workflowRenderPack() {
  const box = $("workflow-context-current");
  if (!workflowPack) {
    box.replaceChildren(meta(workflowInvalidated
      ? "Paket r" + workflowInvalidated + " tidak berlaku karena publikasi catatan sumber berubah atau ditarik. Pilih ulang, periksa, lalu terbitkan paket baru."
      : "Belum ada paket aktif dalam scope ini."));
    return;
  }
  const pack = workflowPack;
  box.replaceChildren(record(pack.title, badge("Terbit r" + pack.revision)),
    meta(pack.items.map(item => item.title + " (r" + item.revision + ")").join(" · ")),
    button("Tarik paket dari agent", async () => {
      if (!await ask("Tarik paket konteks aktif dari agent proyek ini?", {title:"Tarik paket",ok:"Tarik"})) return;
      try { await post("/api/v1/workflow/context/revoke", {scope_id:scope,expected_revision:pack.revision}); notify("Paket konteks ditarik."); await loadWorkflow(); }
      catch (error) { fail(error); }
    }));
}

async function workflowCapture() {
  const s = scope;
  try {
    await post("/api/v1/workflow/inbox", {scope_id:s,title:$("workflow-capture-title").value,
      body:$("workflow-capture-body").value,source_ref:$("workflow-capture-source").value});
    if (s !== scope) return;
    $("workflow-capture-form").reset(); notify("Tersimpan di Inbox. Belum terlihat agent."); await loadWorkflow();
  } catch (error) { fail(error); }
}
async function workflowPromote(entry, kind) {
  const s=scope;
  if (!await ask("Ubah tangkapan ini menjadi " + (kind === "decision" ? "keputusan" : "tugas") + " proyek? Ini belum otomatis diterbitkan ke agent.", {title:"Olah Inbox",ok:"Ubah"})) return;
  try { await post("/api/v1/workflow/inbox/" + enc(entry.id) + "/promote", {scope_id:s,kind}); if (s === scope) { notify("Item proyek dibuat."); await loadWorkflow(); } }
  catch (error) { fail(error); }
}
async function workflowDismiss(entry) {
  const s=scope;
  if (!await ask("Arsipkan tangkapan ini dari Inbox?", {title:"Arsipkan tangkapan",ok:"Arsipkan"})) return;
  try { await post("/api/v1/workflow/inbox/" + enc(entry.id) + "/dismiss", {scope_id:s}); if (s === scope) await loadWorkflow(); }
  catch (error) { fail(error); }
}

function workflowSelection() {
  return [...$("workflow-context-choices").querySelectorAll('input[type="checkbox"]:checked')]
    .map(node => ({kind:node.dataset.kind,id:node.value}));
}
async function workflowPreviewContext() {
  const s=scope, title=$("workflow-context-title").value, items=workflowSelection();
  if (!items.length || items.length>8) return notify("Pilih 1–8 item untuk paket konteks.",true);
  try {
    const preview=await post("/api/v1/workflow/context/preview", {scope_id:s,title,items});
    if (s!==scope) return;
    workflowPreview={scope_id:s,title,items,expected_hash:preview.expected_hash};
    $("workflow-context-meta").textContent="Proyek: " + $("project").selectedOptions[0].textContent + " · " + preview.items.length + " item · " + preview.bytes + " byte · snapshot tanpa Inbox";
    $("workflow-context-body").textContent=preview.items.map(item =>
      "[" + item.kind + ", r" + item.revision + ", " + item.status + "] " + item.title + "\n" + item.body + (item.source_ref ? "\nSumber: " + item.source_ref : "") + (item.related_decision_id ? "\nKeputusan terkait: " + item.related_decision_id : "")
    ).join("\n\n");
    $("workflow-context-preview").hidden=false;
  } catch (error) { fail(error); }
}
async function workflowPublishContext() {
  const preview=workflowPreview;
  if (!preview || preview.scope_id!==scope) return;
  try {
    await post("/api/v1/workflow/context",preview);
    workflowPreview=null; $("workflow-context-preview").hidden=true;
    notify("Paket diterbitkan untuk agent yang punya akses ke proyek ini."); await loadWorkflow();
  } catch (error) { fail(error); }
}

$("workflow-capture-form").addEventListener("submit",event => { event.preventDefault(); workflowCapture(); });
$("workflow-context-form").addEventListener("submit",event => { event.preventDefault(); workflowPreviewContext(); });
$("workflow-context-publish").addEventListener("click",workflowPublishContext);
$("workflow-context-cancel").addEventListener("click",() => { workflowPreview=null; $("workflow-context-preview").hidden=true; });
for (const id of ["workflow-context-title","workflow-context-choices"]) $(id).addEventListener("input",() => {
  workflowPreview=null; $("workflow-context-preview").hidden=true;
});
$("workflow-context-choices").addEventListener("change",() => {
  workflowPreview=null; $("workflow-context-preview").hidden=true;
});
document.addEventListener("keydown",event => {
  if (event.ctrlKey && event.altKey && event.key.toLowerCase()==="i" && !event.shiftKey && scope && scope!=="personal") {
    event.preventDefault(); location.hash="#/knowledge/workflow"; route(false); $("workflow-capture-title").focus();
  }
});
