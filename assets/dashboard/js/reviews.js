"use strict";
async function loadConflicts() {
  const s = scope;
  await loadInto("conflicts", async () => {
    if (!s) return [empty("Daftarkan proyek untuk meninjau konfliknya.")];
    const r = await api("/api/v1/conflicts?" + query({scope_id: s, limit: "20"}));
    if (s === scope) count("conflicts", r.length, r.length >= 20);
    if (!r.length) return [empty("Tidak ada konflik terbuka.")];
    return r.map(c => {
      const a = record(c.candidate_title, badge("dasar r" + c.base_revision));
      a.append(meta("Node " + c.node_id), meta("Isi usulan"), el("div", c.candidate_content, "content"),
        meta("Bukti: " + c.evidence_ref),
        make("div", "bar",
          button("Pertahankan yang lama", () => resolveConflict(s, c, "keep_current")),
          button("Terima usulan", () => resolveConflict(s, c, "accept_candidate"), "primary")));
      return a;
    });
  }, loadConflicts, forget("conflicts"));
}

async function resolveConflict(s, c, decision) {
  try {
    await post("/api/v1/conflicts/" + enc(c.id) + "/resolve?scope_id=" + enc(s), {scope_id: s, expected_revision: c.base_revision, decision});
    notify(decision === "accept_candidate" ? "Usulan diterima sebagai revisi baru yang dikonfirmasi pemilik." : "Pernyataan lama dikonfirmasi pemilik.");
    await load();
  } catch (e) { fail(e); }
}

async function loadCompactions() {
  const s = scope;
  await loadInto("compactions", async () => {
    if (!s) return [empty("Pilih proyek untuk meninjau usulan.")];
    const r = await api("/api/v1/compactions?" + query({scope_id: s, limit: "20"}));
    if (s === scope) count("compactions", r.plans.length, r.plans.length >= 20);
    const out = [];
    if (!r.plans.length) out.push(empty("Tidak ada usulan pemadatan."));
    r.plans.forEach(p => {
      const a = record(p.proposed_title, badge("node " + p.node_id.slice(0, 8)));
      a.append(meta("Dasar r" + p.expected_revision + " · revisi masukan " + p.input_revisions.join(", ")),
        meta("Isi usulan"), el("div", p.proposed_content, "content"),
        make("div", "bar",
          button("Setujui dan terapkan", () => decideCompaction(s, p, "commit"), "primary"),
          button("Tolak usulan", () => decideCompaction(s, p, "reject"))));
      out.push(a);
    });
    if (r.operations.length) {
      out.push(el("h4", "Operasi terbaru"));
      r.operations.forEach(op => {
        const a = record("Node " + op.node_id.slice(0, 8) + " · r" + op.previous_revision + " → r" + op.new_revision,
          badge(op.undone_at ? "Dibatalkan" : "Diterapkan · bisa dibatalkan", op.undone_at ? "" : "info"));
        if (!op.undone_at) a.append(make("div", "bar", button("Batalkan pemadatan", () => undoCompaction(s, op))));
        out.push(a);
      });
    }
    return out;
  }, loadCompactions, forget("compactions"));
}

async function decideCompaction(s, p, action) {
  try {
    await post("/api/v1/compactions/" + enc(p.id) + "/" + action, {scope_id: s, expected_hash: p.expected_hash});
    notify(action === "commit" ? "Pemadatan diterapkan; revisi lama masih bisa dipulihkan." : "Usulan pemadatan ditolak.");
    await load();
  } catch (e) { fail(e); }
}

async function undoCompaction(s, op) {
  try {
    await api("/api/v1/compactions/operations/" + enc(op.id) + "/undo?scope_id=" + enc(s), {method: "POST"});
    notify("Pemadatan dibatalkan dan revisi lama dipulihkan.");
    await load();
  } catch (e) { fail(e); }
}

async function loadSemanticReviews() {
  const s = scope;
  await loadInto("semantic-reviews", async () => {
    if (needsScope()) return [empty("Pilih memori pribadi atau sebuah proyek.")];
    const r = await api("/api/v1/maintenance/semantic-reviews?" + query({scope_id: s, limit: "20"}));
    const reviews = r.reviews || [];
    if (s === scope) count("semantic", reviews.length, reviews.length >= 20);
    if (!reviews.length) return [empty("Tidak ada tinjauan terbuka. Buat dari tab Mirip.")];
    return reviews.map(rev => semanticCard(s, rev));
  }, loadSemanticReviews, forget("semantic"));
}

