import { recoveryContentHash } from "./source-document.js";
import { lspOffset } from "./quick-fix.js";

export function nativeOffset(state, source, origin) {
  if (!origin || source?.kind !== "source" || source.path !== origin.path ||
      recoveryContentHash(source.text) !== origin.hash) return null;
  return lspOffset(state, origin);
}

const tools = {
  python: ["CPython", "Install Python 3 from python.org and add the interpreter directory to PATH."],
  javascript: ["Node.js", "Install a supported Node.js release from nodejs.org and add its bin directory to PATH."],
  rust: ["Rust compiler", "Install stable Rust from rustup.rs and make sure the Cargo bin directory is on PATH."],
};

export function toolRows(inventory, targets, active) {
  return inventory.map(({target, paths, minimum}) => {
    const [name, guide] = tools[target];
    return {
      target, paths, name, guide, minimum: minimum.join("."),
      scope: targets.includes(target) ? (target === active ? "Active target" : "Project target") : "",
    };
  }).sort((a, b) => Number(Boolean(b.scope)) - Number(Boolean(a.scope)) ||
    Number(b.target === active) - Number(a.target === active));
}

export async function versionStatus(invoke, row, path, ticket) {
  if (!row.paths.includes(path)) throw new Error("Select a detected executable.");
  const {version, supported} = await invoke("check_tool_version", {target: row.target, path, ticket});
  return { supported, text: version + (supported ? " · Meets minimum" : " · Below minimum " + row.minimum) };
}

export async function nativeStatus(invoke, row, path, context, ticket) {
  const {targets, sources, root} = context();
  if (!row.paths.includes(path) || !targets.includes(row.target)) throw new Error("Refresh the tool list.");
  const overrides = sources();
  const result = await invoke("validate_generated", {target: row.target, path, overrides, ticket});
  const current = context();
  if (root !== current.root || JSON.stringify(current.sources()) !== JSON.stringify(overrides)) {
    throw new Error("Sources changed during validation. Check again.");
  }
  const check = row.target === "rust" ? "Rust compilation to metadata" : "Syntax check";
  return {
    success: result.success,
    origin: !result.success && result.origin ? { ...result.origin, root, target: row.target } : null,
    text: result.success ? check + " passed · " + result.count + " generated file(s)" : check + " failed\n" + result.detail,
  };
}

export function validationJobs(invoke, context) {
  const active = new Set();
  function start(row, path, versionOnly = false) {
    let stopRequest;
    const target = row.target;
    const ticket = invoke("begin_validation", {target});
    const job = {
      cancel() {
        if (stopRequest) return;
        stopRequest = ticket.then(id => invoke("cancel_validation", {target, ticket: id}))
          .then(() => null, error => new Error("Could not confirm cancellation: " + String(error)));
      },
    };
    active.add(job);
    job.done = (async () => {
      try {
        const id = await ticket;
        if (!stopRequest) {
          const result = versionOnly ? await versionStatus(invoke, row, path, id)
            : await nativeStatus(invoke, row, path, context, id);
          if (!stopRequest) return result;
        }
      } catch (error) {
        if (!stopRequest) throw error;
      }
      const failure = await stopRequest;
      if (failure) throw failure;
      return null;
    })().finally(() => active.delete(job));
    return job;
  }
  function stop() {
    const pending = [...active];
    for (const job of pending) job.cancel();
    return Promise.allSettled(pending.map(job => job.done));
  }
  return {start, version: (row, path) => start(row, path, true), stop};
}

