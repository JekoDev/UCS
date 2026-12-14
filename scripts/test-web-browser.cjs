// Optional local integration test. Only use fresh projects from the compiler under test.
const assert = require("node:assert/strict");
const {execFileSync, spawn} = require("node:child_process");
const {once} = require("node:events");
const {mkdirSync, mkdtempSync, readFileSync, writeFileSync} = require("node:fs");
const {join, resolve} = require("node:path");
const {createInterface} = require("node:readline");
const {test} = require("node:test");

const server = `
import sys, threading
from app import app
if sys.argv[1] == "flask":
    from werkzeug.serving import make_server
    http = make_server("127.0.0.1", 0, app)
    thread = threading.Thread(target=http.serve_forever, daemon=True)
    thread.start()
    print(http.server_port, flush=True)
    sys.stdin.readline()
    http.shutdown()
    http.server_close()
else:
    import asyncio, socket, uvicorn
    async def run():
        http = uvicorn.Server(uvicorn.Config(app,log_level="error",access_log=False))
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            task = asyncio.create_task(http.serve(sockets=[sock]))
            while not http.started:
                if task.done(): await task
                await asyncio.sleep(.05)
            print(sock.getsockname()[1], flush=True)
            await asyncio.to_thread(sys.stdin.readline)
            http.should_exit = True
            await task
    asyncio.run(run())
`;

function required(name) {
  assert.ok(process.env[name], "Set " + name);
  return resolve(process.env[name]);
}

async function checkOpenApi(compiler, cwd, origin, framework) {
  const options = {cwd, windowsHide:true};
  execFileSync(compiler, ["project", "openapi", "-o", "openapi.json"], options);
  execFileSync(compiler, ["project", "openapi", "--check", "openapi.json"], options);
  const text = readFileSync(join(cwd, "openapi.json"), "utf8");
  const spec = JSON.parse(text);
  assert.equal(spec.openapi, "3.1.0");
  assert.deepEqual(Object.keys(spec.paths).sort(), ["/api/greeting","/api/people/full-name","/api/status"]);
  execFileSync(required("UC_TEST_FASTAPI_PYTHON"), ["-I", "-B", "-c",
    "import sys; from fastapi.openapi.models import OpenAPI; OpenAPI.model_validate_json(sys.stdin.buffer.read())"],
    {...options, input:text});
  const native = framework === "fastapi" ? await (await fetch(origin + "/openapi.json")).json() : null;
  for (const [path, {get}] of Object.entries(spec.paths)) {
    const query = new URLSearchParams();
    for (const parameter of get.parameters) {
      assert.equal(parameter.in, "query");
      assert.equal(parameter.required, true);
      assert.equal(parameter.schema.type, "string");
      query.set(parameter.name, "Maple & 🌿");
    }
    if (native) {
      const keys = native.paths[path].get.parameters?.map(p => p.name) ?? [];
      assert.deepEqual(keys, [...query.keys()]);
    }
    const check = async status => {
      const response = await fetch(origin + path + "?" + query);
      assert.equal(response.status, status);
      const schema = get.responses[status].content["application/json"].schema;
      const body = await response.json();
      for (const key of schema.required) assert.equal(typeof body[key], schema.properties[key].type);
    };
    await check(200);
    if (get.parameters.length) {
      const key = get.parameters[0].name;
      query.set(key, "");
      await check(200);
      query.append(key, "duplicate");
      await check(400);
      query.delete(key);
      await check(400);
    }
  }
  console.log("Verified OpenAPI model and live endpoint responses for", framework);
}

