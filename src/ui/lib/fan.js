// Choices around Kumo that stay on screen: with Kumo docked in a corner or at an edge, part of
// any circle around it is off screen. `room` is the space from Kumo's centre to each screen edge
// (left, right, up, down), in CSS pixels. Used by the choice menu and the Kumo drop ring.

/** Is point `p` (from Kumo's centre) at least `m` pixels inside the screen? */
export const fits = (room, p, m) =>
  p.x >= -(room.left - m) && p.x <= room.right - m && p.y >= -(room.up - m) && p.y <= room.down - m;

/** The longest run of on-screen directions at radius `r` (screen angles, going round past the
 *  start): {from, span, full}, or null when no direction is open. */
export function openRun(room, r, m) {
  const N = 180;
  const step = (2 * Math.PI) / N;
  const angle = (i) => -Math.PI / 2 + i * step;
  const open = Array.from({ length: N }, (_, i) => fits(room, { x: Math.cos(angle(i)) * r, y: Math.sin(angle(i)) * r }, m));
  if (open.every(Boolean)) return { from: -Math.PI / 2, span: 2 * Math.PI, full: true };
  let best = [0, 0];
  let start = -1;
  for (let i = 0; i < 2 * N; i++) {
    if (!open[i % N]) { start = -1; continue; }
    if (start < 0) start = i;
    const len = Math.min(i - start + 1, N);
    if (len > best[1]) best = [start, len];
  }
  return best[1] ? { from: angle(best[0]), span: (best[1] - 1) * step, full: false } : null;
}
