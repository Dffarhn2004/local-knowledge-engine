"use strict";
function skillCard(s) {
  const doc = s.skill;
  const a = record(s.title, badge(label(s.status), s.status === "active" ? "ok" : ""), badge(label(s.trust_state)));
  a.append(el("p", s.description, "prose"), meta("Paket " + s.pack_id + " v" + s.pack_version));
  const list = (tag, items) => {
    const e = el(tag, "");
    items.forEach(item => e.append(el("li", item)));
    return e;
  };
  const info = el("dl", "");
  const row = (term, value) => {
    const dd = el("dd", "", "meta");
    dd.append(value);
    info.append(make("div", "", el("dt", term), dd));
  };
  row("Kunci skill", s.stable_key);
  if (doc.source) row("Sumber", [doc.source.kind, doc.source.url, doc.source.path, doc.source.revision].filter(Boolean).join(" · "));
  if (s.license_identifier || s.license_state) row("Tinjauan lisensi", (s.license_identifier || "pengenal belum dicatat") + " · " + label(s.license_state || "tidak diketahui"));
  if (doc.triggers?.length) row("Pemicu", doc.triggers.join(" · "));
  if (doc.requires?.length) row("Membutuhkan", doc.requires.join(" · "));
  if (doc.related?.length) row("Terkait", doc.related.join(" · "));
  if (doc.steps?.length) row("Instruksi (saran)", list("ol", doc.steps));
  if (doc.anti_patterns?.length) row("Hindari", list("ul", doc.anti_patterns));
  a.append(disclosure("Detail", info));
  return a;
}

function packCard(p) {
  const a = record(p.pack_id + " v" + p.version,
    badge(label(p.review_state), p.review_state === "review_required" ? "warn" : ""),
    badge(p.active ? "Aktif" : "Nonaktif", p.active ? "ok" : ""));
  a.append(meta(p.active_skills + " dari " + p.skill_count + " skill aktif · asal: " + label(p.origin)),
    disclosure("Detail", meta("Manifest SHA-256 " + p.manifest_sha256)));
  if (p.origin === "original" && !p.active && p.review_state === "review_required") {
    a.append(make("div", "bar", button("Setujui dan aktifkan paket bawaan", () => activateStarter(p), "primary")));
  }
  return a;
}

async function loadSkills(append = false) {
  const box = $("master-skills"), current = token("master-skills");
  const requestOffset = append ? skillOffset : 0;
  if (append) box.setAttribute("aria-busy", "true"); else loading(box);
  try {
    const params = query({limit: "50", offset: String(requestOffset)}), text = $("skill-filter").value.trim();
    if (text) params.set("query", text);
    const r = await api("/api/v1/skills?" + params);
    if (!current()) return;
    const packs = r.packs || (r.pack ? [r.pack] : []);
    if (!append) {
      const awaiting = packs.filter(p => p.origin === "original" && !p.active && p.review_state === "review_required").length;
      count("starter", awaiting);
      if (!packs.length) { skillOffset = 0; fill(box, [empty("Belum ada paket skill Master terpasang.")]); return; }
      const out = [meta("Paket aktif: " + r.active_packs + " · topik katalog yang direncanakan (belum terpasang): " + r.planned_topics),
        el("h4", "Paket"), ...packs.map(packCard)];
      if (r.packs_truncated) out.push(meta("Daftar paket dibatasi 50."));
      const results = make("div", "list");
      results.dataset.skillResults = "true";
      if (!r.skills.length) results.append(empty(text ? "Tidak ada skill yang cocok." : "Belum ada skill aktif atau yang bisa ditinjau."));
      out.push(el("h4", "Daftar skill"), results);
      fill(box, out);
    }
    const results = box.querySelector("[data-skill-results]");
    if (!results) return;
    const prior = box.querySelector("[data-load-more-skills]");
    const hadFocus = prior && prior === document.activeElement;
    if (prior) prior.remove();
    const cards = r.skills.map(skillCard);
    results.append(...cards);
    box.removeAttribute("aria-busy");
    if (r.next_offset !== null) {
      skillOffset = r.next_offset;
      const more = button("Muat skill lagi", () => loadSkills(true));
      more.dataset.loadMoreSkills = "true";
      box.append(more);
    } else skillOffset = 0;
    if (hadFocus) {
      const next = cards[0]?.querySelector("summary");
      if (next) next.focus({preventScroll: true});
    }
    if (append) notify(cards.length + " skill tambahan dimuat.");
  } catch (e) {
    if (!current()) return;
    if (append) { box.removeAttribute("aria-busy"); fail(e); }
    else { delete pending.starter; renderPending(); fill(box, [errorState(e, () => loadSkills())]); }
  }
}

