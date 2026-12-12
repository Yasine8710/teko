// Kumo life: eyes follow the cursor, random blinks, mood swaps. Parts come from Kumo.astro data attributes.
const LOOK = 2.2; // svg units, about the app's LOOK_MAX feel

type MoodData = Record<string, [string, string]>;

export function setMood(svg: SVGSVGElement, mood: string) {
  const data: MoodData = JSON.parse(svg.dataset.moods || "{}");
  const m = data[mood];
  if (!m || svg.dataset.mood === mood) return;
  svg.dataset.mood = mood;
  svg.querySelector(".k-eyes")!.innerHTML = m[0];
  svg.querySelector(".k-extra")!.innerHTML = m[1];
}

function blink(svg: SVGSVGElement) {
  const mood = svg.dataset.mood || "idle";
  if (!["idle", "listening", "thinking"].includes(mood)) return; // closed-eye moods do not blink
  const eyes = svg.querySelector(".k-eyes")!;
  const open = eyes.innerHTML;
  eyes.innerHTML = svg.dataset.blink || open;
  setTimeout(() => { if (svg.dataset.mood === mood) eyes.innerHTML = open; }, 140);
}

export function initKumo(reduced: boolean) {
  const all = [...document.querySelectorAll<SVGSVGElement>("svg[data-kumo]")];
  if (!all.length) return;
  const schedule = (svg: SVGSVGElement) => setTimeout(() => { if (!document.hidden) blink(svg); schedule(svg); }, 3000 + Math.random() * 3000);
  if (reduced) { all.forEach((s) => setTimeout(() => blink(s), 1200)); return; } // one blink, then still
  all.forEach(schedule);
  let raf = 0, px = 0, py = 0;
  addEventListener("pointermove", (e) => {
    px = e.clientX; py = e.clientY;
    if (raf) return;
    raf = requestAnimationFrame(() => {
      raf = 0;
      for (const svg of all) {
        const r = svg.getBoundingClientRect();
        if (r.bottom < 0 || r.top > innerHeight) continue;
        const dx = px - (r.left + r.width / 2), dy = py - (r.top + r.height * 0.6);
        const d = Math.hypot(dx, dy) || 1, k = Math.min(1, d / 260) * LOOK;
        (svg.querySelector(".k-eyes") as SVGGElement).style.transform = `translate(${((dx / d) * k).toFixed(2)}px, ${((dy / d) * k).toFixed(2)}px)`;
      }
    });
  }, { passive: true });
}
