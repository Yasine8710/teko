// Instagram Direct adapter. Instagram's class names are scrambled, so this goes by links,
// roles and where a message is drawn (mine on the right).
(() => {
  const K = window.__tekoKit;
  const S = {
    row: "a[href^='/direct/t/'], div[role='listitem'] a[href*='/direct/t/']",
    unread: "[aria-label*='Unread' i], [aria-label*='non lu' i]",
    pane: "div[role='main'], main",
    msg: "div[role='main'] div[role='row'], main div[role='row']",
    box: "div[role='textbox'][contenteditable='true']",
    send: "div[role='button']:is([aria-label='Send'], [aria-label='Envoyer'])",
  };
  const key = (r) => (r.getAttribute("href") ?? "").split("/").filter(Boolean).pop() ?? "";
  const nameOf = (r) => K.words(r).split("\n")[0] ?? "";
  window.__teko = {
    signedIn: () => location.pathname.startsWith("/direct") && !document.querySelector("input[name='username']"),
    unread: () => K.qa(S.row).filter((r) => K.q(S.unread, r) || /\bunread\b/i.test(r.getAttribute("aria-label") ?? "")).map((r) => ({ key: key(r), name: nameOf(r), preview: K.words(r).split("\n").slice(1).join(" ").slice(0, 120) })),
    current: () => (location.pathname.match(/\/direct\/t\/([^/]+)/) ?? [])[1] ?? null,
    open: (k) => K.press(K.qa(S.row).find((r) => key(r) === k)),
    lines() {
      const pane = K.q(S.pane);
      if (!pane) return [];
      return K.qa(S.msg).slice(-40).map((m) => ({ mine: K.onRight(m, pane), words: K.words(m) })).filter((l) => l.words);
    },
    send(words) {
      const box = K.q(S.box);
      if (!K.type(box, words)) return false;
      const btn = K.q(S.send);
      if (btn) K.press(btn);
      else K.enter(box);
      return true;
    },
  };
})();
