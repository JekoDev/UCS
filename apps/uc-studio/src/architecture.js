// Bind physical columns to the exact source locations from the same graph.
export function schemaCards(graph) {
  const sources = new Map(graph.models.map(model => [model.name, {
    model, fields:new Map(model.fields.map(field => [field.name,field])),
  }]));
  return (graph.schema?.tables ?? []).map(table => {
    const {model, fields} = sources.get(table.model);
    const origin = table.array ? fields.get(table.array) : model;
    const columns = table.columns.map(col => {
      const field = table.array || col.primary ? origin : fields.get(col.name);
      const flags = [col.storage, col.primary ? "PK"+col.primary : "",
        col.reference ? "FK" : "", col.cascade ? "ON DELETE CASCADE" : "",
        col.check ? "CHECK ("+col.check+")" : ""].filter(Boolean).join(" · ");
      return {name:col.name, type:flags, reference:col.reference,
        source:field === model ? model.name : table.model+"."+field.name, line:field.line, column:field.column};
    });
    return {name:table.name, path:model.path, hash:model.hash, input:true, sql:true,
      source:table.array ? table.model+"."+table.array : table.model,
      line:origin.line, column:origin.column, fields:columns};
  });
}

// Dependency paths are relative to the selected target's output directory.
// Its entry point is always at the root of a function-split layout.
export function graphPage(project, outputs, target, mode, search = "", page = 0, graph) {
  const files = outputs.filter(f => (f.target ?? project.target) === target &&
    f.symbol !== "generated-file-manifest");
  const byPath = new Map(files.map(f => [f.path, f]));
  const main = files.find(f => f.symbol === "entry-point");
  const base = main?.path.slice(0, main.path.lastIndexOf("/") + 1);
  const sources = new Set(project.sources);
  const needle = search.trim().toLowerCase();
  const matches = file => !needle || [file.path, file.symbol, file.name, file.step].some(v => v?.toLowerCase().includes(needle));
  const size = mode === "routes" ? 24 : 48;
  const rows = [];
  let total = 0, missing = 0;
  function link(left, right) {
    if (!matches(left) && !matches(right)) return;
    if (Math.floor(total / size) === page) rows.push([left,right]);
    total++;
  }
  if (mode === "routes") {
    const models = new Map(graph.models.map(model => [model.name, {...model, input:true}]));
    for (const route of graph.routes) {
      const handler = {...graph.functions[route.handler], input:true};
      const body = models.get(route.parameters[0]?.reference);
      const result = models.get(route.reference);
      const effect = route.writesDatabase ? "May write DB" : route.usesDatabase ? "Reads DB" : "No UC database calls";
      if (needle && !matches(handler) && ![route.method+" "+route.path, effect, route.result,
          body?.path, result?.path, ...route.parameters.map(p => p.name+": "+p.type)]
          .some(v => v?.toLowerCase().includes(needle))) continue;
      if (Math.floor(total / size) === page) rows.push([{...route, effect}, handler, body, result]);
      total++;
    }
  } else if (mode === "models" || mode === "sqlite") {
    const cards = mode === "sqlite" ? schemaCards(graph) : graph.models;
    const models = new Map(cards.map(model => [model.name, {...model, input:true}]));
    for (const owner of models.values()) {
      for (const field of owner.fields) {
        const target = models.get(field.reference);
        if (needle && !matches(owner) && ![owner.name+"."+field.name, field.type, field.source, owner.source, target?.name, target?.path]
            .some(value => value?.toLowerCase().includes(needle))) continue;
        if (Math.floor(total / size) === page) rows.push([owner, {
          ...field, input:true, path:owner.path, hash:owner.hash,
        }, target]);
        total++;
      }
    }
  } else if (mode === "workflow") {
    const fn = graph.functions[graph.flow.index];
    const nodes = graph.flow.nodes.map((node,id) => ({...fn,input:true,id,step:node.label,
      line:node.line,column:node.column}));
    graph.flow.nodes.forEach(({edges},i) => {
      for (const [condition,to] of edges) {
        link({...nodes[i],id:i+"-"+condition,number:i+1,condition}, {...nodes[to],number:to+1});
      }
    });
  } else if (mode === "calls") {
    const nodes = graph.functions.map((fn,index) => ({...fn, input:true, id:index}));
    graph.calls.forEach((callees, caller) => {
      for (const callee of callees) link(nodes[caller],nodes[callee]);
    });
  } else if (mode === "imports") {
    for (const [from,to] of graph.imports) link({input:true,path:from},{input:true,path:to});
  } else if (mode === "dependencies") {
    for (const file of files) {
      for (const dependency of file.dependencies ?? []) {
        const to = base !== undefined && byPath.get(base + dependency);
        if (to) link(file, to);
        else missing++;
      }
    }
  } else if (project.split === "function") {
    for (const file of files) {
      if (!file.source) continue;
      if (sources.has(file.source)) link({path:file.source, input:true}, file);
      else missing++;
    }
  } else {
    for (const path of sources) {
      for (const file of files) link({path, input:true}, file);
    }
  }
  if (page && !rows.length) return graphPage(project, outputs, target, mode, search, 0, graph);
  return {rows, total, missing, page, pages:Math.ceil(total / size)};
}

