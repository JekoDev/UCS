import { bindTemplate, translate as uiText } from "./i18n.js";
import { zoomQueue, zoomSteps, nextZoom } from "./interface-zoom.js";

// Ordered by role. LeafyPaw retains the original per-element shades via CSS fallbacks.
const roles = ["base","panel","raised","hover","selected","border","strong","text","muted","accent","ink","warning","error","blue","purple","teal"];
const palettes = {
  dark:     ["101217","181b22","20242e","292f3e","303d5c","363e4d","60718e","eef2fc","afbcd2","9fbfff","101729","ffd184","ff999c","8edcff","d4b8ff","83dfce"],
  light:    ["f3f5f8","ffffff","f1f4f8","e4ebf3","d4e5f8","c3cfda","71869b","152235","394e63","104c94","ffffff","794000","9b1d33","074877","602786","00544b"],
  contrast: ["000000","000000","080808","192029","1d2c43","bfcad2","ffffff","ffffff","f1f1f1","ffef54","000000","ffd195","ffaaaa","83eaff","edbaff","83ffda"],
};
export const defaults = { theme: "leafypaw", font: "", size: 13, zoom: 100, base: "dark", accent: "#9fbfff", keyword: "#d4b8ff" };
const key = "ucs.appearance.v1";
const hex = value => typeof value === "string" && /^#[a-f0-9]{6}$/i.test(value);

function luminance(color) {
  return color.slice(1).match(/../g).reduce((sum, channel, index) => {
    const n = parseInt(channel, 16) / 255;
    return sum + [0.2126, 0.7152, 0.0722][index] * (n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4);
  }, 0);
}

export function readable(color, background) {
  const a = luminance(color), b = luminance(background);
  return (Math.max(a,b) + 0.05) / (Math.min(a,b) + 0.05) >= 4.5;
}

export function appearance(value) {
  const { theme, font, size, zoom = 100, base, accent, keyword } = value || {};
  if (!zoomSteps.includes(zoom)) throw Error("Unsupported interface zoom.");
  if (!["leafypaw","dark","light","contrast","custom"].includes(theme) ||
      !["dark","light"].includes(base) || !hex(accent) || !hex(keyword) ||
      !Number.isInteger(size) || size < 10 || size > 32 ||
      typeof font !== "string" || !/^[\p{L}\p{M}\p{N} ._-]{0,64}$/u.test(font)) {
    throw Error("Use a local font name and a whole size from 10 to 32 px.");
  }
  if (theme === "custom" && [accent,keyword].some(c =>
    [...palettes[base].slice(0,5), palettes[base][10]].some(bg => !readable(c, "#" + bg)))) {
    throw Error("Increase contrast for the accent or keyword colour, or switch the base.");
  }
  return { theme, font:font.trim(), size, zoom, base, accent, keyword };
}

export function themeTokens(settings) {
  const { theme, base, font, size, accent, keyword } = appearance(settings);
  const preset = theme === "custom" ? base : theme;
  const tokens = { "--editor-size": size + "px" };
  if (font) tokens["--editor-font"] = '"' + font + '", Consolas, monospace';
  if (palettes[preset]) {
    roles.forEach((role,i) => { tokens["--ui-" + role] = "#" + palettes[preset][i]; });
    if (theme === "custom") {
      tokens["--ui-accent"] = accent;
      tokens["--ui-purple"] = keyword;
    }
  }
  return tokens;
}

export function zoomSize(size, key) {
  if (key === "0") return defaults.size;
  if (key === "+" || key === "=") return Math.min(32, size + 1);
  if (key === "-") return Math.max(10, size - 1);
}