function card(row, jobs, navigate) {
  const section = document.createElement("section");
  const heading = document.createElement("h3");
  heading.textContent = row.name + " " + row.minimum + "+" + (row.scope ? " · " + row.scope : "");
  const status = document.createElement("span");
  status.setAttribute("role", "status");
  const guide = document.createElement("p");
  guide.textContent = row.guide + " Restart Studio after changing PATH.";
  section.append(heading, status);
  if (!row.paths.length) {
    status.textContent = "Not found on PATH";
    status.className = "tool-warning";
  } else {
    const picker = document.createElement("select");
    picker.setAttribute("aria-label", row.name + " executable");
    for (const path of row.paths) picker.append(new Option(path, path));
    const button = document.createElement("button");
    button.className = "button button-secondary";
    button.textContent = "Check version";
    const path = document.createElement("code");
    const validate = document.createElement("button");
    validate.className = "button button-secondary tool-validate";
    validate.textContent = "Validate generated code";
    const report = document.createElement("pre");
    report.setAttribute("role", "status");
    const jump = document.createElement("button");
    jump.className = "button button-secondary tool-validate";
    jump.hidden = true;
    let running;
    validate.onclick = async () => {
      if (running) {
        validate.disabled = true;
        report.textContent = "Stopping validation…";
        running.cancel();
        return;
      }
      picker.disabled = button.disabled = true;
      jump.hidden = true;
      validate.textContent = "Cancel validation";
      report.className = "";
      report.textContent = "Validating current sources…";
      try {
        running = jobs.start(row, picker.value);
        const result = await running.done;
        if (!result) {
          report.textContent = "Validation cancelled.";
          return;
        }
        report.className = result.success ? "tool-ready" : "tool-warning";
        report.textContent = result.text;
        if (result.origin) {
          const { path, line, character } = result.origin;
          jump.textContent = "Open UC statement · " + path + ":" + (line + 1) + ":" + (character + 1);
          jump.onclick = () => navigate(result.origin);
          jump.hidden = false;
        }
      } catch (error) {
        report.className = "tool-warning";
        report.textContent = String(error);
      } finally {
        running = null;
        validate.textContent = "Validate generated code";
        picker.disabled = button.disabled = validate.disabled = false;
      }
    };
    picker.onchange = () => {
      jump.hidden = true;
      report.textContent = "";
      path.textContent = picker.value;
      status.textContent = "Version unchecked";
      status.className = "";
      guide.hidden = true;
    };
    picker.onchange();
    let checking;
    button.onclick = async () => {
      if (checking) {
        button.disabled = true;
        status.textContent = "Stopping check…";
        checking.cancel();
        return;
      }
      picker.disabled = validate.disabled = true;
      button.textContent = "Cancel check";
      status.textContent = "Checking…";
      status.className = "";
      try {
        checking = jobs.version(row, picker.value);
        const result = await checking.done;
        if (!result) {
          status.textContent = "Version check cancelled.";
          return;
        }
        status.textContent = result.text;
        status.className = result.supported ? "tool-ready" : "tool-warning";
        guide.hidden = result.supported;
      } catch (error) {
        status.textContent = String(error);
        status.className = "tool-warning";
        guide.hidden = false;
      } finally {
        checking = null;
        button.textContent = "Check version";
        picker.disabled = button.disabled = validate.disabled = false;
      }
    };
    section.append(row.paths.length > 1 ? picker : path, button);
    if (row.paths.length > 1) section.append(path);
    if (row.scope) section.append(validate, report, jump);
  }
  section.append(guide);
  return section;
}

export function toolchainDialog(dialog, invoke, context, openOrigin) {
  const jobs = validationJobs(invoke, context);
  const list = dialog.querySelector("#tool-list");
  let generation = 0;
  async function scan() {
    void jobs.stop();
    const request = ++generation;
    list.textContent = "Scanning PATH…";
    try {
      const inventory = await invoke("find_toolchains");
      if (request !== generation || !dialog.open) return;
      const {targets, active} = context();
      const navigate = origin => {
        if (request !== generation || !dialog.open) return;
        dialog.close();
        void openOrigin(origin);
      };
      list.replaceChildren(...toolRows(inventory, targets, active).map(row => card(row, jobs, navigate)));
    } catch (error) {
      if (request === generation) list.textContent = String(error);
    }
  }
  dialog.querySelector("#tool-rescan").onclick = scan;
  dialog.querySelector("#tool-close").onclick = () => dialog.close();
  dialog.onclose = () => {
    if (dialog.open) return;
    generation++;
    void jobs.stop();
    list.replaceChildren();
  };
  const open = () => { dialog.showModal(); return scan(); };
  open.stop = () => {
    if (dialog.open) dialog.close();
    return jobs.stop();
  };
  return open;
}
