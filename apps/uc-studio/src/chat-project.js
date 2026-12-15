import { translate as t } from "./i18n.js";

function changed() {
  return Error(t("Project or target changed. Review the request again."));
}

export async function projectContext({ choices, workspace, graph }) {
  const { settings, functions, models, routes, buffers } = choices;
  const semantic = functions || models || routes;
  if (!settings && !semantic) return null;
  const start = workspace();
  if (!start) throw Error(t("Open a UC project first."));
  const { project, target } = start;
  const result = { target };
  if (settings) {
    result.settings = {
      targets:project.targets?.length ? [...project.targets] : [project.target],
      framework:project.framework ?? null, split:project.split,
    };
  }
  if (!semantic) return result;
  const overrides = buffers ? start.dirty() : {};
  const data = await graph({target, overrides});
  const now = workspace();
  if (now?.project !== project || now.target !== target) throw changed();
  if (buffers) {
    const latest = now.dirty();
    if (Object.keys(overrides).length !== Object.keys(latest).length ||
        Object.keys(overrides).some(path => overrides[path] !== latest[path])) throw changed();
  }
  result.origin = Object.keys(overrides).length ? "disk + unsaved UC" : "disk";
  // Keep the projection explicit. Graph objects also contain hashes, source
  // locations and other metadata that were not approved for sharing.
  const paths = new Set(project.sources);
  const actual = Object.keys(data.hashes);
  if (actual.length !== paths.size || actual.some(path => !paths.has(path))) throw changed();
  function source(path) {
    if (!paths.has(path) || /^(?:[A-Za-z]:|[\\/])|(?:^|[\\/])\.\.(?:[\\/]|$)/.test(path)) throw changed();
    return path;
  }
  const field = ({name,type}) => ({name,type});
  const fnName = index => data.functions[index].name;
  if (functions) {
    result.sources = [...paths].map(source);
    result.imports = data.imports.map(([from,to]) => [source(from),source(to)]);
    result.functions = data.functions.map(({path,name},index) => ({
      path:source(path), name, calls:data.calls[index].map(fnName),
    }));
  }
  if (models) result.models = data.models.map(({name,fields}) => ({name,fields:fields.map(field)}));
  if (routes) result.routes = data.routes.map(route => ({
    method:route.method, path:route.path, handler:fnName(route.handler),
    parameters:route.parameters.map(field), result:route.result,
    usesDatabase:route.usesDatabase, writesDatabase:route.writesDatabase,
  }));
  if (new TextEncoder().encode(JSON.stringify(result)).length > 65536)
    throw Error(t("Project context exceeds 64 KiB. Choose fewer sections."));
  return result;
}

export function contextControls(workspace, invoke) {
  const panel = document.getElementById("chat-project");
  const fields = [...panel.querySelectorAll("input")];
  const choices = () => Object.fromEntries(fields.map(field => [field.value,field.checked]));
  const buffers = fields.find(field => field.value === "buffers");
  function disable(busy) {
    const {functions,models,routes} = choices();
    const semantic = functions || models || routes;
    if (!semantic) buffers.checked = false;
    for (const field of fields) field.disabled = busy || (field === buffers && !semantic);
    const count = fields.filter(field => field.checked).length;
    panel.querySelector("output").textContent = count ? " (" + count + ")" : "";
  }
  panel.onchange = () => disable(false);
  return {
    disable,
    clear() {
      for (const field of fields) field.checked = false;
      panel.open = false;
      disable(false);
    },
    build:() => projectContext({choices:choices(), workspace,
      graph:args => invoke("source_graph",args)}),
  };
}
