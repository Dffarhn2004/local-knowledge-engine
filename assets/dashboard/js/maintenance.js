"use strict";
async function loadModels() {
  await loadInto("models", async () => {
    const r = await api("/api/v1/models");
    const out = [meta("Mode: " + r.default_mode + " · vektor terindeks: " + r.indexed_vectors + " · unduhan: dimatikan")];
    if (!(r.models || []).length) out.push(empty("Belum ada paket embedding lokal. Jalankan lke model pack-create, lalu lke model install."));
    (r.models || []).forEach(m => {
      const active = m.state === "active";
      const a = record(m.model_key, badge(label(m.state), active ? "ok" : ""));
      a.append(meta(m.algorithm + " · " + m.dimensions + " dimensi · lisensi " + m.license),
        meta("Perkiraan disk " + size(m.approx_disk_bytes) + " · memori " + size(m.approx_memory_bytes)));
      a.append(make("div", "bar", active
        ? button("Nonaktifkan", async () => {
            if (!await ask("Nonaktifkan model embedding dan kembali ke pencarian leksikal?", {title: "Nonaktifkan model", ok: "Nonaktifkan"})) return;
            try {
              await api("/api/v1/models/deactivate", {method: "POST", body: "{}"});
              notify("Model dinonaktifkan; pencarian hanya leksikal.");
              await loadModels();
            } catch (e) { fail(e); }
          })
        : button("Aktifkan", async () => {
            if (!await ask("Aktifkan " + m.model_key + "? Perkiraan memori " + m.approx_memory_bytes + " byte. Tanpa unduhan jaringan.", {title: "Aktifkan model", ok: "Aktifkan"})) return;
            try {
              await post("/api/v1/models/activate", {model_key: m.model_key});
              notify("Model " + m.model_key + " diaktifkan.");
              await loadModels();
            } catch (e) { fail(e); }
          }, "primary")));
      out.push(a);
    });
    return out;
  }, loadModels);
}

async function loadMaintenanceJobs() {
  const s = scope;
  await loadInto("maintenance-jobs", async () => {
    if (!s) return [empty("Pilih memori pribadi atau sebuah proyek.")];
    const r = await api("/api/v1/maintenance/jobs?" + query({scope_id: s, limit: "20"}));
    if (!(r.jobs || []).length) return [empty("Belum ada tugas perawatan.")];
    return r.jobs.map(job => {
      const tone = job.state === "completed" ? "ok" : job.state === "failed" ? "bad" : job.state === "deferred" ? "warn" : "";
      const a = record(label(job.kind), badge(label(job.state), tone));
      a.append(meta("Progres " + job.progress_done + "/" + job.progress_total + " · batch " + job.batch_size + (job.defer_reason ? " · ditunda: " + job.defer_reason : "")),
        meta("ID tugas " + job.id));
      if (job.result) a.append(disclosure("Hasil", el("pre", JSON.stringify(job.result, null, 2), "content")));
      const actions = make("div", "bar");
      if (["queued", "paused", "deferred"].includes(job.state)) actions.append(button("Jalankan", async () => {
        try {
          await post("/api/v1/maintenance/jobs/" + enc(job.id) + "/run", {scope_id: s, resource_override: $("maintenance-override").checked});
          notify("Permintaan selesai. Cek status tugas di bawah.");
        } catch (e) { fail(e); }
        await loadMaintenanceJobs();
      }, "primary"));
      if (!["completed", "cancelled", "failed"].includes(job.state)) actions.append(button("Batalkan", async () => {
        try {
          await post("/api/v1/maintenance/jobs/" + enc(job.id) + "/cancel", {scope_id: s});
          notify("Pembatalan tugas diminta.");
          await loadMaintenanceJobs();
        } catch (e) { fail(e); }
      }));
      if (actions.hasChildNodes()) a.append(actions);
      return a;
    });
  }, loadMaintenanceJobs);
}

async function createMaintenanceJob() {
  try {
    const kind = $("maintenance-kind").value;
    const body = {scope_id: scope, kind, resource_override: $("maintenance-override").checked, batch_size: 50};
    if (kind === "retention_apply") {
      body.older_than_days = Number($("retention-days").value) || 365;
      body.keep_revisions = Number($("retention-keep").value) || 5;
    }
    await post("/api/v1/maintenance/jobs", body);
    notify("Tugas diantrekan.");
    await loadMaintenanceJobs();
  } catch (e) { fail(e); }
}

async function probeResources() {
  try {
    const r = await api("/api/v1/maintenance/jobs/resource-policy?" + query({resource_override: String($("maintenance-override").checked)}));
    $("maintenance-policy").textContent = JSON.stringify(r, null, 2);
    notify("Pemeriksaan sumber daya selesai.");
  } catch (e) { $("maintenance-policy").textContent = e.message; fail(e); }
}

