// Guide step text that writes itself in (setting guide_text; the owner picked four, Glow stream is
// the default). Every kind finishes in `ms` (teko_core::guide::type_ms), so Rust knows when the
// text is written and can wait its 3 s before going on. Returns a function that stops it.
//   stream:     letters stream in; the newest glow and cool down to normal
//   typewriter: letter by letter with a blinking caret, a short pause after punctuation
//   words:      each word rises out of a soft blur
//   decode:     letters flicker through random characters, then lock in, left to right

const REDUCED = matchMedia("(prefers-reduced-motion: reduce)").matches;
const GLYPHS = "abcdefghkmnprstuvxz#%&*+=<>/0123456789";
export const KINDS = ["stream", "typewriter", "words", "decode"];

export function typeOut(el, text, kind = "stream", ms = 1200) {
  el.textContent = "";
  el.dataset.text = KINDS.includes(kind) ? kind : "stream";
  if (REDUCED || !text) {
    el.textContent = text;
    return () => {};
  }
  let stop = false;
  let raf = 0;
  const t0 = performance.now();
  const chars = [...text];
  const span = (cls, s) => {
    const n = document.createElement("span");
    n.className = cls;
    n.textContent = s;
    return n;
  };
  const tick = (f) => {
    const step = (now) => {
      if (stop) return;
      if (f(Math.min(1, (now - t0) / ms), now)) raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
  };
  if (el.dataset.text === "words") {
    const words = text.split(" ").map((w) => span("tw", w));
    words.forEach((w, i) => el.append(w, i < words.length - 1 ? " " : ""));
    tick((k) => {
      const shown = Math.ceil(k * words.length);
      words.forEach((w, i) => i < shown && w.classList.add("in"));
      return k < 1;
    });
  } else if (el.dataset.text === "decode") {
    const spans = chars.map((c) => span("td", c === " " ? " " : ""));
    el.append(...spans);
    const each = ms / Math.max(1, chars.length);
    tick((k, now) => {
      const t = now - t0;
      spans.forEach((s, i) => {
        if (chars[i] === " ") return;
        const start = i * each * 0.75;
        if (t < start) return;
        const locked = t >= start + Math.min(150, ms * 0.25) || k >= 1;
        s.classList.toggle("scramble", !locked);
        s.textContent = locked ? chars[i] : GLYPHS[(Math.random() * GLYPHS.length) | 0];
      });
      return k < 1;
    });
  } else if (el.dataset.text === "typewriter") {
    const out = span("", "");
    el.append(out, span("caret", ""));
    // punctuation counts as five letters, so the pause is part of `ms`
    const weight = chars.map((c) => (/[.,:;!?]/.test(c) ? 5 : 1));
    const total = weight.reduce((a, b) => a + b, 0);
    tick((k) => {
      let budget = k * total;
      let n = 0;
      while (n < chars.length && budget >= weight[n]) budget -= weight[n++];
      out.textContent = chars.slice(0, n).join("");
      return k < 1;
    });
  } else {
    const spans = chars.map((c) => span("ts", c));
    el.append(...spans);
    tick((k) => {
      const shown = Math.ceil(k * spans.length);
      for (let i = 0; i < shown; i++) if (!spans[i].classList.contains("hot")) spans[i].classList.add("hot");
      return k < 1;
    });
  }
  return () => {
    stop = true;
    cancelAnimationFrame(raf);
  };
}
