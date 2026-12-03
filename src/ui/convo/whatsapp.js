// WhatsApp Web adapter (unverified selectors are marked in tests/live-checklist.md).
(() => {
  const K = window.__tekoKit;
  const S = {
    list: "#pane-side",
    row: "#pane-side [role='listitem'], #pane-side [role='row']",
    name: "span[title]",
    unread: "span[aria-label*='unread' i], span[aria-label*='non lu' i], span[aria-label*='no leído' i], span[aria-label*='ungelesen' i], span[aria-label*='غير مقروءة']",
    head: "#main header span[dir='auto']",
    msg: "#main div[data-id]",
    msgWords: ".selectable-text",
    box: "#main footer div[contenteditable='true']",
    send: "#main footer button[aria-label='Send'], #main footer span[data-icon='send'], #main footer span[data-icon='wds-ic-send-filled']",
  };
  const rows = () => K.qa(S.row).filter((r) => K.q(S.name, r));
  const nameOf = (r) => K.q(S.name, r)?.getAttribute("title") ?? "";
  window.__teko = {
    signedIn: () => !!K.q(S.list),
    unread: () => rows().filter((r) => K.q(S.unread, r)).map((r) => {
      const titled = K.qa(S.name, r);
      return { key: nameOf(r), name: nameOf(r), preview: titled.length > 1 ? titled[titled.length - 1].getAttribute("title") ?? "" : K.words(r).split("\n").slice(-2, -1)[0] ?? "" };
    }),
    current: () => K.words(K.q(S.head)) || null,
    open: (key) => K.press(rows().find((r) => nameOf(r) === key)?.querySelector(S.name)),
    home: () => document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", code: "Escape", keyCode: 27, bubbles: true })),
    lines: () => K.qa(S.msg).slice(-40).map((m) => ({ mine: (m.getAttribute("data-id") ?? "").startsWith("true_"), words: K.words(K.q(S.msgWords, m)) })).filter((l) => l.words),
    send(words) {
      const box = K.q(S.box);
      if (!K.type(box, words)) return false;
      const btn = K.q(S.send);
      if (btn) K.press(btn.closest("button") ?? btn);
      else K.enter(box);
      return true;
    },
  };
})();
