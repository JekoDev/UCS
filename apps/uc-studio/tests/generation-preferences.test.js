import test from "node:test";
import assert from "node:assert/strict";
import { generationChoice } from "../src/generation-preferences.js";

test("new projects require an explicit supported Auto Generate delay", () => {
  for (const value of ["manual", "", "0500", "999", "5000", undefined, null, true]) {
    assert.deepEqual(generationChoice(value), { enabled: false, debounceMs: 1000 });
  }
});

test("wizard delays match stored project preferences", () => {
  for (const debounceMs of [500, 1000, 2000, 3000]) {
    assert.deepEqual(generationChoice(String(debounceMs)), { enabled: true, debounceMs });
  }
});
