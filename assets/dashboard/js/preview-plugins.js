"use strict";
// Trusted, bundled preview extensions only. Vault content never supplies executable code.
const notePreviewPlugins = (() => {
  const registry = new Map(), prefix = "lke-preview-plugin:";
  function register(plugin) {
    if (!/^[a-z-]{1,32}$/.test(plugin.id) || registry.has(plugin.id) ||
        typeof plugin.label !== "string" || typeof plugin.render !== "function") {
      throw Error("Invalid preview plugin");
    }
    registry.set(plugin.id, plugin);
  }
  function enabled(id) {
    try { return localStorage.getItem(prefix + id) !== "off"; } catch (_) { return true; }
  }
  function toggle(id, value) {
    if (!registry.has(id)) return;
    try { localStorage.setItem(prefix + id, value ? "on" : "off"); } catch (_) {}
    if (!$("note-preview").hidden) renderNoteMarkdown($("note-preview"), $("note-body").value,
      noteLinks, followNoteLink, {scope, noteId: noteCurrent?.id});
  }
  function render(type, data, context) {
    for (const plugin of registry.values()) {
      if (!enabled(plugin.id)) continue;
      const result = plugin.render(type, data, context);
      if (result instanceof Node) return result;
    }
    return null;
  }
  function settings(target) {
    target.replaceChildren();
    for (const plugin of registry.values()) {
      const row = document.createElement("label"); row.className = "note-plugin-toggle";
      const checkbox = document.createElement("input"); checkbox.type = "checkbox";
      checkbox.checked = enabled(plugin.id);
      checkbox.addEventListener("change", () => toggle(plugin.id, checkbox.checked));
      row.append(checkbox, document.createTextNode(plugin.label)); target.append(row);
    }
  }
  return {register, render, settings};
})();

notePreviewPlugins.register({
  id: "equations", label: "Persamaan matematika (KaTeX)",
  render(type, data) {
    if (type !== "math" || !globalThis.katex) return null;
    const node = document.createElement(data.display ? "div" : "span");
    node.className = data.display ? "note-equation" : "note-inline-equation";
    if (data.tex.length > 2048) { node.textContent = data.tex; return node; }
    try {
      katex.render(data.tex, node, {displayMode: data.display, throwOnError: false,
        trust: false, maxExpand: 100, maxSize: 10, output: "htmlAndMathml"});
    } catch (_) { node.textContent = data.tex; }
    return node;
  }
});

notePreviewPlugins.register({
  id: "media", label: "Embed gambar, audio, video, dan PDF lokal",
  render(type, data, context) {
    if (type !== "media" || !context.scope || !context.noteId) return null;
    const path = data.path.trim().replace(/\\/g, "/");
    if (!path || path.length > 240 || path.startsWith("/") ||
        path.split("/").some(part => !part || part === "." || part === ".." || part === ".obsidian") ||
        /^[a-z][a-z\d+.-]*:/i.test(path)) return null;
    const ext = path.split(".").at(-1).toLowerCase();
    if (!/^(png|jpe?g|gif|webp|avif|mp3|ogg|wav|m4a|mp4|webm|pdf)$/.test(ext)) return null;
    const src = "/api/v1/workspace/vault/media?" + new URLSearchParams({scope_id: context.scope,
      note_id: context.noteId, path});
    const wrap = document.createElement("span"); wrap.className = "note-media";
    if (/^(png|jpe?g|gif|webp|avif)$/.test(ext)) {
      const img = document.createElement("img"); img.src = src; img.loading = "lazy";
      img.decoding = "async"; img.alt = data.alt || path;
      const width = Number(data.size);
      if (Number.isInteger(width) && width >= 32 && width <= 900) img.width = width;
      wrap.append(img);
    } else if (/^(mp3|ogg|wav|m4a)$/.test(ext)) {
      const audio = document.createElement("audio"); audio.controls = true; audio.preload = "none";
      audio.src = src; wrap.append(audio);
    } else if (/^(mp4|webm)$/.test(ext)) {
      const video = document.createElement("video"); video.controls = true; video.preload = "none";
      video.src = src; wrap.append(video);
    } else {
      const frame = document.createElement("iframe"); frame.src = src; frame.loading = "lazy";
      frame.title = data.alt || path; frame.setAttribute("sandbox", ""); wrap.append(frame);
      const open = document.createElement("a"); open.href = src; open.target = "_blank";
      open.rel = "noopener noreferrer"; open.textContent = "Buka PDF lokal"; wrap.append(open);
    }
    const caption = document.createElement("span"); caption.className = "note-media-caption";
    caption.textContent = data.alt || path;
    wrap.append(caption); return wrap;
  }
});

notePreviewPlugins.settings($("note-plugin-settings"));
