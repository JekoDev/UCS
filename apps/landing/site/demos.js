const player = document.querySelector("video");
const choices = document.querySelectorAll(".choices a");
for (const item of choices) item.addEventListener("click", event => {
  if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
  event.preventDefault();
  for (const other of choices) other.removeAttribute("aria-current");
  item.setAttribute("aria-current", "true");
  player.setAttribute("aria-label",item.querySelector("strong").textContent);
  player.poster = item.dataset.poster;
  player.src = item.href;
  player.play().catch(() => { player.controls = true; });
  if (matchMedia("(max-width:800px)").matches) player.scrollIntoView({block:"nearest"});
});