async function checkTypeScript(compiler, cwd, origin) {
  const tsc = required("UC_TEST_TSC_JS");
  execFileSync(compiler, ["project","api-client","-o","client.ts"], {cwd,windowsHide:true});
  writeFileSync(join(cwd,"consumer.ts"), `
import {createClient, type UcClient} from "./client";
const api: UcClient = createClient();
const result: Promise<string> = api["/api/greeting"]({name:"Maple"});
api["/api/people/full-name"]({last:"Leaf",first:"Maple"});
api["/api/status"](new AbortController().signal);
// @ts-expect-error unknown route
api["/api/unknown"]();
// @ts-expect-error missing query key
api["/api/people/full-name"]({first:"Maple"});
// @ts-expect-error parameter must be a string
api["/api/greeting"]({name:123});
// @ts-expect-error extra key
api["/api/greeting"]({name:"Maple",other:"Leaf"});
// @ts-expect-error no query keys on this endpoint
api["/api/status"]({name:"Maple"});
`, {flag:"wx"});
  execFileSync(process.execPath, [tsc,"--strict","--noUncheckedIndexedAccess","--exactOptionalPropertyTypes",
    "--noEmitOnError","--target","es2022","--module","commonjs","--lib","es2022,dom",
    "--typeRoots","./empty-types","--outDir","./compiled","consumer.ts"], {cwd,windowsHide:true,stdio:"inherit"});
  const {createClient, UcApiError} = require(join(cwd,"compiled/client.js"));
  for (const bad of [origin+"/path", "file:///local", origin+"?q=test"]) {
    assert.throws(() => createClient(bad), TypeError);
  }
  const api = createClient(origin+"/");
  assert.equal(await api["/api/status"](),"ready");
  assert.equal(await api["/api/greeting"]({name:""}),"Hello, ");
  assert.equal(await api["/api/people/full-name"]({last:"& 🌿",first:"A+B"}),"A+B & 🌿");
  for (const query of [{},null,{name:12},{name:"A",other:"B"},{name:String.fromCharCode(0xd800)}]) {
    await assert.rejects(api["/api/greeting"](query), TypeError);
  }
  await assert.rejects(api["/api/status"](AbortSignal.abort()), {name:"AbortError"});
  const original = globalThis.fetch;
  try {
    globalThis.fetch = async () => new Response(null,{status:503});
    await assert.rejects(api["/api/status"](), e => e instanceof UcApiError && e.status === 503);
    globalThis.fetch = async () => Response.json({message:42});
    await assert.rejects(api["/api/status"](), e => e instanceof UcApiError && e.status === 200);
  } finally { globalThis.fetch = original; }
  console.log("Verified strict TypeScript consumer, live client, cancellation and errors");
}

async function checkModels(compiler, cwd, origin, page) {
  const options = {cwd, windowsHide:true};
  const text = execFileSync(compiler, ["project", "openapi"], options);
  execFileSync(required("UC_TEST_FASTAPI_PYTHON"), ["-I", "-B", "-c",
    "import sys; from fastapi.openapi.models import OpenAPI; OpenAPI.model_validate_json(sys.stdin.buffer.read())"],
    {...options, input:text});
  const spec = JSON.parse(text);
  assert.equal(spec.components.schemas.Catalog.properties.products.items.$ref, "#/components/schemas/Product");
  const name = "<b>Maple & tree</b>";
  const product = {name,id:"9223372036854775807",price:2.5,tags:["leaf","tree"]};
  const catalog = {products:[product],available:true};
  await page.goto(origin+"/ui");
  const selector = 'article[data-route="/api/catalog"]';
  await page.type(selector + " input", name);
  await page.click(selector + " button");
  await page.waitForSelector(selector + ' output[data-state="success"]');
  assert.deepEqual(JSON.parse(await page.$eval(selector + " output", el => el.textContent)),catalog);
  assert.equal(await page.$(selector + " output b"), null);
  const post = 'article[data-route="/api/echo"]';
  await page.type(post + " textarea", JSON.stringify(catalog));
  await page.click(post + " button");
  await page.waitForSelector(post + ' output[data-state="success"]');
  assert.deepEqual(JSON.parse(await page.$eval(post + " output", el => el.textContent)),catalog);
  assert.equal(await page.$(post + " output b"), null);
  assert.equal(spec.paths["/api/echo"].post.requestBody.content["application/json"].schema.$ref,"#/components/schemas/Catalog");
  if (!process.env.UC_TEST_TSC_JS) return;
  execFileSync(compiler, ["project","api-client","-o","client.ts"], options);
  writeFileSync(join(cwd,"models.ts"), `
import {createClient, type UcModel_Catalog, type UcModel_Product} from "./client";
const api = createClient();
const products: Promise<readonly UcModel_Product[]> = api["/api/products"]({name:"x"});
const result: Promise<UcModel_Catalog> = api["/api/catalog"]({name:"x"});
const echo: Promise<UcModel_Catalog> = api["/api/echo"]({products:[],available:false});
const first: Promise<string> = api["/api/first"]([]);
// @ts-expect-error a catalog must include available
api["/api/echo"]({products:[]});
result.then(({products}) => {
  const id: string = products[0]!.id;
  // @ts-expect-error IDs use decimal text
  const numericId: number = products[0]!.id;
  // @ts-expect-error readonly field
  products[0]!.name = "edit";
});
`, {flag:"wx"});
  execFileSync(process.execPath, [required("UC_TEST_TSC_JS"),"--strict","--noUncheckedIndexedAccess",
    "--exactOptionalPropertyTypes","--noEmitOnError","--target","es2022","--module","commonjs",
    "--lib","es2022,dom","--typeRoots","./empty-types","--outDir","./compiled","models.ts"],
    {...options,stdio:"inherit"});
  const {createClient,UcApiError} = require(join(cwd,"compiled/client.js"));
  const api = createClient(origin);
  assert.deepEqual(await api["/api/catalog"]({name}), catalog);
  assert.deepEqual(await api["/api/products"]({name}), [product]);
  assert.deepEqual(await api["/api/echo"](catalog),catalog);
  assert.equal(await api["/api/first"]([product]), name);
  assert.equal(await api["/api/first"]([]), "");
  await assert.rejects(api["/api/echo"]({products:[]}), TypeError);
  await assert.rejects(api["/api/first"]([{...product,id:1}]), TypeError);
  await assert.rejects(api["/api/first"]([{...product,name:"🌿".repeat(262144)}]), TypeError);
  const original = global.fetch;
  try {
    for (const bad of [{id:1},{id:"-0"},{id:"9223372036854775808"},{id:"-9223372036854775809"},
                       {tags:[false]},{name:null},{extra:true},{price:Infinity}]) {
      global.fetch = async () => ({ok:true,status:200,json:async()=>({message:{...catalog,products:[{...product,...bad}]}})});
      await assert.rejects(api["/api/catalog"]({name}), UcApiError);
    }
  } finally { global.fetch = original; }
}

