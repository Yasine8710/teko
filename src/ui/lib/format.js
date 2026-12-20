// Formatting the answer in place (#257): bold and italic wrap the selected words; list, heading and
// clear change the lines the selection touches. The answer is a flat list of blocks (p, h4, li, pre)
// so every change is: read the blocks, change some, write them back. Text only moves as DOM nodes.

const BLOCKS = new Set(["P", "H4", "PRE"]);
const INLINE = { bold: "STRONG", italic: "EM" };

/** Character offsets of the selection inside `root`, counting text nodes only. */
function offsets(root, range) {
  const at = (node, off) => {
    const r = document.createRange();
    r.setStart(root, 0);
    r.setEnd(node, off);
    return r.toString().length;
  };
  return [at(range.startContainer, range.startOffset), at(range.endContainer, range.endOffset)];
}

/** The text node and offset `n` characters into `root`. */
function point(root, n) {
  const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let last = null;
  for (let t; (t = walk.nextNode()); last = t) {
    if (n <= t.length) return [t, n];
    n -= t.length;
  }
  return last ? [last, last.length] : [root, 0];
}

function select(root, [a, b]) {
  const r = document.createRange();
  r.setStart(...point(root, a));
  r.setEnd(...point(root, b));
  const sel = getSelection();
  sel.removeAllRanges();
  sel.addRange(r);
}

/** Plain text (a fix, a rewrite) becomes one paragraph per line; the offsets lose their line breaks. */
function toBlocks(root, span) {
  if ([...root.childNodes].every((n) => n.nodeType === 1 && (BLOCKS.has(n.tagName) || n.tagName === "UL" || n.tagName === "OL")))
    return span;
  const text = root.textContent;
  const cut = (n) => n - (text.slice(0, n).match(/\n/g) || []).length;
  root.replaceChildren(
    ...text.split("\n").map((line) => {
      const p = document.createElement("p");
      if (line) p.textContent = line;
      else p.append(document.createElement("br"));
      return p;
    }),
  );
  root.classList.add("md", "rich");
  return span.map(cut);
}

/** The answer's blocks in order: { kind: p|h4|pre|ul|ol, el } with list items flattened. */
function blocks(root) {
  const out = [];
  for (const el of root.children) {
    if (el.tagName === "UL" || el.tagName === "OL") for (const li of el.children) out.push({ kind: el.tagName.toLowerCase(), el: li });
    else out.push({ kind: el.tagName.toLowerCase(), el });
  }
  return out;
}

/** Writes blocks back, grouping neighbouring list items into one list. */
function write(root, list) {
  const out = [];
  for (const b of list) {
    const tag = b.kind === "ul" || b.kind === "ol" ? "li" : b.kind;
    const el = b.el.tagName.toLowerCase() === tag ? b.el : document.createElement(tag);
    if (el !== b.el) el.append(...b.el.childNodes);
    if (tag !== "li") out.push(el);
    else {
      const prev = out[out.length - 1];
      if (prev && prev.tagName.toLowerCase() === b.kind) prev.append(el);
      else {
        const l = document.createElement(b.kind);
        l.append(el);
        out.push(l);
      }
    }
  }
  root.replaceChildren(...out);
}

/** Whether block `el` holds any of the characters [a, b). */
function touched(root, el, [a, b]) {
  const r = document.createRange();
  r.setStart(root, 0);
  r.setEndBefore(el);
  const start = r.toString().length;
  const end = start + el.textContent.length;
  return a === b ? a >= start && a <= end : a < end && b > start;
}

function wrap(root, tag, span) {
  const list = blocks(root).filter((b) => touched(root, b.el, span));
  const ranges = list.map(({ el }) => {
    const r = document.createRange();
    r.selectNodeContents(el);
    const [a, b] = offsets(root, r);
    return [Math.max(a, span[0]), Math.min(b, span[1])];
  });
  // Already all inside this mark: take it off instead.
  const inside = (n) => n.parentElement?.closest(tag.toLowerCase());
  const [s] = point(root, span[0] + (span[1] > span[0] ? 1 : 0));
  const [e] = point(root, span[1]);
  const on = inside(s) && inside(s) === inside(e) && root.contains(inside(s));
  if (on) {
    const m = inside(s);
    m.replaceWith(...m.childNodes);
    return;
  }
  for (const [a, b] of ranges.reverse()) {
    if (b <= a) continue;
    const r = document.createRange();
    r.setStart(...point(root, a));
    r.setEnd(...point(root, b));
    const frag = r.extractContents();
    frag.querySelectorAll(tag).forEach((n) => n.replaceWith(...n.childNodes));
    const m = document.createElement(tag);
    m.append(frag);
    r.insertNode(m);
  }
}

/** Applies `kind` (bold, italic, list, heading, clear) to the selection inside `root`. True when it changed. */
export function applyFormat(root, kind) {
  const sel = getSelection();
  if (!sel.rangeCount || !root.contains(sel.getRangeAt(0).commonAncestorContainer)) return false;
  let span = toBlocks(root, offsets(root, sel.getRangeAt(0)));
  if (INLINE[kind]) wrap(root, INLINE[kind], span);
  else {
    const all = blocks(root);
    const hit = all.filter((b) => touched(root, b.el, span));
    if (!hit.length) return false;
    const to = kind === "list" ? "ul" : kind === "heading" ? "h4" : "p";
    const off = kind !== "clear" && hit.every((b) => b.kind === to || (to === "ul" && b.kind === "ol"));
    for (const b of hit) {
      b.kind = off ? "p" : to;
      if (kind === "clear") b.el.textContent = b.el.textContent;
    }
    write(root, all);
  }
  root.normalize();
  select(root, span);
  return true;
}

/** The formatted answer as plain text: lists keep their marks, every block on its own line. */
export function toPlain(root) {
  return blocks(root)
    .map(({ kind, el }) => {
      const text = el.innerText ?? el.textContent;
      if (kind === "ul") return `- ${text}`;
      if (kind === "ol") return `${[...el.parentElement.children].indexOf(el) + (el.parentElement.start || 1)}. ${text}`;
      return text;
    })
    .join("\n");
}

/** The answer as clean HTML for the clipboard: no classes, no diff marks. */
export function toHtml(root) {
  const c = root.cloneNode(true);
  c.querySelectorAll("ins, del, mark").forEach((n) => n.replaceWith(...n.childNodes));
  c.querySelectorAll("*").forEach((n) => [...n.attributes].forEach((a) => a.name !== "start" && n.removeAttribute(a.name)));
  return c.innerHTML;
}
