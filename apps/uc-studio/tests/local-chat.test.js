import test from "node:test";
import assert from "node:assert/strict";
import { localProfile, prepareMessages } from "../src/local-chat.js";

test("local profile has no endpoint, headers or secret fields and rejects unknown providers", () => {
  const valid = {provider:"lmstudio",port:1234,model:"demo"};
  for (const patch of [{provider:"__proto__"},{provider:"https://example.invalid"},{port:443},
    {port:65536},{port:"1234"},{model:"  "},{model:"x\ny"},{model:"é".repeat(129)}])
    assert.equal(localProfile({...valid,...patch}),null);
  for (const provider of ["ollama","llamacpp","compatible","lmstudio"])
    assert.deepEqual(localProfile({...valid,provider,secret:"ignored",url:"ignored"}),{...valid,provider});
  assert.equal(localProfile(null), null);
});

test("questions omit history and selection unless opted in", () => {
  const current = {mode:"ask",question:"Question",selection:null,turns:[{content:"old",answer:"reply"}]};
  assert.deepEqual(prepareMessages(current),[{role:"user",content:"Question"}]);
  assert.throws(() => prepareMessages({...current,selection:""}),/Select UC/);
  assert.throws(() => prepareMessages({...current,question:"   "}),/question/);
  assert.deepEqual(prepareMessages({...current,selection:"fn main() {}",history:true}),[
    {role:"user",content:"old"},{role:"assistant",content:"reply"},
    {role:"user",content:"Question\n\nUC:\nfn main() {}"},
  ]);
});

test("history is bounded and labels do not grant edit or tool permissions", () => {
  const turns = Array.from({length:12},(_, i) => ({content:"question " + i,answer:"answer " + i}));
  const messages = prepareMessages({mode:"review",history:true,turns,selection:null,question:"test"});
  assert.equal(messages.length,17);
  assert.equal(messages[0].content,"question 4");
  assert.equal(messages.at(-1).role,"user");
  assert.match(messages.at(-1).content,/Review/);
  assert.throws(() => prepareMessages({mode:"agent",question:"go"}));
});
