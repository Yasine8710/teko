// Telegram Web (K) adapter.
(() => {
  const K = window.__tekoKit;
  const S = {
    list: ".chatlist",
    row: ".chatlist .chatlist-chat",
    name: ".peer-title",
    unread: ".dialog-subtitle-badge-unread, .badge-unread, .dialog-subtitle-badge:not(.is-muted)",
    preview: ".row-subtitle, .dialog-subtitle",
    head: ".chat-info .peer-title",
    msg: ".bubbles .bubble[data-mid]",
    voice: ".audio-toggle, audio-element", // unverified (#150)
    mention: ".dialog-subtitle-badge-mention, .badge-mention", // unverified (#151)
    msgWords: ".message .translatable-message, .message",
    box: ".input-message-input[contenteditable='true']",
    send: ".btn-send",
  };
  const key = (r) => r.getAttribute("data-peer-id") ?? K.words(K.q(S.name, r));
  window.__teko = {
    signedIn: () => !!K.q(S.list),
    // Groups and channels have negative peer ids (#151).
    unread: () => K.qa(S.row).filter((r) => K.q(S.unread, r)).map((r) => {
      const preview = K.words(K.q(S.preview, r));
      return K.marks({ key: key(r), name: K.words(K.q(S.name, r)), preview }, String(key(r)).startsWith("-"), K.q(S.mention, r) || K.mentionWords.test(preview));
    }),
    chats: () => K.qa(S.row).map((r) => ({ key: key(r), name: K.words(K.q(S.name, r)) })),
    current: () => K.q(".chat.active")?.getAttribute("data-peer-id") ?? (K.q(".chatlist-chat.active") ? key(K.q(".chatlist-chat.active")) : null),
    open: (k) => K.press(K.qa(S.row).find((r) => key(r) === k)),
    home: () => { location.hash = ""; return true; },
    lines: () => K.qa(S.msg).slice(-40).map((m) => {
      const w = K.q(S.msgWords, m)?.cloneNode(true);
      w?.querySelectorAll(".time, .reactions").forEach((t) => t.remove());
      return K.line(m, m.classList.contains("is-out"), K.words(w), S.voice);
    }).filter((l) => l.words || l.media),
    mediaStart: (ref) => K.mediaStart(ref, S.voice),
    mediaTake: (ref) => K.mediaTake(ref),
    send: (words) => K.type(K.q(S.box), words),
    submit: (press) => K.submit(K.q(S.box), K.q(S.send), press),
  };
})();