function semanticCard(s, rev) {
  const a = record(rev.left_node_id.slice(0, 8) + " ↔ " + rev.right_node_id.slice(0, 8), badge(rev.score_percent + "% mirip"));
  a.append(meta("Revisi r" + rev.left_revision + " / r" + rev.right_revision + " · hash " + rev.stale_state_hash.slice(0, 12) + "…"),
    meta(rev.candidate_basis), meta("Kata yang sama: " + (rev.shared_tokens || []).join(", ")));
  const input = max => {
    const e = document.createElement("input");
    e.maxLength = max;
    return e;
  };
  const note = input(2000), evidence = input(1024), mergedKey = input(200), mergedTitle = input(512);
  const mergedContent = document.createElement("textarea");
  mergedContent.rows = 4;
  const decide = async decision => {
    if (!note.value.trim()) return notify("Catatan keputusan wajib diisi.", true);
    if (decision !== "keep_both" && !evidence.value.trim()) return notify("Referensi bukti wajib untuk keputusan ini.", true);
    if (decision === "author_merged" && (!mergedKey.value.trim() || !mergedTitle.value.trim() || !mergedContent.value.trim())) return notify("Kunci, judul, dan isi gabungan wajib diisi.", true);
    if (!await ask(decision === "keep_both" ? "Tutup tinjauan ini dan biarkan kedua klaim tanpa perubahan?" : "Cadangan terverifikasi dibuat sebelum data ditulis ulang. Lanjutkan?", {title: "Selesaikan tinjauan", ok: "Selesaikan", danger: decision !== "keep_both"})) return;
    try {
      await post("/api/v1/maintenance/semantic-reviews/" + enc(rev.id) + "/resolve", {
        scope_id: s, expected_hash: rev.stale_state_hash, decision,
        decision_note: note.value.trim(), evidence_ref: evidence.value.trim() || null,
        merged_key: mergedKey.value.trim() || null, merged_title: mergedTitle.value.trim() || null,
        merged_content: mergedContent.value.trim() || null
      });
      notify("Tinjauan diselesaikan: " + {keep_both: "pertahankan keduanya", mark_contradiction: "tandai kontradiksi", author_merged: "tulis gabungan"}[decision] + ".");
      await load();
    } catch (e) { fail(e); await loadSemanticReviews(); }
  };
  a.append(
    make("div", "fields", field("Catatan keputusan (wajib)", note), field("Referensi bukti (wajib, kecuali pertahankan keduanya)", evidence)),
    make("div", "bar", button("Pertahankan keduanya", () => decide("keep_both")), button("Tandai kontradiksi", () => decide("mark_contradiction"))),
    disclosure("Tulis pernyataan gabungan",
      meta("Memakai catatan dan bukti di atas. Cadangan terverifikasi dibuat lebih dulu."),
      make("div", "fields", field("Kunci gabungan", mergedKey), field("Judul gabungan", mergedTitle), field("Isi gabungan", mergedContent, true)),
      make("div", "bar", button("Simpan gabungan", () => decide("author_merged"), "primary")))
  );
  return a;
}

async function loadSimilarityCandidates() {
  const s = scope;
  await loadInto("similarities", async () => {
    if (needsScope()) return [empty("Pilih memori pribadi atau sebuah proyek.")];
    const r = await api("/api/v1/maintenance/similarity-candidates?" + query({scope_id: s, limit: "20"}));
    if (s === scope) count("similarity", r.candidates.length, r.candidates.length >= 20);
    if (!r.candidates.length) return [empty("Tidak ada memori yang cukup mirip dalam pemindaian terbatas.")];
    const out = [meta("Dipindai " + r.scanned_nodes + " memori aktif" + (r.truncated ? " (dibatasi 250)." : ".") + " Metode: " + r.method)];
    r.candidates.forEach(m => {
      const a = record(m.source_title + " ↔ " + m.target_title, badge(m.score_percent + "% mirip"));
      a.append(meta(m.node_type + " · r" + m.source_revision + " / r" + m.target_revision),
        meta((m.basis || "bounded local token overlap") + " · kata sama: " + ((m.shared_tokens || []).join(", ") || "n/a")),
        disclosure("Bandingkan cuplikan",
          meta("A: " + m.source_key), el("div", m.source_excerpt, "content"),
          meta("B: " + m.target_key), el("div", m.target_excerpt, "content")),
        make("div", "bar", button("Buka tinjauan pemilik", async () => {
          try {
            await post("/api/v1/maintenance/semantic-reviews", {scope_id: s, left_node_id: m.source_id, right_node_id: m.target_id, score_percent: m.score_percent, basis: m.basis || "bounded local token overlap"});
            notify("Tinjauan dibuka. Tidak ada data berubah sampai Anda memutuskan di tab Keputusan makna.");
            await loadSemanticReviews();
          } catch (e) { fail(e); }
        })));
      out.push(a);
    });
    return out;
  }, loadSimilarityCandidates, forget("similarity"));
}

