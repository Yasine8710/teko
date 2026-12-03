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
    msgWords: ".message .translatable-message, .message",
    box: ".input-message-input[contenteditable='true']",
    send: ".btn-send",
  };
  const key = (r) => r.getAttribute("data-peer-id") ?? K.words(K.q(S.name, r));
  window.__teko = {
    signedIn: () => !!K.q(S.list),
    unread: () => K.qa(S.row).filter((r) => K.q(S.unread, r)).map((r) => ({ key: key(r), name: K.words(K.q(S.name, r)), preview: K.words(K.q(S.preview, r)) })),
    current: () => K.q(".chat.active")?.getAttribute("data-peer-id") ?? (K.q(".chatlist-chat.active") ? key(K.q(".chatlist-chat.active")) : null),
    open: (k) => K.press(K.qa(S.row).find((r) => key(r) === k)),
    home: () => { location.hash = ""; return true; },
    lines: () => K.qa(S.msg).slice(-40).map((m) => {
      const w = K.q(S.msgWords, m)?.cloneNode(true);
      w?.querySelectorAll(".time, .reactions").forEach((t) => t.remove());
      return { mine: m.classList.contains("is-out"), words: K.words(w) };
    }).filter((l) => l.words),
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