export function setupAppearance(setScale, notify) {
  const scale = zoomQueue(setScale);
  let saved = defaults;
  try { saved = appearance(JSON.parse(localStorage.getItem(key))); } catch { /* Missing or invalid profile */ }
  const root = document.documentElement;
  function apply(settings) {
    const tokens = themeTokens(settings);
    for (const prop of ["--editor-font","--editor-size", ...roles.map(role => "--ui-" + role)]) {
      root.style.setProperty(prop, tokens[prop] ?? "");
    }
    root.dataset.theme = settings.theme === "custom" ? settings.base : settings.theme;
    window.dispatchEvent(new Event("ucs-appearance"));
  }
  apply(saved);
  const failed = () => notify("Could not change interface zoom. Try resetting it to 100%.");
  scale(saved.zoom).catch(failed);
  let desired = saved.zoom;
  async function zoom(direction) {
    const target = nextZoom(desired, direction);
    desired = target;
    try {
      if (!await scale(target)) return;
    } catch {
      if (desired === target) desired = saved.zoom;
      failed();
      return;
    }
    saved = { ...saved, zoom:target };
    try { localStorage.setItem(key,JSON.stringify(saved)); }
    catch { notify("Interface zoom changed for this session only."); }
  }
  window.addEventListener("keydown", event => {
    if (!(event.ctrlKey || event.metaKey) || event.altKey || event.defaultPrevented ||
        document.querySelector("dialog[open]")) return;
    if (!event.target.closest?.(".cm-editor")) {
      if (!["+", "=", "-", "0"].includes(event.key)) return;
      event.preventDefault();
      void zoom(event.key === "0" ? 0 : event.key === "-" ? -1 : 1);
      return;
    }
    const size = zoomSize(saved.size, event.key);
    if (size === undefined) return;
    event.preventDefault();
    saved = { ...saved, size };
    apply(saved);
    try { localStorage.setItem(key,JSON.stringify(saved)); } catch { /* Session only */ }
  });
  function openAppearance() {
    const dialog = document.createElement("dialog");
    dialog.id = "appearance";
    dialog.className = "modal";
    dialog.setAttribute("aria-labelledby","appearance-title");
    dialog.innerHTML = `<form>
      <div class="modal-heading"><h2 id="appearance-title">Appearance</h2></div>
      <label>Theme<select name="theme"><option value="leafypaw">LeafyPaw</option><option value="dark">Dark</option>
        <option value="light">Light</option><option value="contrast">High contrast</option><option value="custom">Custom</option></select></label>
      <div data-custom hidden>
        <label>Base<select name="base"><option value="dark">Dark</option><option value="light">Light</option></select></label>
        <label>Accent<input name="accent" type="color"></label>
        <label>Keywords<input name="keyword" type="color"></label>
        <button type="button" class="button button-quiet" data-palette>Reset colours</button>
      </div>
      <label class="zoom-row">Interface zoom<select name="zoom">${zoomSteps.map(value => `<option value="${value}">${value}%</option>`).join("")}</select></label>
      <div class="font-row"><label>Local editor font<input name="font" placeholder="System monospace" maxlength="64"></label>
        <label>Size (px)<input type="number" min="10" max="32" name="size" required></label></div>
      <pre><b>fn</b> main() {\n  print(<span>"Hello from UC"</span>);\n}</pre>
      <p role="status"></p>
      <div class="modal-actions"><button type="button" class="button button-quiet" data-reset>Defaults</button>
        <button type="button" class="button button-secondary" data-cancel>Cancel</button>
        <button type="submit" class="button button-primary">Apply</button></div>
    </form>`;
    bindTemplate(dialog);
    const form = dialog.querySelector("form");
    const control = name => form.elements.namedItem(name);
    const status = form.querySelector("[role=status]");
    function preview() {
      form.querySelector("[data-custom]").hidden = control("theme").value !== "custom";
      try {
        const value = appearance({ ...Object.fromEntries(new FormData(form)), size:control("size").valueAsNumber, zoom:Number(control("zoom").value) });
        apply(value);
        scale(value.zoom).catch(() => { status.textContent = uiText("Could not preview interface zoom."); });
        status.textContent = uiText("Live preview · Applies to this Studio profile.");
        return value;
      } catch (error) { status.textContent = uiText(error.message); }
    }
    function fill(settings) {
      for (const [k,v] of Object.entries(settings)) control(k).value = v;
      preview();
    }
    function resetPalette() {
      const colors = palettes[control("base").value];
      control("accent").value = "#" + colors[9];
      control("keyword").value = "#" + colors[14];
      preview();
    }
    form.oninput = preview;
    form.querySelector("[data-palette]").onclick = resetPalette;
    control("base").onchange = resetPalette;
    form.querySelector("[data-reset]").onclick = () => fill(defaults);
    form.querySelector("[data-cancel]").onclick = () => dialog.close();
    form.onsubmit = async event => {
      event.preventDefault();
      const value = preview();
      if (!value) return;
      try { if (!await scale(value.zoom) || !dialog.open) return; }
      catch { status.textContent = uiText("Could not apply interface zoom."); return; }
      try { localStorage.setItem(key,JSON.stringify(value)); }
      catch { status.textContent = uiText("Could not save appearance in this profile."); return; }
      saved = value;
      desired = saved.zoom;
      dialog.close();
    };
    dialog.onclose = () => { apply(saved); desired = saved.zoom; scale(saved.zoom).catch(failed); dialog.remove(); };
    document.body.append(dialog);
    fill(saved);
    dialog.showModal();
  }
  return { openAppearance, zoom };
}