async function loadMerges() {
  const s = scope;
  await loadInto("merges", async () => {
    if (needsScope()) return [empty("Pilih memori pribadi atau sebuah proyek.")];
    const r = await api("/api/v1/maintenance/merges?" + query({scope_id: s, limit: "20"}));
    if (s === scope) count("merges", r.candidates.length, r.candidates.length >= 20);
    if (!r.candidates.length) return [empty("Tidak ada duplikat persis.")];
    return r.candidates.map(m => {
      const a = record(m.title, badge(m.node_type));
      a.append(meta(m.source_key + " → " + m.target_key), meta("ID lama " + m.source_id + " akan dialihkan ke " + m.target_id),
        make("div", "bar", button("Gabungkan duplikat", async () => {
          if (!await ask("LKE membuat cadangan penuh database yang terverifikasi, menyimpan snapshot pembatalan, menggabungkan bukti dan relasi, mengarsipkan duplikat, lalu mengalihkan ID lamanya. Lanjutkan?", {title: "Gabungkan duplikat", ok: "Lanjutkan", danger: true})) return;
          const confirmation = await askPhrase("Konfirmasi terakhir sebelum menggabungkan.", m.confirmation_phrase, {title: "Gabungkan duplikat", ok: "Gabungkan", danger: true});
          if (confirmation !== m.confirmation_phrase) return notify("Penggabungan dibatalkan: frasa konfirmasi tidak cocok.");
          try {
            const result = await post("/api/v1/maintenance/merges/" + enc(m.source_id) + "/apply", {scope_id: s, target_id: m.target_id, expected_hash: m.expected_hash, confirmation});
            notify("Duplikat digabung. ID pembatalan " + result.merge_id + " · cadangan terverifikasi: " + result.backup_file);
            await load();
          } catch (e) { fail(e); await loadMerges(); }
        }, "primary")));
      return a;
    });
  }, loadMerges, forget("merges"));
}

async function loadMergeUndos() {
  const s = scope;
  await loadInto("merge-undos", async () => {
    if (needsScope()) return [empty("Pilih memori pribadi atau sebuah proyek.")];
    const r = await api("/api/v1/maintenance/merge-undos?" + query({scope_id: s, limit: "20"}));
    if (!r.undos.length) return [empty("Tidak ada penggabungan yang bisa dibatalkan.")];
    return r.undos.map(u => {
      const a = record("Gabungan " + u.source_id.slice(0, 8) + " → " + u.target_id.slice(0, 8));
      a.append(meta("Dibuat " + when(u.created_at)), meta("ID pembatalan " + u.merge_id),
        make("div", "bar", button("Batalkan penggabungan", async () => {
          if (!await ask("LKE membuat cadangan terverifikasi lalu memulihkan snapshot penggabungan ini. Permintaan ditolak bila data terkait sudah berubah. Lanjutkan?", {title: "Batalkan penggabungan", ok: "Lanjutkan", danger: true})) return;
          const confirmation = await askPhrase("Konfirmasi terakhir sebelum memulihkan.", u.confirmation_phrase, {title: "Batalkan penggabungan", ok: "Pulihkan", danger: true});
          if (confirmation !== u.confirmation_phrase) return notify("Pembatalan dihentikan: frasa konfirmasi tidak cocok.");
          try {
            const result = await post("/api/v1/maintenance/merge-undos/" + enc(u.merge_id) + "/apply", {scope_id: s, expected_hash: u.expected_hash, confirmation});
            notify("Penggabungan dibatalkan. Cadangan sebelum pembatalan: " + result.backup_file);
            await load();
          } catch (e) { fail(e); await loadMergeUndos(); }
        })));
      return a;
    });
  }, loadMergeUndos);
}

/* ---------- Skills ---------- */
