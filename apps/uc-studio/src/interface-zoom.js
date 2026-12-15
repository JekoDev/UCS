// Scale the entire webview, so pointer coordinates, scrollbars and dialogs use
// the same coordinate system as CodeMirror.
export const zoomSteps = [80, 90, 100, 110, 125, 150, 175, 200];

export function nextZoom(current, direction) {
  if (!direction) return 100;
  const index = zoomSteps.indexOf(current);
  return zoomSteps[Math.max(0, Math.min(zoomSteps.length - 1, index + direction))];
}

export function zoomQueue(setScale) {
  let applied;
  let pending = Promise.resolve();
  let revision = 0;
  return function request(percent) {
    if (!zoomSteps.includes(percent)) return Promise.reject(Error("Unsupported interface zoom."));
    const mine = ++revision;
    const task = pending.then(async () => {
      if (mine !== revision) return false;
      if (applied !== percent) {
        await setScale(percent / 100);
        applied = percent;
      }
      return mine === revision;
    });
    pending = task.catch(() => {});
    return task;
  };
}

export function setupPanes() {
  const shell = document.querySelector(".app-shell");
  const buttons = [...shell.querySelectorAll("[data-pane]")];
  const compact = matchMedia("(max-width: 979px), (max-height: 579px)");
  function show(pane) {
    shell.dataset.current = pane;
    buttons.forEach(button => button.setAttribute("aria-pressed", String(button.dataset.pane === pane)));
  }
  for (const button of buttons) button.onclick = () => show(button.dataset.pane);
  function resize() {
    shell.classList.toggle("compact", compact.matches);
    const focus = document.activeElement;
    if (compact.matches && focus.closest(".bottom-dock")) show("tools");
    else if (compact.matches && focus.closest(".explorer")) show("files");
    else if (compact.matches && focus.closest(".right-rail")) show("plan");
    else show("editor");
  }
  resize();
  compact.addEventListener("change", resize);
  return show;
}
