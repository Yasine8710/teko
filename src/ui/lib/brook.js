// Brook: a badge (Pebble in a progress ring) and a small card with the downloads. Rust runs the
// downloads and pushes their state; this page draws it and sends the clicks back.
import { init, t, apply } from "../i18n.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const CARD_W = 290;
const BADGE_W = 100;
const BADGE_H = 110;
const RING = 2 * Math.PI * 38;
const ICON = {
  pause: "M8 5v14M16 5v14",
  play: "M7 5l12 7-12 7z",
  x: "M6 6l12 12M18 6L6 18",
  folder: "M4 7h6l2 2h8v9H4z",
};
const svg = (d) => `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${d}"/></svg>`;

let jobs = [];
let open = false;
let mood = "idle";
let moodTimer = 0;
const seenDone = new Set();

function bytes(n) {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(n / 1e3))} KB`;
}
const rate = (n) => `${bytes(n)}/s`;

function eta(j) {
  if (!j.speed || !j.total) return "";
  const s = Math.max(1, Math.round((j.total - j.done) / j.speed));
  return s >= 90 ? `${Math.round(s / 60)} min` : `${s} s`;
}

function setMood(m, hold = 0) {
  if (m === mood && !hold) return;
  mood = m;
  $("badge").dataset.mood = m;
  $("peb").src = `pebble/${m}.svg`;
  clearTimeout(moodTimer);
  if (hold) moodTimer = setTimeout(() => setMood(calm()), hold);
}

/** The mood that fits what is going on when nothing is being celebrated. */
function calm() {
  return jobs.some((j) => j.state === "run") ? "thinking" : "idle";
}

function button(cls, icon, label, fn) {
  const b = document.createElement("button");
  b.type = "button";
  b.className = cls;
  b.innerHTML = svg(icon);
  b.title = label;
  b.setAttribute("aria-label", label);
  b.addEventListener("click", (e) => {
    e.stopPropagation();
    fn();
  });
  return b;
}

function textButton(label, fn) {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "txt";
  b.textContent = label;
  b.addEventListener("click", fn);
  return b;
}

function line(j) {
  switch (j.state) {
    case "offer": return t("brook.offer");
    case "done": {
      const sum = j.checked === "ok" ? ` · ${t("brook.checked")}` : j.checked === "bad" ? ` · ${t("brook.bad_sum")}` : "";
      return `${bytes(j.total)} · ${t("brook.done")}${sum}`;
    }
    case "queued": return t("brook.queued", { t: new Date(j.starts * 1000).toLocaleTimeString(document.documentElement.lang, { hour: "2-digit", minute: "2-digit" }) });
    case "paused": return `${bytes(j.done)} / ${bytes(j.total)} · ${t("brook.paused")}`;
    case "failed": return j.error || t("brook.failed");
    default: {
      if (j.note) return j.note;
      const parts = [`${bytes(j.done)} / ${bytes(j.total)}`];
      if (j.conns > 1) parts.push(t("brook.parts", { n: j.conns }));
      const e = eta(j);
      if (e) parts.push(t("brook.left", { t: e }));
      return parts.join(" · ");
    }
  }
}

function row(j) {
  const r = document.createElement("div");
  r.className = `row ${j.state}`;
  r.dataset.id = j.id;
  const status = j.state === "run" ? rate(j.speed) : "";
  r.innerHTML = `<div class="l1"><b></b><span class="st"></span></div><div class="bit"><i></i></div><div class="l2"><span class="t"></span><span class="bt"></span></div>`;
  r.querySelector("b").textContent = j.name;
  r.querySelector(".st").textContent = status;
  r.querySelector("i").style.width = `${j.percent}%`;
  r.querySelector(".t").textContent = line(j);
  const bt = r.querySelector(".bt");
  const id = j.id;
  if (j.state === "offer") {
    bt.append(textButton(t("brook.yes"), () => invoke("brook_accept", { id })), textButton(t("brook.later"), () => invoke("brook_later", { id })), button("ico", ICON.x, t("brook.no"), () => invoke("brook_cancel", { id })));
  } else if (j.state === "queued") {
    bt.append(button("ico", ICON.play, t("brook.now"), () => invoke("brook_accept", { id })), button("ico", ICON.x, t("brook.cancel"), () => invoke("brook_cancel", { id })));
  } else if (j.state === "run") {
    bt.append(button("ico", ICON.pause, t("brook.pause"), () => invoke("brook_pause", { id })), button("ico", ICON.x, t("brook.cancel"), () => invoke("brook_cancel", { id })));
  } else if (j.state === "paused" || j.state === "failed") {
    bt.append(button("ico", ICON.play, t("brook.resume"), () => invoke("brook_resume", { id })), button("ico", ICON.x, t("brook.cancel"), () => invoke("brook_cancel", { id })));
  } else {
    bt.append(button("ico", ICON.folder, t("brook.show"), () => invoke("brook_reveal", { id })), button("ico", ICON.x, t("brook.clear"), () => invoke("brook_cancel", { id })));
  }
  return r;
}

function drawBadge() {
  const running = jobs.filter((j) => j.state === "run");
  const badge = $("badge");
  const failed = jobs.some((j) => j.state === "failed");
  const offers = jobs.filter((j) => j.state === "offer").length;
  const finished = jobs.length > 0 && jobs.every((j) => j.state === "done");
  badge.classList.toggle("done", finished);
  badge.classList.toggle("failed", failed && !running.length);
  badge.classList.toggle("offer", offers > 0 && !running.length);
  const known = running.filter((j) => j.total > 0);
  const pct = finished ? 100 : known.length ? known.reduce((a, j) => a + j.percent, 0) / known.length : 0;
  $("arc").style.strokeDasharray = `${(pct / 100) * RING} ${RING}`;
  let tag = "Brook";
  if (running.length) tag = rate(running.reduce((a, j) => a + j.speed, 0));
  else if (offers) tag = t("brook.tag_offer");
  else if (failed) tag = t("brook.tag_failed");
  else if (finished) tag = t("brook.done");
  else if (jobs.length) tag = t("brook.paused");
  $("tag").textContent = tag;
}

/** Rows are updated in place so a button under the cursor never moves between mousedown and click. */
function drawRows() {
  const box = $("rows");
  const sig = jobs.map((j) => `${j.id}:${j.state}`).join();
  if (box.dataset.sig !== sig) {
    box.dataset.sig = sig;
    box.replaceChildren(...jobs.map(row));
    return true;
  }
  for (const j of jobs) {
    const r = box.querySelector(`[data-id="${j.id}"]`);
    if (!r) continue;
    r.querySelector("b").textContent = j.name;
    r.querySelector(".st").textContent = j.state === "run" ? rate(j.speed) : "";
    r.querySelector("i").style.width = `${j.percent}%`;
    r.querySelector(".t").textContent = line(j);
  }
  return false;
}

function celebrate() {
  for (const j of jobs) {
    if (j.state === "done" && !seenDone.has(j.id)) {
      seenDone.add(j.id);
      setMood("happy", 2400);
    } else if (j.state === "failed" && !seenDone.has(`f${j.id}`)) {
      seenDone.add(`f${j.id}`);
      setMood("oops", 2400);
    }
  }
  if (!moodTimer || mood === "idle" || mood === "thinking") setMood(calm());
}

function side() {
  const right = window.screenX + window.innerWidth / 2 > screen.availWidth / 2;
  $("root").classList.toggle("right", right);
}

function fit() {
  side();
  const h = open ? $("card").offsetHeight + 10 + BADGE_H : BADGE_H;
  invoke("brook_resize", { w: open ? CARD_W : BADGE_W, h: Math.ceil(h), open }).catch(() => {});
}

function render() {
  drawBadge();
  const rebuilt = drawRows();
  celebrate();
  if (open && rebuilt) requestAnimationFrame(fit);
}

async function openCard() {
  if (open) return;
  open = true;
  $("badge").setAttribute("aria-expanded", "true");
  const card = $("card");
  card.hidden = false;
  card.classList.remove("out");
  card.style.width = `${CARD_W}px`;
  await invoke("brook_resize", { w: CARD_W, h: Math.ceil(card.offsetHeight + 10 + BADGE_H), open: true }).catch(() => {});
  card.style.width = "";
  side();
  setTimeout(() => $("url").focus(), 60);
}

function closeCard() {
  if (!open) return;
  open = false;
  $("badge").setAttribute("aria-expanded", "false");
  const card = $("card");
  card.classList.add("out");
  setTimeout(() => {
    card.hidden = true;
    $("err").textContent = "";
    // Opened by the shortcut with nothing to show: the badge has no reason to stay.
    if (jobs.length === 0) invoke("brook_close").catch(() => {});
    else fit();
  }, 170);
}

$("badge").addEventListener("click", () => (open ? closeCard() : openCard()));
window.addEventListener("blur", () => closeCard());
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") closeCard();
});

$("add").addEventListener("submit", async (e) => {
  e.preventDefault();
  const url = $("url").value.trim();
  if (!url) return;
  $("err").textContent = "";
  try {
    await invoke("brook_add", { url });
    $("url").value = "";
  } catch (err) {
    $("err").textContent = String(err);
  }
  requestAnimationFrame(fit);
});

function accept(list) {
  jobs = list;
  render();
}

(async () => {
  const s = await invoke("get_settings").catch(() => ({}));
  await init(s.ui_lang || "en");
  apply();
  await listen("brook://state", (e) => accept(e.payload));
  await listen("brook://open", () => openCard());
  await listen("brook://close", () => closeCard());
  accept(await invoke("brook_state").catch(() => []));
  side();
  if (await invoke("brook_take_open").catch(() => false)) openCard();
})();