// Separate roles on each side so cycles and self-references remain legible.
export function layout(rows) {
  const columns = [new Map(), new Map()];
  const edges = rows.map((row, i) => row.map((file, side) => {
    const column = columns[side];
    const key = file.id ?? file.path;
    if (!column.has(key)) column.set(key, {file, x:side ? 432 : 16, sum:0, count:0});
    const node = column.get(key);
    node.sum += i;
    node.count++;
    return node;
  }));
  const height = Math.max(...columns.map(c => c.size)) * 62 + 44;
  const nodes = [];
  for (const column of columns) {
    const sorted = [...column.values()].sort((a,b) => a.sum/a.count - b.sum/b.count);
    sorted.forEach((node, i) => {
      node.y = Math.round(32 + (i + 0.5) * (height - 44) / sorted.length);
      nodes.push(node);
    });
  }
  return {nodes, edges, width:760, height};
}

const ns = "http://www.w3.org/2000/svg";
function element(parent, name, attrs, text) {
  const node = document.createElementNS(ns, name);
  for (const [k,v] of Object.entries(attrs)) node.setAttribute(k, v);
  if (text !== undefined) node.textContent = text;
  parent?.append(node);
  return node;
}

// Group fields by owner. A referenced model stays on the same row as its
// field, even when several fields refer to the same declaration.
export function modelLayout(rows) {
  const groups = [];
  let y = 40;
  for (const [owner, field, target] of rows) {
    let group = groups.at(-1);
    if (group?.owner !== owner) {
      if (group) y += 16;
      group = {owner, y, fields:[]};
      groups.push(group);
      y += 50;
    }
    group.fields.push({field, target, y});
    y += 42;
    group.height = y - group.y;
  }
  return {groups, height:y+16};
}

function diagramFrame(heading, height, open) {
  const svg = element(null, "svg", {viewBox:"0 0 760 "+height, width:760, height,
    "font-family":"Consolas, monospace", "font-size":12, "aria-label":heading});
  element(svg,"rect",{width:760,height,fill:"#141b1a"});
  element(svg,"text",{x:18,y:21,fill:"#b8c5bd"},heading);
  const short = (value, limit) => value.length > limit ? value.slice(0,limit-1)+"…" : value;
  function link(file, label, title) {
    const group = element(svg,"g",{tabindex:0,role:"button","aria-label":"Open "+label+" in "+file.path});
    element(group,"title",{},title+" · "+file.path+":"+file.line+":"+file.column);
    group.onclick = () => open(file);
    group.onkeydown = event => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        open(file);
      }
    };
    return group;
  }
  return {svg, short, link};
}

function drawRoutes(rows, heading, open) {
  const {svg, short, link} = diagramFrame(heading, 48+rows.length*126, open);
  for (const [index, [route, handler, body, result]] of rows.entries()) {
    const top = 40 + index*126;
    const endpoint = route.method+" "+route.path;
    const caption = link(handler,endpoint,endpoint);
    const color = route.method === "POST" ? "#f2c284" : "#bdda98";
    element(caption,"rect",{x:16,y:top,width:728,height:27,rx:5,fill:"#273430"});
    element(caption,"text",{x:27,y:top+18,fill:color,"font-weight":"bold"},short(endpoint,94));
    function card(x,width,file,label,lines,tint) {
      const group = link(file,label,lines.join(" · "));
      element(group,"rect",{x,y:top+34,width,height:76,rx:7,fill:"#202b29",stroke:tint});
      lines.forEach((text,i) => element(group,"text",{x:x+11,y:top+53+i*22,
        fill:i === 0 ? tint : "#eef3ef"},short(text,Math.floor((width-22)/7.6))));
    }
    const params = route.parameters.map(p => p.name+": "+p.type);
    const payload = route.method === "POST";
    card(16,246,body ?? handler,body?.name ?? handler.name,
      [payload ? "JSON body" : "Query parameters",params.join(", ") || "None",
        body ? body.path+":"+body.line : params.length ? params.length+" query fields" : ""],color);
    card(304,218,handler,handler.name,["fn "+handler.name,handler.path+":"+handler.line,route.effect],"#bdda98");
    card(564,180,result ?? handler,result?.name ?? handler.name,
      ["Response · message",route.result,result ? result.path+":"+result.line : ""],"#8bc8e3");
    for (const x of [264,524]) {
      element(svg,"path",{d:"M"+x+" "+(top+72)+" h36 m-7 -5 l7 5 -7 5",
        stroke:"#94bdae","stroke-width":1.5,fill:"none"});
    }
  }
  return svg;
}