async function activateStarter(p) {
  if (!await ask("Terima manifest paket bawaan lokal " + p.manifest_sha256 + " dan aktifkan " + p.skill_count + " skill teksnya untuk dipakai agent?", {title: "Aktifkan paket bawaan", ok: "Setujui dan aktifkan"})) return;
  try {
    await post("/api/v1/skills/activate", {expected_manifest_sha256: p.manifest_sha256});
    notify("Skill bawaan disetujui pemilik dan diaktifkan.");
    await load();
  } catch (e) { fail(e); }
}

async function loadSkillEvaluation() {
  const summary = $("skill-evaluation"), box = $("skill-exceptions"), choice = $("skill-exception-skill");
  const s = scope, current = token("skill-evaluation");
  const unavailable = !s || s === "personal";
  $("add-skill-exception").disabled = unavailable;
  if (unavailable) {
    choice.replaceChildren(new Option("Pilih proyek dulu", ""));
    fill(summary, [empty("Pilih proyek terdaftar untuk melihat hasilnya.")]);
    fill(box, [empty("Pengecualian hanya tersedia untuk proyek terdaftar.")]);
    return;
  }
  loading(summary);
  loading(box);
  try {
    const r = await api("/api/v1/skills/evaluation?" + query({scope_id: s, limit: "50"}));
    if (!current()) return;
    const previous = choice.value;
    choice.replaceChildren(new Option("Pilih versi skill aktif", ""));
    (r.available_skills || []).forEach(k => choice.add(new Option(k.title + " · " + k.skill_id + " v" + k.version, JSON.stringify([k.skill_id, k.version]))));
    if (Array.from(choice.options).some(o => o.value === previous)) choice.value = previous;
    if (!r.available_skills.length) choice.add(new Option("Belum ada skill aktif yang ditinjau", ""));
    const outcomes = [meta("Angka berasal dari masukan agent untuk proyek ini; bukan bukti kebenaran dan bukan persetujuan skill Master.")];
    if (r.available_skills_truncated) outcomes.push(meta("Hanya 200 skill aktif pertama yang tersedia."));
    if (!r.feedback.length) outcomes.push(empty("Belum ada masukan hasil untuk proyek ini."));
    (r.feedback || []).forEach(f => {
      const a = record(f.skill_id + " v" + f.version, badge(f.task_type));
      a.append(meta("Berguna " + f.useful + " · tidak berguna " + f.not_useful + " · total " + f.total));
      outcomes.push(a);
    });
    if (r.feedback_truncated) outcomes.push(meta("Daftar hasil dibatasi 50 kombinasi skill/kategori."));
    const exceptions = [];
    if (!r.exceptions.length) exceptions.push(empty("Belum ada pengecualian untuk proyek ini."));
    (r.exceptions || []).forEach(x => {
      const row = record(x.skill_id + " v" + x.version, badge(label(x.state), x.state === "active" ? "warn" : ""));
      row.append(meta("Bukti: " + x.evidence_ref), el("p", x.reason, "prose"));
      if (x.state === "active") row.append(make("div", "bar", button("Tarik pengecualian", async () => {
        if (!await ask("Tarik pengecualian khusus proyek ini? Skill Master akan bisa dipakai lagi di proyek ini.", {title: "Tarik pengecualian", ok: "Tarik"})) return;
        try {
          await post("/api/v1/skills/exceptions/" + enc(x.id) + "/retract", {scope_id: s});
          notify("Pengecualian ditarik.");
        } catch (e) { fail(e); }
        await loadSkillEvaluation();
      })));
      exceptions.push(row);
    });
    if (r.exceptions_truncated) exceptions.push(meta("Riwayat pengecualian dibatasi 50."));
    fill(summary, outcomes);
    fill(box, exceptions);
  } catch (e) {
    if (!current()) return;
    fill(summary, [errorState(e, loadSkillEvaluation)]);
    fill(box, [errorState(e, loadSkillEvaluation)]);
  }
}

