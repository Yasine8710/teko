// The small markdown AI answers use (headings, lists, bold, italic, code, code blocks) as DOM nodes.
// Text only ever goes in through text nodes, so an answer can never inject markup.

/** Bold, inline code and italic inside one line. */
function inline(el, s) {
  const re = /\*\*(.+?)\*\*|`([^`]+)`|\*([^*\s](?:[^*]*[^*\s])?)\*/g;
  let at = 0;
  for (let m; (m = re.exec(s)); ) {
    if (m.index > at) el.append(s.slice(at, m.index));
    const n = document.createElement(m[1] !== undefined ? "strong" : m[2] !== undefined ? "code" : "em");
    n.textContent = m[1] ?? m[2] ?? m[3];
    el.append(n);
    at = re.lastIndex;
  }
  if (at < s.length) el.append(s.slice(at));
}

/** Replaces `el`'s children with `src` rendered. Unclosed marks (mid-stream) stay as typed. */
export function renderMarkdown(el, src) {
  el.replaceChildren();
  let list = null;
  let para = null;
  let code = null; // the lines of an open ``` block
  let pre = null;
  for (const line of src.replace(/\r/g, "").split("\n")) {
    if (code) {
      if (/^\s*```/.test(line)) code = null;
      else {
        code.push(line);
        pre.firstChild.textContent = code.join("\n");
      }
      continue;
    }
    if (/^\s*```/.test(line)) {
      list = para = null;
      pre = document.createElement("pre");
      pre.append(document.createElement("code"));
      el.append(pre);
      code = [];
      continue;
    }
    if (!line.trim() || /^\s*([-*_])\s*\1\s*\1[\s\-*_]*$/.test(line)) {
      list = para = null;
      continue;
    }
    let m = /^\s{0,3}#{1,6}\s+(.*)$/.exec(line);
    if (m) {
      list = para = null;
      const h = document.createElement("h4");
      inline(h, m[1].replace(/\s#+\s*$/, ""));
      el.append(h);
      continue;
    }
    m = /^\s*([-*•+]|\d{1,3}[.)])\s+(.*)$/.exec(line);
    if (m) {
      const tag = /\d/.test(m[1]) ? "OL" : "UL";
      para = null;
      if (!list || list.tagName !== tag) {
        list = document.createElement(tag);
        if (tag === "OL" && parseInt(m[1], 10) > 1) list.start = parseInt(m[1], 10);
        el.append(list);
      }
      const li = document.createElement("li");
      inline(li, m[2]);
      list.append(li);
      continue;
    }
    list = null;
    if (para) para.append(document.createElement("br"));
    else {
      para = document.createElement("p");
      el.append(para);
    }
    inline(para, line.trim());
  }
}
