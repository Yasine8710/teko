// Screen reader names (#86): a control in a settings row is named by the row's label and
// described by its help text, unless it already has a name. Runs again when rows are redrawn.
let n = 0;
const idOf = (el) => el.id || (el.id = `a11y-${++n}`);

function nameRow(row) {
  const label = row.querySelector(":scope > div > .label, :scope > div > label.label");
  const help = row.querySelector(":scope > div > .help");
  if (!label) return;
  for (const c of row.querySelectorAll(".ctl input, .ctl select, .ctl textarea, .ctl button.keycap")) {
    const own = c.getAttribute("aria-label") || c.getAttribute("aria-labelledby") ||
      (c.id && document.querySelector(`label[for="${c.id}"]`));
    if (!own) c.setAttribute("aria-labelledby", idOf(label));
    if (help && !c.getAttribute("aria-describedby")) c.setAttribute("aria-describedby", idOf(help));
  }
}

export function nameControls(root = document) {
  for (const row of root.querySelectorAll(".row")) nameRow(row);
}

/** Keeps names right while the page redraws rows (actions editor, memory list...). */
export function watchNames(root = document.body) {
  nameControls(root);
  let queued = false;
  new MutationObserver(() => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      nameControls(root);
    });
  }).observe(root, { childList: true, subtree: true });
}
