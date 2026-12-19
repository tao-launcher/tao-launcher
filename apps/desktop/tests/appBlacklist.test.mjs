import assert from "node:assert/strict";
import test from "node:test";
import {
  addToBlacklist,
  filterCatalogApps,
  removeFromBlacklist,
  resolveBlockedEntries,
} from "../src/lib/appBlacklist.ts";

const apps = [
  { id: "com.apple.Safari", name: "Safari 浏览器", path: "/Applications/Safari.app", bundleId: "com.apple.Safari", icon: "data:image/png;base64,abc" },
  { id: "com.apple.Console", name: "控制台", path: "/System/Applications/Utilities/Console.app", bundleId: "com.apple.Console", icon: null },
];

test("add and remove maintain a sorted unique blacklist", () => {
  const first = addToBlacklist([], " com.apple.Safari ");
  assert.deepEqual(first, ["com.apple.Safari"]);
  assert.equal(addToBlacklist(first, "com.apple.Safari"), first);
  const second = addToBlacklist(first, "com.apple.Console");
  assert.deepEqual(second, ["com.apple.Console", "com.apple.Safari"]);
  assert.deepEqual(removeFromBlacklist(second, "com.apple.Console"), ["com.apple.Safari"]);
});

test("filterCatalogApps excludes blocked items and matches name, id, or path", () => {
  const blocked = new Set(["com.apple.Console"]);
  assert.deepEqual(filterCatalogApps(apps, blocked, "").map((a) => a.id), ["com.apple.Safari"]);
  assert.deepEqual(filterCatalogApps(apps, blocked, "safari").map((a) => a.id), ["com.apple.Safari"]);
  assert.deepEqual(filterCatalogApps(apps, blocked, "console"), []);
  assert.deepEqual(filterCatalogApps(apps, blocked, "/Applications/Safari").map((a) => a.id), ["com.apple.Safari"]);
});

test("resolveBlockedEntries preserves uninstalled blacklist IDs", () => {
  const resolved = resolveBlockedEntries(["com.apple.Safari", "com.example.gone"], apps);
  assert.deepEqual(resolved, [
    { id: "com.apple.Safari", name: "Safari 浏览器", path: "/Applications/Safari.app", icon: "data:image/png;base64,abc", installed: true },
    { id: "com.example.gone", name: "com.example.gone", path: null, icon: null, installed: false },
  ]);
});