async function addSkillException() {
  const s = scope;
  try {
    const selection = JSON.parse($("skill-exception-skill").value || "null");
    if (!Array.isArray(selection) || selection.length !== 2) throw new Error("Pilih versi skill aktif dulu.");
    const evidence_ref = $("skill-exception-evidence").value.trim(), reason = $("skill-exception-reason").value.trim();
    await post("/api/v1/skills/exceptions", {scope_id: s, skill_id: selection[0], version: selection[1], evidence_ref, reason});
    if (s === scope) {
      $("skill-exception-evidence").value = "";
      $("skill-exception-reason").value = "";
    }
    notify("Pengecualian proyek dicatat dan diterapkan.");
  } catch (e) { fail(e); }
  await loadSkillEvaluation();
}

const IMPORT_STATES = {
  quarantined: ["Dikarantina", "warn", "Langkah 1 dari 3: periksa isinya, lalu setujui tinjauan lisensi atau tolak."],
  approved_pending_activation: ["Ditinjau, nonaktif", "info", "Langkah 2 dari 3: sudah ditinjau pemilik dan nonaktif. Aktivasi adalah aksi terpisah."],
  activated: ["Aktif dipakai", "ok", "Langkah 3 dari 3: aktif dipakai agent; isinya tetap saran berupa teks."]
};

async function loadSkillImports() {
  await loadInto("skill-imports", async () => {
    const r = await api("/api/v1/skills/imports?limit=20");
    const waiting = r.imports.filter(i => i.status === "quarantined" || i.status === "approved_pending_activation").length;
    count("imports", waiting, r.imports.length >= 20);
    if (!r.imports.length) return [empty("Belum ada paket skill luar di karantina.")];
    return r.imports.map(importCard);
  }, loadSkillImports, forget("imports"));
}

