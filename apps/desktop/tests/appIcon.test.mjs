import assert from "node:assert/strict";
import test from "node:test";
import { resolveAppIcon } from "../src/types.ts";

test("fixed dark and light app icon modes ignore appearance theme", () => {
  assert.equal(resolveAppIcon("dark", "system", false), "dark");
  assert.equal(resolveAppIcon("dark", "light", false), "dark");
  assert.equal(resolveAppIcon("light", "system", true), "light");
  assert.equal(resolveAppIcon("light", "dark", true), "light");
});

test("follow-theme app icon mode maps light to clean ivory and dark to pitch black", () => {
  assert.equal(resolveAppIcon("theme", "light", true), "light");
  assert.equal(resolveAppIcon("theme", "dark", false), "dark");
  assert.equal(resolveAppIcon("theme", "system", true), "dark");
  assert.equal(resolveAppIcon("theme", "system", false), "light");
});
