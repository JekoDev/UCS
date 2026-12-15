import { contextControls } from "./chat-project.js";
import { chatFiles } from "./chat-files.js";
import { setLabel, translate as t } from "./i18n.js";

const ports = { lmstudio:1234, ollama:11434, llamacpp:8080, compatible:8080 };
const key = import.meta.env?.UC_PREVIEW_FIXTURE ? "ucs.chat.test." + import.meta.env.UC_PREVIEW_FIXTURE : "ucs.chat.v1";
const modes = {
  edit: 'Return only a JSON object with one field "replacement" containing a nonempty string of Unified Code to replace the exact selection. Preserve indentation. No Markdown, paths or additional fields.',
  ask: "", explain:"Explain this code.", plan:"Propose an implementation plan.",
  review:"Review this code for correctness.", debug:"Help diagnose this problem.",
  test:"Suggest tests for this code.", refactor:"Suggest a refactoring.",
  architecture:"Discuss the software architecture.",
};

export function localProfile(value) {
  const {provider,port,model} = value || {};
  if (!Object.hasOwn(ports,provider) || typeof provider !== "string" ||
      !Number.isInteger(port) || port < 1024 || port > 65535 ||
      typeof model !== "string" || !model.trim() || new TextEncoder().encode(model).length > 256 ||
      /[\x00-\x1f\x7f]/.test(model)) return null;
  return { provider,port,model:model.trim() };
}

export function prepareMessages({ mode, question, selection, turns, history, files = [], project = null }) {
  if (!Object.hasOwn(modes,mode) || !question.trim()) throw Error(t("Enter a question."));
  if ((mode === "edit" || selection !== null) && !selection?.trim()) throw Error(t("Select UC text first."));
  const content = [modes[mode],question.trim(),
    project ? "UC project (JSON):\n" + JSON.stringify(project) : "",
    files.length ? "UC files (JSON):\n" + JSON.stringify(files) : "",
    selection !== null ? "UC:\n" + selection : ""].filter(Boolean).join("\n\n");
  const messages = history ? turns.slice(-8).flatMap(turn => [
    {role:"user", content:turn.content}, {role:"assistant", content:turn.answer},
  ]) : [];
  return [...messages,{role:"user",content}];
}