function drawModels(rows, heading, open) {
  const {groups, height} = modelLayout(rows);
  const {svg, short, link} = diagramFrame(heading, height, open);
  for (const {owner,y,height,fields} of groups) {
    element(svg,"rect",{x:16,y,width:372,height,rx:8,fill:"#202b29",stroke:"#81a778"});
    const prefix = owner.sql ? "TABLE " : "model ";
    const header = link(owner,owner.name,prefix+owner.name);
    element(header,"rect",{x:17,y:y+1,width:370,height:48,rx:7,fill:"#293b32"});
    element(header,"text",{x:29,y:y+20,fill:"#bdda98","font-weight":"bold"},short(prefix+owner.name,46));
    element(header,"text",{x:29,y:y+37,fill:"#c3d2c8"},short((owner.sql ? owner.source+" · " : "")+owner.path+":"+owner.line,46));
    for (const {field,target,y:top} of fields) {
      const title = owner.name+"."+field.name;
      const row = link(field,title,title+": "+field.type);
      element(row,"rect",{x:17,y:top,width:370,height:41,fill:"transparent"});
      element(row,"path",{d:"M17 "+top+" h370",stroke:"#3c534a"});
      element(row,"text",{x:29,y:top+17,fill:"#eef3ef"},short(field.name,46));
      element(row,"text",{x:29,y:top+33,fill:target ? "#8bc8e3" : "#b5c3bb"},short(field.type,46));
      if (!target) continue;
      const mid = top+21;
      element(svg,"path",{d:"M389 "+mid+" h91 m-8 -5 l8 5 -8 5",stroke:"#94bdae","stroke-width":1.5,fill:"none"});
      element(svg,"text",{x:434,y:mid-6,"text-anchor":"middle",fill:"#c7dccb"},owner.sql ? "FK" : field.many ? "0..*" : "1");
      const ref = link(target,target.name,prefix+target.name);
      element(ref,"rect",{x:484,y:top+3,width:260,height:36,rx:6,fill:"#202e33",stroke:"#75aaca"});
      element(ref,"text",{x:496,y:mid+4,fill:"#9bd6f3"},short(target.name+(owner.sql ? "."+target.fields[0].name : ""),31));
    }
  }
  return svg;
}

function draw(rows, heading, open) {
  const {width,height,nodes,edges} = layout(rows);
  const svg = element(null, "svg", {viewBox:"0 0 "+width+" "+height, width, height,
    "font-family":"Consolas, monospace", "font-size":12, "aria-label":heading});
  element(svg,"rect",{width,height,fill:"#141b1a"});
  element(svg,"text",{x:18,y:21,fill:"#b8c5bd"},heading);
  for (const [a,b] of edges) {
    element(svg,"path",{d:"M328 "+a.y+" C380 "+a.y+" 378 "+b.y+" 424 "+b.y,
      fill:"none",stroke:"#7ca99c","stroke-width":1.6});
    element(svg,"path",{d:"M423 "+(b.y-4)+" l8 4 -8 4Z",fill:"#a0c9b9"});
  }
  for (const {file,x,y} of nodes) {
    const group = element(svg,"g",{transform:"translate("+x+" "+(y-24)+")",tabindex:0,
      role:"button","aria-label": "Open "+(file.step ? file.step+" at line "+file.line+" in " : "")+(file.name ? file.name+" in " : "")+file.path});
    const color = !file.input || x > 16 ? "#8bc8e3" : "#bdda98";
    const name = file.step ? "#"+file.number+" "+file.step+(file.condition ? " → "+file.condition : "") :
      file.name ? "fn "+file.name+" · line "+file.line :
      file.symbol?.startsWith("fn:") ? "fn "+file.symbol.split(":")[1] :
      file.input ? "UC source" : file.symbol || "Generated output";
    const label = text => text.length > 40 ? "…"+text.slice(-39) : text;
    element(group,"title",{},name+" · "+file.path);
    element(group,"rect",{width:312,height:48,rx:7,fill:"#202b29",stroke:color});
    element(group,"text",{x:11,y:18,fill:color},label(name));
    element(group,"text",{x:11,y:36,fill:"#eef3ef"},label(file.path+(file.step ? ":"+file.line+":"+file.column : "")));
    group.onclick = () => open(file);
    group.onkeydown = event => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        open(file);
      }
    };
  }
  return svg;
}

