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
    // unverified (#151): a group's row, and the @ badge of a mention in it.
    group: "[data-icon^='default-group'], [data-icon='group']",
    mention: "[data-icon='mention'], [data-icon*='at-mention'], span[aria-label*='mention' i]",
    // unverified (#150): the play button of a voice note.
    voice: "span[data-icon='audio-play'], button[aria-label*='voice message' i]",
    send: "#main footer button[aria-label='Send'], #main footer span[data-icon='send'], #main footer span[data-icon='wds-ic-send-filled']",
  };
  const rows = () => K.qa(S.row).filter((r) => K.q(S.name, r));
  const nameOf = (r) => K.q(S.name, r)?.getAttribute("title") ?? "";
  window.__teko = {
    signedIn: () => !!K.q(S.list),
    unread: () => rows().filter((r) => K.q(S.unread, r)).map((r) => {
      const titled = K.qa(S.name, r);
      const preview = titled.length > 1 ? titled[titled.length - 1].getAttribute("title") ?? "" : K.words(r).split("\n").slice(-2, -1)[0] ?? "";
      return K.marks({ key: nameOf(r), name: nameOf(r), preview }, !!K.q(S.group, r), K.q(S.mention, r) || K.mentionWords.test(preview));
    }),
    chats: () => rows().map((r) => ({ key: nameOf(r), name: nameOf(r) })),
    current: () => K.words(K.q(S.head)) || null,
    open: (key) => K.press(rows().find((r) => nameOf(r) === key)?.querySelector(S.name)),
    home: () => document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", code: "Escape", keyCode: 27, bubbles: true })),
    // Ids lost their true_/false_ mark (live page 2026-12-03): then mine = drawn nearer the
    // chat's right edge (incoming text sits ~70 px from the left, mine ~150 px from the right).
    lines() {
      const pane = K.q("#main")?.getBoundingClientRect();
      return K.qa(S.msg).slice(-40).map((m) => {
        const id = m.getAttribute("data-id") ?? "", t = K.q(S.msgWords, m), r = t?.getBoundingClientRect();
        const mine = /^(true|false)_/.test(id) ? id.startsWith("true_") : !!(r && pane && r.left - pane.left > pane.right - r.right);
        return K.line(m, mine, K.words(t), S.voice);
      }).filter((l) => l.words || l.media);
    },
    mediaStart: (ref) => K.mediaStart(ref, S.voice),
    mediaTake: (ref) => K.mediaTake(ref),
    send: (words) => K.type(K.q(S.box), words),
    submit: (press) => K.submit(K.q(S.box), K.q(S.send)?.closest("button") ?? K.q(S.send), press),
  };
})();
