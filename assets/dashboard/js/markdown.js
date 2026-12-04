"use strict";
// Inert Markdown parser. Bundled preview plugins handle math and owner-only local media.
function renderNoteMarkdown(container, source, links, follow, context = {}) {
  if (!context.embedBudget) context.embedBudget = {remaining: 6};
  if (!context.visited) context.visited = new Set(context.noteId ? [context.noteId] : []);
  if (context.depth == null) context.depth = 0;
  context.follow = follow;
  const lines = source.replace(/\r\n?/g, "\n").split("\n");
  const refs = new Map(), footnotes = new Map();
  for (let i = 0; i < lines.length; i++) {
    const def = lines[i].match(/^\[([^\]]+)\]:\s+(https?:\/\/\S+)\s*$/);
    const foot = lines[i].match(/^\[\^([^\]]+)\]:\s+(.+)$/);
    if (def) { refs.set(def[1].toLowerCase(), def[2]); lines[i] = ""; }
    if (foot) { footnotes.set(foot[1], foot[2]); lines[i] = ""; }
  }
  function dom(tag, className) {
    const n = document.createElement(tag);
    if (className) n.className = className;
    return n;
  }
  function addInline(parent, input, depth = 0) {
    if (depth > 8 || !input) { parent.append(document.createTextNode(input)); return; }
    let index = 0;
    while (index < input.length) {
      const rest = input.slice(index);
      if (rest.startsWith("%%")) {
        const end = input.indexOf("%%", index + 2);
        if (end >= 0) { index = end + 2; continue; }
      }
      if (rest.startsWith("\\(")) {
        const end = rest.indexOf("\\)", 2);
        if (end > 2) {
          const tex = rest.slice(2, end);
          const rendered = notePreviewPlugins.render("math", {tex, display: false}, context);
          const fallback = dom("code", "note-math"); fallback.textContent = tex;
          parent.append(rendered || fallback); index += end + 2; continue;
        }
      }
      if (rest[0] === "\\" && rest.length > 1) {
        parent.append(document.createTextNode(rest[1])); index += 2; continue;
      }
      const wiki = rest.match(/^(!?)\[\[([^\]\n]{1,200})\]\]/);
      if (wiki) {
        const [raw, embed, spec] = wiki;
        const [full, alias] = spec.split("|");
        const media = embed ? notePreviewPlugins.render("media", {path: full, alt: full, size: alias}, context) : null;
        if (media) { parent.append(media); index += raw.length; continue; }
        const target = full.split("#")[0].trim().replace(/\.md$/i, "");
        const label = alias || full;
        const link = links.find(l => l.raw_target === target || l.raw_target === full);
        if (embed && link?.target_kind === "note" && link.target_id) {
          const transclusion = notePreviewPlugins.render("note-embed", {link, label}, context);
          if (transclusion) { parent.append(transclusion); index += raw.length; continue; }
        }
        if (link?.target_id) {
          const n = dom("button", "note-inline-link");
          n.type = "button"; n.textContent = (embed ? "↳ " : "") + label;
          n.addEventListener("click", () => follow(link));
          parent.append(n);
        } else {
          const n = dom("span", "note-unresolved");
          n.textContent = (embed ? "↳ " : "") + label; parent.append(n);
        }
        index += raw.length; continue;
      }
      const image = rest.match(/^!\[([^\]\n]*)\]\(([^)\n]+)\)/);
      if (image) {
        const media = notePreviewPlugins.render("media", {path: image[2], alt: image[1]}, context);
        if (media) { parent.append(media); index += image[0].length; continue; }
        const n = dom("span", "note-embed");
        n.textContent = "Media lokal: " + (image[1] || image[2]) + " (hubungkan vault dan simpan catatan)";
        parent.append(n); index += image[0].length; continue;
      }
      const link = rest.match(/^\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)(?:\s+"[^"]*")?\)/) ||
        rest.match(/^\[([^\]\n]+)\]\[([^\]\n]+)\]/);
      if (link) {
        const href = link[2].startsWith("http") ? link[2] : refs.get(link[2].toLowerCase());
        if (href) {
          const a = dom("a"); a.textContent = link[1]; a.href = href;
          a.target = "_blank"; a.rel = "noopener noreferrer"; parent.append(a);
          index += link[0].length; continue;
        }
      }
      const foot = rest.match(/^\[\^([^\]\n]+)\]/);
      if (foot && footnotes.has(foot[1])) {
        const n = dom("sup"); n.textContent = "[" + foot[1] + "]";
        n.title = footnotes.get(foot[1]); parent.append(n); index += foot[0].length; continue;
      }
      const code = rest.match(/^(`+)([\s\S]*?)\1/);
      if (code) {
        const n = dom("code"); n.textContent = code[2]; parent.append(n); index += code[0].length; continue;
      }
      const math = rest.match(/^\$([^$\n]+)\$/);
      if (math) {
        const rendered = notePreviewPlugins.render("math", {tex: math[1], display: false}, context);
        const fallback = dom("code", "note-math"); fallback.textContent = math[1];
        parent.append(rendered || fallback); index += math[0].length; continue;
      }
      let matched = false;
      for (const [delimiter, tag] of [["**", "strong"], ["__", "strong"], ["~~", "s"],
          ["==", "mark"], ["*", "em"], ["_", "em"]]) {
        if (!rest.startsWith(delimiter)) continue;
        const end = input.indexOf(delimiter, index + delimiter.length);
        if (end <= index + delimiter.length) continue;
        const n = dom(tag);
        addInline(n, input.slice(index + delimiter.length, end), depth + 1);
        parent.append(n); index = end + delimiter.length; matched = true; break;
      }
      if (matched) continue;
      parent.append(document.createTextNode(input[index])); index++;
    }
  }
  function lineBlock(line, tag = "p") {
    const n = dom(tag); addInline(n, line); return n;
  }
  function cells(line) {
    return line.trim().replace(/^\|/, "").replace(/\|$/, "").split(/(?<!\\)\|/).map(s => s.trim().replace(/\\\|/g, "|"));
  }
  const result = document.createDocumentFragment();
  let i = 0;
  if (lines[0] === "---") {
    const end = lines.indexOf("---", 1);
    if (end > 0 && end <= 80) {
      const details = dom("details", "note-properties");
      const summary = dom("summary"); summary.textContent = "Properties";
      const pre = dom("pre"); pre.textContent = lines.slice(1, end).join("\n");
      details.append(summary, pre); result.append(details); i = end + 1;
    }
  }
  const isBlock = line => /^\s*(?:#{1,6}\s|>|[-*+]\s|\d+[.)]\s|`{3,}|~{3,}|\$\$|\\\[|---\s*$)/.test(line);
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) { i++; continue; }
    const fence = line.match(/^\s*(`{3,}|~{3,})(.*)$/);
    if (fence) {
      const code = [], marker = fence[1][0], size = fence[1].length;
      i++;
      while (i < lines.length && !new RegExp("^\\s*" + marker + "{" + size + ",}\\s*$").test(lines[i])) code.push(lines[i++]);
      if (i < lines.length) i++;
      const pre = dom("pre", "note-code");
      const label = dom("small"); label.textContent = fence[2].trim().slice(0, 60);
      const body = dom("code"); body.textContent = code.join("\n");
      pre.append(label, body); result.append(pre); continue;
    }
    if (/^\s*(?:\$\$|\\\[)/.test(line)) {
      const bracket = /^\s*\\\[/.test(line), open = bracket ? "\\[" : "$$", close = bracket ? "\\]" : "$$";
      const start = line.indexOf(open) + open.length, first = line.slice(start);
      const math = []; i++;
      if (first.includes(close)) math.push(first.slice(0, first.indexOf(close)));
      else {
        math.push(first);
        while (i < lines.length && !lines[i].includes(close)) math.push(lines[i++]);
        if (i < lines.length) { math.push(lines[i].slice(0, lines[i].indexOf(close))); i++; }
      }
      const tex = math.join("\n").trim();
      const rendered = notePreviewPlugins.render("math", {tex, display: true}, context);
      const fallback = dom("pre", "note-math"); fallback.textContent = tex;
      result.append(rendered || fallback); continue;
    }
    const heading = line.match(/^\s*(#{1,6})\s+(.+?)\s*#*\s*$/);
    if (heading) { result.append(lineBlock(heading[2], "h" + heading[1].length)); i++; continue; }
    if (/^\s*(?:---+|___+|\*\*\*+)\s*$/.test(line)) { result.append(dom("hr")); i++; continue; }
    if (line.includes("|") && i + 1 < lines.length &&
        /^\s*\|?\s*:?-{3,}:?(?:\s*\|\s*:?-{3,}:?)+\s*\|?\s*$/.test(lines[i + 1])) {
      const table = dom("table"), header = dom("tr");
      for (const cell of cells(line)) header.append(lineBlock(cell, "th"));
      const head = dom("thead"); head.append(header); table.append(head);
      i += 2; const body = dom("tbody");
      while (i < lines.length && lines[i].trim() && lines[i].includes("|")) {
        const row = dom("tr"); for (const cell of cells(lines[i++])) row.append(lineBlock(cell, "td"));
        body.append(row);
      }
      table.append(body); result.append(table); continue;
    }
    if (/^\s*>/.test(line)) {
      const quoted = [];
      while (i < lines.length && /^\s*>/.test(lines[i])) quoted.push(lines[i++].replace(/^\s*>\s?/, ""));
      const callout = quoted[0].match(/^\[!([\w-]+)\]([+-])?\s*(.*)$/i);
      const wrapper = dom(callout ? (callout[2] ? "details" : "aside") : "blockquote", callout ? "note-callout" : "");
      if (callout) {
        if (callout[2]) wrapper.open = callout[2] === "+";
        const title = dom(callout[2] ? "summary" : "strong"); title.textContent = callout[3] || callout[1];
        wrapper.append(title); quoted.shift();
      }
      for (const q of quoted) wrapper.append(lineBlock(q));
      result.append(wrapper); continue;
    }
    const bullet = line.match(/^\s*([-*+]|\d+[.)])\s+/);
    if (bullet) {
      const ordered = /^\d/.test(bullet[1]), list = dom(ordered ? "ol" : "ul");
      while (i < lines.length && lines[i].match(/^\s*([-*+]|\d+[.)])\s+/) &&
        /^\d/.test(lines[i].trim()) === ordered) {
        const content = lines[i++].replace(/^\s*(?:[-*+]|\d+[.)])\s+/, "");
        const task = content.match(/^\[([ xX])\]\s*/);
        const item = dom("li");
        if (task) {
          const check = dom("input"); check.type = "checkbox"; check.disabled = true;
          check.checked = task[1].toLowerCase() === "x"; item.append(check);
        }
        addInline(item, task ? content.slice(task[0].length) : content);
        list.append(item);
      }
      result.append(list); continue;
    }
    const paragraph = [line]; i++;
    while (i < lines.length && lines[i].trim() && !isBlock(lines[i]) &&
        !(i + 1 < lines.length && /^\s*[=-]{3,}\s*$/.test(lines[i + 1]))) paragraph.push(lines[i++]);
    if (i < lines.length && /^\s*[=-]{3,}\s*$/.test(lines[i]) && paragraph.length === 1) {
      result.append(lineBlock(paragraph[0], lines[i].trim()[0] === "=" ? "h1" : "h2")); i++; continue;
    }
    result.append(lineBlock(paragraph.join(" "), "p"));
  }
  if (footnotes.size) {
    const section = dom("section", "note-footnotes"), list = dom("ol");
    for (const [key, value] of footnotes) list.append(lineBlock(key + ": " + value, "li"));
    section.append(list); result.append(section);
  }
  container.replaceChildren(result);
}