for (const framework of ["flask","fastapi"]) for (const models of [false,true]) {
  test(framework + (models ? " model responses" : " generated forms"), {timeout:60000, skip:!process.env.UC_TEST_BROWSER && "Set UC_TEST_BROWSER for browser tests"}, async t => {
    const puppeteer = require("puppeteer");
    const compiler = required("UC_TEST_COMPILER");
    const python = required("UC_TEST_" + framework.toUpperCase() + "_PYTHON");
    const executablePath = required("UC_TEST_BROWSER");
    const target = resolve(__dirname, "../target");
    mkdirSync(target, {recursive:true});
    const root = mkdtempSync(join(target,"browser-"));
    console.log("Test captures:", root);
    execFileSync(compiler, ["project","init",framework,"--framework",framework], {cwd:root,windowsHide:true});
    const cwd = join(root,framework);
    if (models) writeFileSync(join(cwd,"src/main.uc"), readFileSync(resolve(__dirname,"../examples/api_models.uc")));
    execFileSync(compiler, ["project","build"], {cwd,windowsHide:true});
    const child = spawn(python, ["-E","-s","-B","-c",server,framework], {cwd,windowsHide:true});
    const stopped = once(child, "close");
    let errors = "";
    child.stderr.on("data", chunk => { errors += chunk; });
    t.after(async () => {
      child.stdin.end();
      const deadline = setTimeout(() => child.kill(), 5000);
      try { assert.equal((await stopped)[0], 0, errors); }
      finally { clearTimeout(deadline); }
    });
    const lines = createInterface({input:child.stdout});
    const port = await Promise.race([
      once(lines, "line").then(([line]) => Number(line)),
      stopped.then(() => { throw Error("Server exited " + errors); })
    ]);
    assert.ok(Number.isInteger(port) && port > 0 && port <= 65535);
    const origin = "http://127.0.0.1:" + port;
    if (!models) {
      await checkOpenApi(compiler, cwd, origin, framework);
      if (process.env.UC_TEST_TSC_JS) await checkTypeScript(compiler, cwd, origin);
    }
    const browser = await puppeteer.launch({executablePath, headless:true, pipe:true,
      args:["--no-proxy-server","--disable-background-networking"]});
    t.after(() => browser.close());
    const page = await browser.newPage();
    page.setDefaultTimeout(6000);
    const failures = [];
    let failNext = false;
    page.on("pageerror", e => failures.push(e.message));
    await page.setRequestInterception(true);
    page.on("request", r => {
      const url = new URL(r.url());
      if (url.origin !== origin) { failures.push("Non-local request"); void r.abort(); }
      else if (failNext && url.pathname === "/api/status") {
        failNext = false;
        void r.respond({status:503, body:"Temporarily unavailable"});
      } else void r.continue();
    });
    if (models) {
      await checkModels(compiler, cwd, origin, page);
      assert.deepEqual(failures, []);
      return;
    }
    const checkWidth = async () => assert.ok(await page.evaluate(() =>
      document.documentElement.scrollWidth <= innerWidth &&
      [...document.querySelectorAll("article")].every(el => el.scrollWidth <= el.clientWidth + 1)
    ), "horizontal overflow");
    const tab = async selector => {
      await page.keyboard.press("Tab");
      assert.equal(await page.evaluate(s => document.activeElement.matches(s) &&
        document.activeElement.matches(":focus-visible") &&
        getComputedStyle(document.activeElement).outlineStyle !== "none", selector), true, selector);
    };
    for (const width of [1280,768,320]) {
      await page.setViewport({width,height:900});
      const response = await page.goto(origin+"/ui");
      assert.equal(response.status(),200);
      assert.equal(await page.$$eval("form", forms => forms.length), 3);
      assert.equal(await page.$$eval("article", cards =>
        new Set(cards.map(card => card.getBoundingClientRect().left)).size
      ), width === 1280 ? 3 : width === 768 ? 2 : 1);
      for (const name of ["name","first","last"]) {
        assert.ok(await page.$('::-p-aria([name="'+name+'"][role="textbox"])'), name);
      }
      await checkWidth();
      for (let i=0;i<3;i++) await tab('nav a[href="#route-'+i+'"]');
      await tab('input[name="name"]');
      await page.keyboard.sendCharacter("A & B 🌿 <b>UC</b>");
      await page.keyboard.press("Enter");
      await page.waitForSelector('#route-0 output[data-state="success"]');
      assert.equal(await page.$eval("#route-0 output", o => o.textContent), "Hello, A & B 🌿 <b>UC</b>");
      assert.equal(await page.$("#route-0 output b"), null);
      await tab("#route-0 button");
      await tab("#route-1 button");
      await page.keyboard.press("Space");
      await page.waitForSelector('#route-1 output[data-state="success"]');
      assert.equal(await page.$eval("#route-1 output", o=>o.textContent), "ready");
      await tab('input[name="first"]');
      await page.keyboard.type("Maple");
      await tab('input[name="last"]');
      await page.keyboard.type("Leaf");
      await page.keyboard.press("Enter");
      await page.waitForSelector('#route-2 output[data-state="success"]');
      assert.equal(await page.$eval("#route-2 output", o=>o.textContent), "Maple Leaf");
      await checkWidth();
      await page.screenshot({path:join(root,width+".png"),fullPage:true});
      await page.focus('input[name="name"]');
      await page.keyboard.sendCharacter("x".repeat(512));
      await page.keyboard.press("Enter");
      await page.waitForFunction(() => document.querySelector("#route-0 output").textContent.length > 512);
      await checkWidth();
      failNext = true;
      await page.click("#route-1 button");
      await page.waitForSelector('#route-1 output[data-state="error"]');
      assert.match(await page.$eval("#route-1 output", o => o.textContent), /503/);
      await page.click("#route-1 button");
      await page.waitForSelector('#route-1 output[data-state="success"]');
      await page.click('nav a[href="#route-2"]');
      assert.equal(await page.$eval("article:target", el => el.dataset.route), "/api/people/full-name");
      await page.click('nav a[href="#route-0"]');
      assert.equal(await page.$eval("article:target", el => el.dataset.route), "/api/greeting");
    }
    await page.setJavaScriptEnabled(false);
    await page.goto(origin+"/ui?native=1");
    await page.type('input[name="name"]',"Maple");
    const [json] = await Promise.all([page.waitForNavigation(), page.keyboard.press("Enter")]);
    assert.deepEqual(await json.json(), {message:"Hello, Maple"});
    assert.deepEqual(failures, []);
  });
}