function importCard(item) {
  const [stateText, tone, explanation] = IMPORT_STATES[item.status] || ["Ditutup", "", "Versi ini sudah ditutup."];
  const a = record(item.pack_id + " v" + item.version, badge(stateText, tone));
  const output = el("pre", "", "content");
  const url = "/api/v1/skills/imports/" + enc(item.import_id);
  const pack = item.pack_id + " v" + item.version;
  let inspected = false;
  a.append(el("p", explanation, "prose"),
    disclosure("Sumber dan lisensi", meta("Lisensi: " + item.license_identifier), meta("Sumber: " + item.source_url), meta("Manifest SHA-256 " + item.manifest_sha256)));

  const approve = button("Setujui tinjauan lisensi", async () => {
    if (!inspected || !license.checked) return notify("Periksa manifest lengkap dan centang tinjauan lisensi dulu.", true);
    if (!await ask("Tandai manifest ini sudah ditinjau pemilik (lisensi dan isi)? Paket tetap nonaktif dan tidak bisa dijalankan.", {title: "Setujui tinjauan lisensi", ok: "Setujui"})) return;
    try {
      await post(url + "/review", {expected_manifest_sha256: item.manifest_sha256, decision: "approve", license_reviewed: true, notes: "Owner reviewed source, content, and license in the local dashboard."});
      notify("Tinjauan lisensi dicatat. Paket menunggu aktivasi.");
      await loadSkillImports();
    } catch (e) { fail(e); }
  }, "primary");
  const reject = button("Tolak impor", async () => {
    if (!inspected) return notify("Periksa manifest lengkap sebelum menolak.", true);
    if (!await ask("Tolak paket karantina ini? Keputusan ini final untuk versi tersebut.", {title: "Tolak impor", ok: "Tolak", danger: true})) return;
    try {
      await post(url + "/review", {expected_manifest_sha256: item.manifest_sha256, decision: "reject", license_reviewed: false, notes: "Rejected after owner review."});
      notify("Paket karantina ditolak.");
      await loadSkillImports();
    } catch (e) { fail(e); }
  }, "danger");
  approve.disabled = true;
  reject.disabled = true;
  const license = document.createElement("input");
  license.type = "checkbox";
  const reason = hint("Tombol setujui dan tolak terbuka setelah Anda memeriksa isi lengkap.");

  const view = button("Periksa isi", async () => {
    try {
      const full = await api(url);
      output.textContent = JSON.stringify(full.manifest, null, 2);
      inspected = true;
      approve.disabled = item.status !== "quarantined";
      reject.disabled = item.status !== "quarantined";
      reason.textContent = "Isi sudah dimuat. Persetujuan juga butuh centang lisensi.";
      notify("Manifest " + pack + " dimuat untuk diperiksa.");
    } catch (e) { output.textContent = e.message; fail(e); }
  });
  const compare = button("Bandingkan dengan versi aktif", async () => {
    try {
      const diff = await api(url + "/diff");
      output.textContent = JSON.stringify(diff, null, 2);
      notify("Perbandingan " + pack + " dimuat.");
    } catch (e) { output.textContent = e.message; fail(e); }
  });
  a.append(make("div", "bar", view, compare), output);

  if (item.status === "quarantined") {
    a.append(
      make("label", "check", license, el("span", "Saya sudah memverifikasi lisensi dan hak sumbernya")),
      make("div", "bar", approve, reject), reason,
      make("div", "bar", button("Muat untuk dikoreksi", async () => {
        try {
          const full = await api(url);
          revisionImportId = item.import_id;
          revisionExpectedHash = item.manifest_sha256;
          $("skill-import-json").value = JSON.stringify(full.manifest, null, 2);
          validatedImportText = "";
          validatedImportPreview = null;
          syncImport();
          $("skill-import-preview").textContent = "Koreksi hanya selama paket dikarantina. Menyimpan akan mengubah hash manifest dan perlu diperiksa serta ditinjau ulang.";
          notify("Memuat " + pack + " untuk dikoreksi.");
          $("import-form").open = true;
          $("skill-import-json").scrollIntoView({block: "center"});
          $("skill-import-json").focus({preventScroll: true});
        } catch (e) { fail(e); }
      })));
  } else if (item.status === "approved_pending_activation") {
    a.append(make("div", "bar", button("Aktifkan versi yang ditinjau", async () => {
      if (!await ask("Aktifkan " + pack + " dengan manifest " + item.manifest_sha256 + "? Teksnya menjadi saran Master. LKE tidak akan menjalankannya.", {title: "Aktifkan versi", ok: "Aktifkan"})) return;
      try {
        await post(url + "/activate", {expected_manifest_sha256: item.manifest_sha256});
        notify("Versi paket diaktifkan.");
        await loadSkillImports();
        await loadSkills();
      } catch (e) { fail(e); }
    }, "primary")));
  } else if (item.status === "activated") {
    a.append(make("div", "bar",
      button("Rollback versi ini", async () => {
        if (!await ask("Rollback " + pack + "? LKE memulihkan versi terpasang sebelumnya bila ada; bila tidak, versi ini dinonaktifkan. Tidak ada isi yang dihapus.", {title: "Rollback versi", ok: "Rollback", danger: true})) return;
        try {
          const result = await post(url + "/rollback", {expected_manifest_sha256: item.manifest_sha256});
          notify(result.active_version ? "Dikembalikan ke versi " + result.active_version : "Versi dinonaktifkan; tidak ada versi sebelumnya.");
          await loadSkillImports();
          await loadSkills();
        } catch (e) { fail(e); }
      }),
      button("Cabut versi ini", async () => {
        if (!await ask("Cabut permanen " + pack + "? Versi ini langsung berhenti dipakai dan tidak bisa diaktifkan lagi.", {title: "Cabut versi", ok: "Cabut permanen", danger: true})) return;
        try {
          await post(url + "/revoke", {expected_manifest_sha256: item.manifest_sha256});
          notify("Versi skill luar ini dicabut dan tidak dipakai lagi.");
          await loadSkillImports();
          await loadSkills();
        } catch (e) { fail(e); }
      }, "danger")));
  }
  return a;
}

function syncImport() {
  const revising = Boolean(revisionImportId);
  $("validate-skill-import").disabled = revising;
  $("stage-skill-import").disabled = revising || !validatedImportPreview;
  $("update-staged-import").disabled = !revising;
  $("cancel-staged-import").disabled = !revising;
  $("import-hint").textContent = revising
    ? "Sedang mengoreksi versi karantina. Simpan atau batalkan dulu sebelum memvalidasi manifest lain."
    : validatedImportPreview
      ? "Manifest ini lolos validasi dan bisa dimasukkan ke karantina."
      : "Karantina terbuka setelah manifest lolos validasi. Perbarui dan batalkan hanya berlaku saat koreksi.";
}

function cancelImportState() {
  revisionImportId = "";
  revisionExpectedHash = "";
  validatedImportText = "";
  validatedImportPreview = null;
  $("skill-import-json").value = "";
  $("skill-import-json").removeAttribute("aria-invalid");
  $("skill-import-preview").textContent = "";
  $("skill-import-preview").classList.remove("validation-error");
  syncImport();
}