function syncOverride() {
  $("override-summary").textContent = "Override sumber daya (" + ($("maintenance-override").checked ? "NYALA" : "mati") + ")";
}
function syncRetentionNote() {
  const note = $("maintenance-retention-note");
  note.hidden = $("maintenance-kind").value !== "retention_apply";
  note.textContent = "Tugas ini memakai pengaturan Retensi: lebih lama dari " + (Number($("retention-days").value) || 365)
    + " hari, simpan " + (Number($("retention-keep").value) || 5) + " revisi. Ubah di tab Retensi.";
}

async function loadRetention() {
  const s = scope;
  await loadInto("retention", async () => {
    if (!s) return [empty("Pilih memori pribadi atau sebuah proyek.")];
    const r = await api("/api/v1/maintenance/retention?" + query({scope_id: s, limit: "10"}));
    if (!r.plans.length) return [empty("Belum ada pratinjau retensi.")];
    return r.plans.map(p => {
      const a = record(p.candidate_count + " revisi · sekitar " + size(p.estimated_bytes));
      a.append(meta("Lebih lama dari " + p.older_than_days + " hari · simpan " + p.keep_revisions + " revisi · kedaluwarsa " + when(p.expires_at)));
      if (p.truncated) a.append(meta("Pratinjau dibatasi 200 revisi; buat pratinjau lagi setelah batch ini diterapkan."));
      if (p.candidate_count > 0) a.append(make("div", "bar", button("Buat cadangan lalu hapus batch ini", () => applyRetention(s, p), "danger")));
      return a;
    });
  }, loadRetention);
}

async function applyRetention(s, p) {
  if (!await ask("Cadangan terverifikasi akan dibuat, lalu " + p.candidate_count + " revisi lama dihapus permanen. Lanjutkan?", {title: "Hapus revisi lama", ok: "Hapus permanen", danger: true})) return;
  try {
    const r = await post("/api/v1/maintenance/retention/" + enc(p.id) + "/apply", {scope_id: s, expected_hash: p.expected_hash});
    const result = r.result;
    notify("Retensi selesai: " + result.deleted_revisions + " revisi dan " + result.deleted_evidence + " bukti tak terpakai dihapus. Cadangan: " + (result.backup_file || "tidak diperlukan") + ".");
    await load();
  } catch (e) { fail(e); await loadRetention(); }
}

async function previewRetention() {
  const s = scope;
  try {
    const days = Number($("retention-days").value), keep = Number($("retention-keep").value);
    const r = await post("/api/v1/maintenance/retention/preview", {scope_id: s, older_than_days: days, keep_revisions: keep});
    if (s !== scope) return;
    const p = r.plan;
    notify("Pratinjau dibuat: " + p.candidate_count + " revisi memenuhi syarat, sekitar " + size(p.estimated_bytes) + (p.truncated ? " (200 pertama)" : "") + ". Belum ada data yang dihapus.");
    await loadRetention();
  } catch (e) { fail(e); }
}

async function previewScopePurge() {
  const s = scope;
  await loadInto("purge-preview-result", async () => {
    if (!s) return [empty("Pilih memori pribadi atau proyek dulu.")];
    const p = await post("/api/v1/maintenance/purge/preview", {scope_id: s});
    const a = record(label(p.plane) + " · " + p.total_records + " catatan tersimpan");
    a.append(meta(Object.entries(p.counts).sort((x, y) => x[0].localeCompare(y[0])).map(([k, v]) => k + ": " + v).join(" · ") || "Tidak ada catatan"),
      el("p", p.backup_notice, "prose"));
    if (p.total_records > 0) a.append(make("div", "bar", button("Hapus permanen setelah dicadangkan", () => applyScopePurge(p), "danger")));
    else a.append(meta("Tidak ada catatan untuk dihapus."));
    return [a];
  }, previewScopePurge);
}

async function applyScopePurge(p) {
  const phrase = "PURGE SCOPE " + p.scope_id;
  const entered = await askPhrase("Data pada pratinjau dihapus permanen setelah cadangan penuh terverifikasi dibuat. Cadangan masih berisi data ini.", phrase, {title: "Hapus data permanen", ok: "Hapus permanen", danger: true});
  if (entered !== phrase) return notify("Penghapusan dibatalkan. Tidak ada yang dihapus.");
  try {
    const r = await post("/api/v1/maintenance/purge/apply", {scope_id: p.scope_id, expected_hash: p.expected_hash, confirmation: entered});
    notify("Data dihapus. Cadangan terverifikasi: " + r.backup_file + ". Cadangan berisi data sebelum dihapus; hapus terpisah saat masa simpannya habis.");
    await load();
    await previewScopePurge();
  } catch (e) { fail(e); await previewScopePurge(); }
}

async function loadAudit() {
  await loadInto("audit-events", async () => {
    const r = await api("/api/v1/audit?limit=30");
    if (!r.events.length) return [empty("Belum ada aktivitas.")];
    const out = r.events.map(event => {
      const a = record(event.action, badge(label(event.plane), event.plane === "personal" ? "personal" : ""));
      a.append(meta("Scope " + event.scope_id + " · objek " + (event.object_id || "—") + " · " + when(event.created_at)));
      return a;
    });
    if (r.truncated) out.push(meta("Menampilkan 30 aktivitas terbaru."));
    return out;
  }, loadAudit);
}