export function localChat(invoke, selection, checkEdit, workspace) {
  const metadata = contextControls(workspace,invoke);
  const attachments = chatFiles(workspace, relativePath => invoke("read_source",{relativePath}));
  const el = id => document.getElementById(id);
  const settings = el("local-model");
  const confirm = el("chat-confirm");
  const provider = el("local-provider"), port = el("local-port"), model = el("local-name");
  const input = el("chat-input"), context = el("chat-selection"), previous = el("chat-history");
  const log = el("chat-log");
  let profile = null;
  try { profile = localProfile(JSON.parse(localStorage.getItem(key))); } catch { /* Off by default. */ }
  let turns = [], pending = null, version = 0, busy = false;

  function status(text) { setLabel(el("chat-status"),text); }
  function controls() {
    attachments.disable(busy);
    metadata.disable(busy);
    if (profile) el("chat-model").textContent = profile.model + " · 127.0.0.1:" + profile.port;
    else setLabel(el("chat-model"),"Local chat is off");
    el("chat-review").disabled = busy || !profile;
    el("chat-stop").disabled = !busy;
    el("chat-history").disabled = busy || !turns.length;
    for (const field of [input,context,el("chat-mode"),el("chat-settings"),el("setup-model")]) field.disabled = busy;
  }
  function stop() {
    const sending = pending && !confirm.open;
    version++;
    if (pending) void invoke("stop_chat",{ticket:pending.ticket}).catch(() => status("Could not confirm cancellation."));
    pending = null;
    busy = false;
    if (confirm.open) confirm.close();
    el("chat-body").textContent = "";
    controls();
    status(sending ? "Stopped. The server may continue processing." : "");
  }
  function clear() {
    stop();
    turns = [];
    metadata.clear();
    attachments.clear();
    context.checked = previous.checked = false;
    input.value = "";
    log.replaceChildren();
    controls();
    status("");
  }
  function configure(reset) {
    const off = provider.value === "off";
    port.disabled = model.disabled = off;
    if (reset) {
      port.value = ports[provider.value] || "";
      model.value = "";
    }
  }
  function openSettings() {
    if (busy) return;
    provider.value = profile?.provider || "off";
    port.value = profile?.port || "";
    model.value = profile?.model || "";
    el("local-error").textContent = "";
    configure(false);
    settings.showModal();
  }
  provider.onchange = () => configure(true);
  el("local-cancel").onclick = () => settings.close();
  settings.querySelector("form").onsubmit = event => {
    event.preventDefault();
    const next = localProfile({provider:provider.value,port:port.valueAsNumber,model:model.value});
    if (provider.value !== "off" && !next) return setLabel(el("local-error"),"Check the model and local port.");
    try {
      if (next) localStorage.setItem(key,JSON.stringify(next));
      else localStorage.removeItem(key);
    } catch { return setLabel(el("local-error"),"Could not save model settings."); }
    if (JSON.stringify(profile) !== JSON.stringify(next)) {
      profile = next;
      clear();
    }
    settings.close();
  };
  el("setup-model").onclick = el("chat-settings").onclick = openSettings;
  el("chat-clear").onclick = clear;
  el("chat-stop").onclick = stop;
  el("chat-cancel").onclick = stop;
  confirm.oncancel = event => { event.preventDefault(); stop(); };
  el("chat-review").onclick = async () => {
    if (busy || !profile) return;
    const token = ++version;
    busy = true;
    controls();
    try {
      const mode = el("chat-mode").value;
      const selected = context.checked ? selection() : null;
      const edit = mode === "edit" ? selected?.snapshot() : null;
      const project = await metadata.build();
      if (token !== version) return;
      const messages = prepareMessages({mode, project, question:input.value,
        selection:selected?.text ?? null, turns, files:attachments.selected(), history:previous.checked});
      const review = await invoke("review_chat",{...profile,messages});
      if (token !== version) {
        await invoke("stop_chat",{ticket:review.ticket});
        return;
      }
      pending = {ticket:review.ticket, edit, content:messages.at(-1).content};
      el("chat-endpoint").textContent = review.endpoint;
      el("chat-body").textContent = review.body;
      confirm.showModal();
      status("Awaiting approval");
    } catch (error) {
      if (token !== version) return;
      stop();
      status(String(error?.message || error));
    }
  };
  el("chat-send").onclick = async () => {
    if (!pending || !confirm.open) return;
    const token = version;
    const { ticket,content,edit } = pending;
    confirm.close();
    el("chat-body").textContent = "";
    status("Waiting for the local server…");
    metadata.clear();
    metadata.disable(true);
    attachments.clear();
    context.checked = previous.checked = false;
    try {
      const reply = await invoke("send_chat",{ticket});
      if (version !== token) return;
      turns.push({content,answer:reply.text});
      turns = turns.slice(-8);
      const item = document.createElement("details");
      const title = document.createElement("summary");
      title.textContent = input.value.trim().slice(0,100);
      const sent = document.createElement("pre");
      sent.textContent = content;
      const answer = document.createElement("pre");
      answer.textContent = reply.text;
      const counts = document.createElement("small");
      if (reply.input != null || reply.output != null)
        counts.textContent = t("Tokens in / out") + " " + (reply.input ?? "–") + " / " + (reply.output ?? "–");
      item.append(title,sent,answer,counts);
      if (edit) {
        const review = document.createElement("button");
        review.className = "button button-secondary chat-edit-review";
        setLabel(review,"Check and compare edit…");
        const result = document.createElement("p");
        result.setAttribute("role","status");
        review.onclick = async () => {
          if (busy || !item.isConnected) return;
          const revision = ++version;
          busy = true;
          controls();
          review.disabled = true;
          el("chat-stop").disabled = true;
          setLabel(result,"Checking all project targets…");
          try {
            const applied = await checkEdit(edit,reply.text,() => version === revision && item.isConnected);
            if (version !== revision) return;
            if (applied) {
              review.remove();
              setLabel(result,"Applied in the editor. Undo with Ctrl/Cmd+Z.");
            } else setLabel(result,"Edit cancelled.");
          } catch (error) {
            if (version === revision) result.textContent = t(String(error?.message || error));
          } finally {
            if (version === revision) {
              busy = false;
              review.disabled = false;
              controls();
            }
          }
        };
        item.append(review,result);
      }
      if (log.lastChild) log.lastChild.open = false;
      log.append(item);
      item.open = true;
      if (log.children.length > 8) log.firstChild.remove();
      input.value = "";
      status("Reply received");
      title.scrollIntoView({block:"nearest"});
    } catch (error) {
      if (token === version) status(String(error));
    } finally {
      if (token === version) { pending = null; busy = false; controls(); }
    }
  };
  controls();
  return { clear,openSettings };
}
