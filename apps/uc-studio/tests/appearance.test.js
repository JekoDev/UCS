import test from "node:test";
import assert from "node:assert/strict";
import { appearance, defaults, readable, themeTokens, zoomSize } from "../src/appearance.js";

test("theme foregrounds are readable on all working surfaces", () => {
  for (const theme of ["dark","light","contrast","custom"]) {
    const tokens = themeTokens({ ...defaults, theme });
    const color = key => tokens["--ui-" + key];
    for (const surface of ["base","panel","raised","hover","selected"]) {
      for (const role of ["text","muted","accent","warning","error","blue","purple","teal"]) {
        assert.ok(readable(color(role),color(surface)), [theme,role,surface].join("/"));
      }
    }
    assert.ok(readable(color("ink"),color("accent")));
  }
});

test("profile accepts a local font and rejects malformed or low contrast values", () => {
  assert.equal(themeTokens({...defaults,font:"  JetBrains Mono "})["--editor-font"], '"JetBrains Mono", Consolas, monospace');
  for (const patch of [{theme:"unknown"}, {size:0}, {size:33}, {size:13.5}, {font:'url(test)'}, {accent:"red"},
    {theme:"custom",accent:"#000000"}, {theme:"custom",keyword:"#222222"}]) {
    assert.throws(() => appearance({...defaults,...patch}));
  }
  assert.equal(themeTokens({...defaults,theme:"custom",keyword:"#ffffcc"})["--ui-purple"], "#ffffcc");
  assert.deepEqual(themeTokens(defaults),{"--editor-size":"13px"});
});

test("editor zoom is bounded and ignores unrelated shortcuts", () => {
  assert.equal(zoomSize(32,"+"),32);
  assert.equal(zoomSize(10,"-"),10);
  assert.equal(zoomSize(14,"="),15);
  assert.equal(zoomSize(31,"0"),13);
  assert.equal(zoomSize(12,"p"),undefined);
});
