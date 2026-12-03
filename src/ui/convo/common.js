// Shared by every chat app adapter (conversation takeover). Rust sends this file and one app
// file in front of each call (WebView2 ExecuteScript); together they define window.__teko:
// signedIn(), unread() [{key, name, preview}], current() key|null, open(key) bool,
// lines() [{mine, words}], send(words) bool. Selectors live in each app file's S table, so a
// site change is a one-line fix. Nothing here reads anything but the chat list and the open chat.
window.__tekoKit = {
  q: (sel, root = document) => root.querySelector(sel),
  qa: (sel, root = document) => Array.from(root.querySelectorAll(sel)),
  words: (el) => (el?.innerText ?? el?.textContent ?? "").replace(/\s+\n/g, "\n").trim(),
  /** A press the way the apps listen for it (some only on mousedown). */
  press(el) {
    if (!el) return false;
    for (const type of ["pointerdown", "mousedown", "pointerup", "mouseup", "click"]) {
      el.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, view: window, button: 0 }));
    }
    return true;
  },
  /** Types into a rich editor (Lexical, Draft, contenteditable) so the app's own state sees it. */
  type(box, words) {
    if (!box) return false;
    box.focus();
    document.execCommand("selectAll", false);
    document.execCommand("delete", false);
    const parts = String(words).split("\n");
    parts.forEach((p, i) => {
      if (i) document.execCommand("insertLineBreak", false);
      if (p) document.execCommand("insertText", false, p);
    });
    box.dispatchEvent(new InputEvent("input", { bubbles: true }));
    return true;
  },
  enter(box) {
    for (const type of ["keydown", "keypress", "keyup"]) {
      box.dispatchEvent(new KeyboardEvent(type, { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true, cancelable: true }));
    }
  },
  /** For apps without a sender mark: a message drawn on the right half is mine. */
  onRight(el, pane) {
    const r = el.getBoundingClientRect(), p = pane.getBoundingClientRect();
    return r.left + r.width / 2 > p.left + p.width / 2;
  },
};
