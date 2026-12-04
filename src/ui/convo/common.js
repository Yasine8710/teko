// Shared by every chat app adapter (conversation takeover). Rust sends this file and one app
// file in front of each call (WebView2 ExecuteScript); together they define window.__teko:
// signedIn(), unread() [{key, name, preview, group?, mentioned?}], chats() [{key, name}] (every listed chat), current() key|null, open(key) bool,
// lines() [{mine, words, media?, ref?}], mediaStart(ref)/mediaTake(ref) (#150), send(words) bool (types only), submit(press) (see K.submit). Selectors live in each app file's S table, so a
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
  /** After send() typed: "sent" once the box is empty again, "wait" while it still holds the
   *  words, "pressed" after pressing the app's send button (it shows up a moment after the
   *  text), or Enter without one. Rust spaces presses out so a message never goes twice. */
  submit(box, btn, press) {
    if (!box) return "gone";
    if (!this.words(box)) return "sent";
    if (!press) return "wait";
    if (btn) this.press(btn);
    else this.enter(box);
    return "pressed";
  },
  enter(box) {
    for (const type of ["keydown", "keypress", "keyup"]) {
      box.dispatchEvent(new KeyboardEvent(type, { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true, cancelable: true }));
    }
  },
  /** An unread() entry with the group marks (#151): only a group carries them. */
  marks(entry, isGroup, mentioned) {
    return isGroup ? { ...entry, group: true, mentioned: !!mentioned } : entry;
  },
  /** How the apps say the person was mentioned or replied to, in a chat list preview. */
  mentionWords: /mentioned you|replied to you|vous a mentionn|vous a r[ée]pondu|te mencion|te respondi|hat dich erw[äa]hnt|hat dir geantwortet|أشار إليك|رد عليك/i,
  /** A voice note or a photo in a message (#150): "voice", "photo" or null. Avatars and emoji
   *  are small: a photo is an image drawn at least 80 px wide. */
  mediaOf(el, voiceSel) {
    if (!el) return null;
    if (el.querySelector("audio") || (voiceSel && el.querySelector(voiceSel))) return "voice";
    return Array.from(el.querySelectorAll("img")).some((i) => i.getBoundingClientRect().width >= 80) ? "photo" : null;
  },
  /** One entry of lines(): a message with a voice note or photo also gets its kind and a ref
   *  for mediaStart (a mark on the element, so it holds while the app keeps the node). */
  line(el, mine, words, voiceSel) {
    const media = this.mediaOf(el, voiceSel);
    if (!media) return { mine, words };
    if (!el.dataset.tekoRef) el.dataset.tekoRef = String((window.__tekoRefs = (window.__tekoRefs ?? 0) + 1));
    return { mine, words, media, ref: el.dataset.tekoRef };
  },
  /** Starts reading the voice note (as 16 kHz mono WAV, at most 3 minutes) or the photo (JPEG,
   *  at most 1024 px) of line `ref`. False when the line is gone. */
  mediaStart(ref, voiceSel) {
    const box = (window.__tekoMedia ??= {});
    if (ref in box) return true;
    const el = document.querySelector(`[data-teko-ref="${CSS.escape(String(ref))}"]`);
    if (!el) return false;
    box[ref] = null;
    const read = this.mediaOf(el, voiceSel) === "voice" ? this.voiceWav(el, voiceSel) : this.photoJpeg(el);
    read.then((v) => (box[ref] = v), (e) => (box[ref] = { err: String(e?.message ?? e) }));
    return true;
  },
  /** { kind, mime, b64 } or { err } once mediaStart is done; null while it works. */
  mediaTake(ref) {
    const box = window.__tekoMedia ?? {};
    const v = box[ref] ?? null;
    if (v) delete box[ref];
    return v;
  },
  async voiceWav(el, voiceSel) {
    let a = el.querySelector("audio[src]");
    if (!a && voiceSel) {
      // The apps load a voice note when it is played: start it, take the file, stop it.
      this.press(el.querySelector(voiceSel));
      for (let i = 0; i < 50 && !(a = el.querySelector("audio[src]")); i++) await new Promise((r) => setTimeout(r, 100));
      a?.pause();
    }
    if (!a) throw new Error("no audio");
    const buf = await (await fetch(a.currentSrc || a.src)).arrayBuffer();
    const decoded = await new OfflineAudioContext(1, 1, 16000).decodeAudioData(buf);
    const n = Math.ceil(Math.min(decoded.duration, 180) * 16000);
    const off = new OfflineAudioContext(1, n, 16000);
    const src = off.createBufferSource();
    src.buffer = decoded;
    src.connect(off.destination);
    src.start();
    const pcm = (await off.startRendering()).getChannelData(0);
    const out = new DataView(new ArrayBuffer(44 + pcm.length * 2));
    const tag = (o, s) => [...s].forEach((c, i) => out.setUint8(o + i, c.charCodeAt(0)));
    tag(0, "RIFF"); out.setUint32(4, 36 + pcm.length * 2, true); tag(8, "WAVE"); tag(12, "fmt ");
    out.setUint32(16, 16, true); out.setUint16(20, 1, true); out.setUint16(22, 1, true);
    out.setUint32(24, 16000, true); out.setUint32(28, 32000, true); out.setUint16(32, 2, true); out.setUint16(34, 16, true);
    tag(36, "data"); out.setUint32(40, pcm.length * 2, true);
    pcm.forEach((x, i) => out.setInt16(44 + i * 2, Math.max(-1, Math.min(1, x)) * 0x7fff, true));
    return { kind: "voice", mime: "audio/wav", b64: this.b64(out.buffer) };
  },
  async photoJpeg(el) {
    const img = Array.from(el.querySelectorAll("img")).sort((a, b) => b.getBoundingClientRect().width - a.getBoundingClientRect().width)[0];
    if (!img) throw new Error("no image");
    const bmp = await createImageBitmap(await (await fetch(img.currentSrc || img.src)).blob());
    const k = Math.min(1, 1024 / Math.max(bmp.width, bmp.height));
    const c = document.createElement("canvas");
    c.width = Math.max(1, Math.round(bmp.width * k));
    c.height = Math.max(1, Math.round(bmp.height * k));
    c.getContext("2d").drawImage(bmp, 0, 0, c.width, c.height);
    const url = c.toDataURL("image/jpeg", 0.82);
    return { kind: "photo", mime: "image/jpeg", b64: url.slice(url.indexOf(",") + 1) };
  },
  b64(buf) {
    const u = new Uint8Array(buf);
    let s = "";
    for (let i = 0; i < u.length; i += 0x8000) s += String.fromCharCode(...u.subarray(i, i + 0x8000));
    return btoa(s);
  },
  /** For apps without a sender mark: a message drawn on the right half is mine. */
  onRight(el, pane) {
    const r = el.getBoundingClientRect(), p = pane.getBoundingClientRect();
    return r.left + r.width / 2 > p.left + p.width / 2;
  },
};
