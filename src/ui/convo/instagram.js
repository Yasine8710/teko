// Instagram Direct adapter. Instagram scrambles class names, so this goes by roles, the text a
// row shows and where a message is drawn. Checked on the live page 2026-12-03 (French UI):
// chat rows are div[role=button] with a picture, two or more lines (name, last message) and a
// hidden "Non lu"/"Unread" line when unread; the open chat has its name in an h2 at the top of
// the chat column, messages are div[dir=auto] inside role=presentation, the box is the
// contenteditable role=textbox, and the other person's messages sit at the column's left.
(() => {
  const K = window.__tekoKit;
  const S = {
    group: "[aria-label*='group' i], [aria-label*='groupe' i], [aria-label*='grupo' i], [aria-label*='gruppe' i]", // unverified (#151)
    voice: "[aria-label='Play'][role='button'], audio", // unverified (#150)
    row: "div[role='button'][tabindex]",
    unreadWord: /^(unread|non lu|no leído|ungelesen|non letto|غير مقروءة)$/i,
    main: "[role='main']",
    head: "h2",
    msg: "[role='presentation'] div[dir='auto']",
    box: "[role='textbox'][contenteditable='true']",
    sendWord: /^(send|envoyer|enviar|senden|invia|إرسال)$/i,
  };
  const linesOf = (el) => (el.innerText ?? "").split("\n").map((s) => s.trim()).filter(Boolean);
  /** The chat list: rows with a picture, a name and a last message; not the notes/stories strip. */
  const rows = () => K.qa(S.row).filter((r) => {
    const h = r.getBoundingClientRect().height;
    return r.querySelector("img") && h > 40 && h < 110 && linesOf(r).length >= 2;
  });
  const nameOf = (r) => linesOf(r)[0] ?? "";
  /** The open chat's column: from just left of the message box to the page's right side. */
  const column = () => {
    const box = K.q(S.box), main = K.q(S.main);
    if (!box || !main) return null;
    const b = box.getBoundingClientRect(), m = main.getBoundingClientRect();
    return { left: b.left - 70, right: m.right };
  };
  window.__teko = {
    signedIn: () => location.pathname.startsWith("/direct") && !document.querySelector("input[name='username']") && rows().length > 0,
    unread: () => rows().filter((r) => linesOf(r).some((l) => S.unreadWord.test(l))).map((r) => {
      const preview = linesOf(r)[1] ?? "";
      return K.marks({ key: nameOf(r), name: nameOf(r), preview }, !!K.q(S.group, r), K.mentionWords.test(preview));
    }),
    chats: () => rows().map((r) => ({ key: nameOf(r), name: nameOf(r) })),
    current() {
      const col = column();
      if (!col) return null;
      const h = K.qa(S.head, K.q(S.main)).find((e) => {
        const r = e.getBoundingClientRect();
        return r.top >= 0 && r.top < 160 && r.left >= col.left;
      });
      return h ? K.words(h) : null;
    },
    open: (key) => K.press(rows().find((r) => nameOf(r) === key)),
    home: () => location.pathname.startsWith("/direct/t/") && location.assign("/direct/inbox/"),
    lines() {
      const col = column();
      if (!col) return [];
      return K.qa(S.msg, K.q(S.main))
        .filter((e) => !e.querySelector("div[dir='auto']") && e.getBoundingClientRect().left >= col.left && e.getBoundingClientRect().height > 0)
        .slice(-40)
        .map((e) => {
          const r = e.getBoundingClientRect();
          return K.line(e, r.left - col.left > col.right - r.right, K.words(e), S.voice);
        })
        .filter((l) => l.words || l.media);
    },
    mediaStart: (ref) => K.mediaStart(ref, S.voice),
    mediaTake: (ref) => K.mediaTake(ref),
    send: (words) => K.type(K.q(S.box), words),
    submit: (press) => K.submit(K.q(S.box), K.qa("[role='button']").find((b) => S.sendWord.test((b.innerText ?? "").trim()) || S.sendWord.test(b.getAttribute("aria-label") ?? "")), press),
  };
})();
