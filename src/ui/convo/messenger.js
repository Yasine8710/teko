// Messenger (facebook.com/messages) adapter. Class names are scrambled, so this goes by links,
// roles and where a message is drawn (mine on the right).
(() => {
  const K = window.__tekoKit;
  const S = {
    group: "[aria-label*='group' i], [aria-label*='groupe' i], [aria-label*='grupo' i], [aria-label*='gruppe' i]", // unverified (#151)
    voice: "[aria-label='Play'][role='button'], audio", // unverified (#150)
    row: "a[href*='/messages/t/'], a[href*='/messages/e2ee/t/']",
    unread: "[aria-label*='Unread' i], [aria-label*='non lu' i]",
    pane: "div[role='main']",
    msg: "div[role='main'] div[role='row']",
    box: "div[role='main'] div[role='textbox'][contenteditable='true']",
    send: "div[role='main'] div[role='button']:is([aria-label*='Press enter to send' i], [aria-label='Send'])",
  };
  const key = (r) => (r.getAttribute("href") ?? "").split("/").filter(Boolean).pop() ?? "";
  const nameOf = (r) => K.words(r).split("\n")[0] ?? "";
  window.__teko = {
    signedIn: () => !!K.q(S.row) || location.pathname.startsWith("/messages/t/"),
    unread: () => K.qa(S.row).filter((r) => K.q(S.unread, r)).map((r) => {
      const preview = K.words(r).split("\n").slice(1).join(" ").slice(0, 120);
      return K.marks({ key: key(r), name: nameOf(r), preview }, !!K.q(S.group, r), K.mentionWords.test(preview));
    }),
    chats: () => K.qa(S.row).map((r) => ({ key: key(r), name: nameOf(r) })),
    current: () => (location.pathname.match(/\/t\/([^/]+)/) ?? [])[1] ?? null,
    open: (k) => K.press(K.qa(S.row).find((r) => key(r) === k)),
    home: () => location.pathname.includes("/t/") && location.assign("/messages/"),
    lines() {
      const pane = K.q(S.pane);
      if (!pane) return [];
      return K.qa(S.msg).slice(-40).map((m) => K.line(m, K.onRight(m, pane), K.words(m), S.voice)).filter((l) => l.words || l.media);
    },
    mediaStart: (ref) => K.mediaStart(ref, S.voice),
    mediaTake: (ref) => K.mediaTake(ref),
    send: (words) => K.type(K.q(S.box), words),
    submit: (press) => K.submit(K.q(S.box), K.q(S.send), press),
  };
})();