export async function graphBlob(svg, format) {
  const clone = svg.cloneNode(true);
  clone.removeAttribute("style");
  const xml = new XMLSerializer().serializeToString(clone);
  if (format === "svg") return new Blob([xml], {type:"image/svg+xml"});
  const image = new Image();
  image.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(xml);
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = image.naturalWidth;
  canvas.height = image.naturalHeight;
  canvas.getContext("2d").drawImage(image, 0, 0);
  return new Promise((resolve,reject) => canvas.toBlob(blob => blob ? resolve(blob) : reject(new Error("PNG export failed"))));
}

export function architecture(panel, read, open, warn, loadGraph, editModels) {
  panel.innerHTML = `<div class="graph-tools">
    <select aria-label="Graph" id="graph-mode"><option value="generation">File generation</option><option value="dependencies">Dependencies</option><option value="calls">Function calls</option><option value="imports">UC imports</option></select>
    <button data-act="edit-model" hidden>Add model / field…</button>
    <select aria-label="Workflow function" id="flow-function" hidden></select>
    <input type="search" aria-label="Filter graph" placeholder="Path or function" />
    <button data-act="prev" aria-label="Previous graph page">‹</button><span></span><button data-act="next" aria-label="Next graph page">›</button>
    <button data-act="out" aria-label="Zoom out">−</button><button data-act="fit">Fit</button><button data-act="in" aria-label="Zoom in">+</button>
    <button data-act="svg" title="Export this page">SVG</button><button data-act="png" title="Export this page">PNG</button>
    <button data-act="expand">Expand</button>
    </div><div class="graph-view"></div>`;
  const mode = panel.querySelector("select"), search = panel.querySelector("input");
  mode.add(new Option("Workflow","workflow"));
  mode.add(new Option("Data models","models"));
  mode.add(new Option("API routes","routes"));
  mode.add(new Option("SQLite schema","sqlite"));
  const picker = panel.querySelector("#flow-function");
  let selected = "main", listed;
  const area = panel.querySelector(".graph-view"), status = panel.querySelector("span");
  const button = action => panel.querySelector('[data-act="'+action+'"]');
  let root, zoom, page = 0, svg;
  let revision = 0, graph, failure, loading;
  function scale(value) {
    zoom = value;
    if (!svg) return;
    svg.style.width = value ? 760*value+"px" : "min(100%, 1100px)";
    svg.style.height = "auto";
  }
  function expand(on) {
    panel.classList.toggle("expanded",on);
    button("expand").textContent = on ? "Collapse" : "Expand";
  }
  function render() {
    if (panel.classList.contains("hidden")) {
      expand(false);
      area.replaceChildren();
      svg = null;
      return;
    }
    const {project, outputs, target, pending, live} = read();
    const workflow = mode.value === "workflow";
    picker.hidden = !workflow;
    const sqlite = mode.value === "sqlite";
    const models = sqlite || mode.value === "models";
    const routes = mode.value === "routes";
    search.placeholder = sqlite ? "Table, column, PK or FK" : routes ? "Route, handler, type or DB" : models ? "Model, field, type or path" : "Path or function";
    const semantic = routes || models || workflow || mode.value === "calls" || mode.value === "imports";
    if (project?.root !== root) {
      root = project?.root;
      selected = "main";
      search.value = "";
      page = 0;
      zoom = null;
    }
    if (semantic && project && !pending && !graph && !loading && !failure) {
      const request = revision;
      loading = true;
      loadGraph(target, workflow ? selected : null, sqlite).then(result => {
        if (revision !== request) return;
        if (workflow && !result.flow) failure = "No workflow available.";
        else graph = result;
      }, error => {
        if (revision === request) failure = String(error);
      }).finally(() => {
        if (revision === request) { loading = false; render(); }
      });
    }
    if (workflow && listed !== graph) {
      listed = graph;
      picker.replaceChildren(...(graph?.functions ?? []).map(fn => new Option(fn.name, fn.name)));
      if (graph?.flow) picker.value = selected = graph.functions[graph.flow.index].name;
    }
    button("edit-model").hidden = mode.value !== "models";
    button("edit-model").disabled = !project || !!pending || !graph?.hashes;
    const data = project && !pending && (!semantic || graph)
      ? graphPage(project,outputs,target,mode.value,search.value,page,graph) : null;
    page = data?.page ?? 0;
    status.textContent = data?.pages ? (page+1)+"/"+data.pages : "0";
    button("prev").disabled = !page;
    button("next").disabled = !(page+1 < data?.pages);
    button("svg").disabled = button("png").disabled = !data?.rows.length;
    svg = null;
    if (!data?.rows.length) {
      area.textContent = !project ? "Open a project to see its structure." : pending ||
        (semantic && !graph ? failure || "Reading source relationships…" :
          routes ? (search.value ? "No matching API routes." : "No explicit @api or @post handlers in this target.") :
          sqlite ? (graph.schema?.error || "No matching SQLite columns.") :
          models ? (search.value ? "No matching model fields." : "No UC models in this target.") :
          data.missing ? "Unresolved output paths." : search.value ? "No matching connections." :
          mode.value === "calls" ? "No calls between UC functions." :
          mode.value === "imports" ? "No UC imports." :
          mode.value === "dependencies" ? "No generated dependencies. Use function splitting to see file imports." : "No generation links.");
      return;
    }
    const relation = sqlite ? "SQLite STRICT · column → foreign key target" : routes ? "Request → UC handler → response" : models ? "Model fields → referenced model" : workflow ? "fn "+selected+" · Step → next step" :
      mode.value === "calls" ? "Caller → callee" :
      mode.value === "imports" ? "Module → imported module" :
      mode.value === "dependencies" ? "Output → dependency" :
      project.split === "function" ? "UC owner → generated file" : "Project input → generated file";
    const heading = [target,live ? "Unsaved" : "Saved plan",relation,data.total+(sqlite ? " columns" : routes ? " routes" : models ? " fields" : " links"),
      "Page "+(page+1)+"/"+data.pages, data.missing ? data.missing+" unresolved" : ""].filter(Boolean).join("  ·  ");
    svg = (routes ? drawRoutes : models ? drawModels : draw)(data.rows,heading,file => {expand(false); open(file);});
    area.replaceChildren(svg);
    scale(zoom);
  }
  function reset() { page = 0; area.scrollTo(0,0); render(); }
  button("edit-model").onclick = () => {
    if (!graph?.hashes || button("edit-model").disabled) return;
    expand(false);
    editModels(graph);
  };
  search.oninput = reset;
  picker.onchange = () => {
    selected = picker.value;
    page = 0;
    refresh();
  };
  mode.onchange = () => {
    if ((mode.value === "workflow" && !graph?.flow) || (mode.value === "sqlite" && !graph?.schema)) { page = 0; refresh(); }
    else reset();
  };
  for (const [action,step] of [["prev",-1],["next",1]]) button(action).onclick = () => {
    page += step; area.scrollTo(0,0); render();
  };
  for (const [action,factor] of [["in",1.25],["out",0.8]]) button(action).onclick = () => {
    if (svg) scale(Math.min(4,Math.max(0.25,svg.getBoundingClientRect().width/760*factor)));
  };
  button("fit").onclick = () => scale(null);
  button("expand").onclick = () => expand(!panel.classList.contains("expanded"));
  panel.addEventListener("keydown",event => { if (event.key === "Escape") expand(false); });
  let drag;
  area.onpointerdown = e => {
    if (e.button || e.target.closest("g")) return;
    drag = [e.clientX+area.scrollLeft,e.clientY+area.scrollTop];
    area.setPointerCapture(e.pointerId);
  };
  area.onpointermove = e => { if (drag) area.scrollTo(drag[0]-e.clientX,drag[1]-e.clientY); };
  area.onlostpointercapture = () => { drag = null; };
  for (const format of ["svg","png"]) button(format).onclick = async () => {
    try {
      const file = await graphBlob(svg,format);
      const link = document.createElement("a");
      link.download = "uc-architecture."+format;
      link.href = URL.createObjectURL(file);
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 5000);
    } catch (error) { warn(String(error)); }
  };
  function refresh() {
    revision++;
    graph = failure = loading = undefined;
    render();
  }
  return refresh;
}