async function validateSkillImport() {
  if (revisionImportId) return notify("Simpan atau batalkan koreksi karantina dulu.", true);
  const text = $("skill-import-json").value;
  if (!text.trim()) return notify("Tempel manifest JSON paket skill dulu.", true);
  if (new TextEncoder().encode(text).length > MAX_MANIFEST_BYTES) return notify("Manifest melebihi batas 256 KiB.", true);
  const current = token("import-validation");
  try {
    const manifest = JSON.parse(text);
    const missingSource = !manifest || typeof manifest !== "object" || Array.isArray(manifest)
      || typeof manifest.source_url !== "string" || !manifest.source_url.trim().startsWith("https://")
      || typeof manifest.upstream_revision !== "string" || !manifest.upstream_revision.trim()
      || typeof manifest.license_identifier !== "string" || !manifest.license_identifier.trim();
    if (missingSource) {
      validatedImportText = "";
      validatedImportPreview = null;
      syncImport();
      const message = "Draf skill belum mencantumkan sumber dan lisensi yang diverifikasi. Isi source_url dengan URL HTTPS, upstream_revision dengan commit atau tag yang diperiksa, serta license_identifier sesuai lisensi sumber. Jangan mengarang sumber atau lisensi; draf tanpa sumber eksternal tidak bisa dikarantina sebagai skill luar.";
      $("skill-import-json").setAttribute("aria-invalid", "true");
      $("skill-import-preview").classList.add("validation-error");
      $("skill-import-preview").textContent = message;
      notify(message, true);
      return;
    }
    const preview = await post("/api/v1/skills/imports/preview", manifest);
    if (!current()) return;
    $("skill-import-json").removeAttribute("aria-invalid");
    $("skill-import-preview").classList.remove("validation-error");
    validatedImportText = text;
    validatedImportPreview = preview;
    $("skill-import-preview").textContent = JSON.stringify(preview, null, 2);
    syncImport();
    notify("Validasi lolos. Periksa hash dan peringatan, lalu masukkan ke karantina.");
  } catch (e) {
    if (!current()) return;
    validatedImportText = "";
    validatedImportPreview = null;
    syncImport();
    $("skill-import-json").setAttribute("aria-invalid", "true");
    $("skill-import-preview").classList.add("validation-error");
    $("skill-import-preview").textContent = e.message;
    fail(e);
  }
}

async function stageSkillImport() {
  const text = $("skill-import-json").value;
  if (revisionImportId) return notify("Simpan atau batalkan koreksi karantina dulu.", true);
  if (!text.trim()) return notify("Tempel manifest JSON paket skill dulu.", true);
  if (!validatedImportPreview || validatedImportText !== text) return notify("Validasi manifest ini sebelum dimasukkan ke karantina.", true);
  if (!await ask("Karantina " + validatedImportPreview.pack_id + " v" + validatedImportPreview.version + " dengan manifest " + validatedImportPreview.manifest_sha256 + "? Paket tidak diaktifkan dan tidak dijalankan.", {title: "Masukkan ke karantina", ok: "Karantina"})) return;
  try {
    await post("/api/v1/skills/imports", JSON.parse(text));
    cancelImportState();
    notify("Paket masuk karantina; belum aktif.");
    await loadSkillImports();
  } catch (e) { fail(e); }
}

async function updateStagedImport() {
  const text = $("skill-import-json").value;
  if (!revisionImportId || !revisionExpectedHash) return notify("Pilih impor karantina yang akan dikoreksi dulu.", true);
  if (new TextEncoder().encode(text).length > MAX_MANIFEST_BYTES) return notify("Manifest melebihi batas 256 KiB.", true);
  try {
    const manifest = JSON.parse(text);
    if (!await ask("Ganti manifest karantina memakai hash saat ini? Tinjauan sebelumnya dihapus dan hash baru harus diperiksa ulang.", {title: "Ganti manifest", ok: "Ganti"})) return;
    const result = await api("/api/v1/skills/imports/" + enc(revisionImportId) + "/manifest", {method: "PUT", body: JSON.stringify({expected_manifest_sha256: revisionExpectedHash, manifest})});
    revisionImportId = "";
    revisionExpectedHash = "";
    validatedImportText = "";
    validatedImportPreview = null;
    syncImport();
    $("skill-import-preview").textContent = JSON.stringify(result, null, 2);
    notify("Manifest karantina diperbarui menjadi " + result.manifest_sha256 + ". Periksa dan tinjau lisensinya lagi.");
    await loadSkillImports();
  } catch (e) { fail(e); }
}

/* ---------- Maintenance ---------- */
