import assert from "node:assert/strict";
import test from "node:test";
import { effectScope, nextTick, shallowRef } from "vue";
import { loadMissingIcons, useAppIcons } from "../src/lib/appIcons.ts";

const apps = (count) => Array.from({ length: count }, (_, i) => ({ id: `app:${i}` }));

function setup(t, initial, fetchIcons) {
  const scope = effectScope();
  t.after(() => scope.stop());
  const rows = shallowRef(initial);
  const tiles = scope.run(() => useAppIcons(rows, fetchIcons));
  return { rows, tiles };
}

test("only missing icons are requested, four at a time, without changing result order", async (t) => {
  const initial = apps(6);
  initial[2].icon = "cached";
  const first = Promise.withResolvers();
  const calls = [];
  const { rows, tiles } = setup(t, initial, (ids) => {
    calls.push(ids);
    return calls.length === 1 ? first.promise : Promise.resolve({ "app:5": "last" });
  });
  assert.deepEqual(calls, [["app:0", "app:1", "app:3", "app:4"]]);
  rows.value = [...initial]; // Spotlight finished without changing app results.
  await nextTick();
  assert.equal(calls.length, 1);
  first.resolve({ "app:0": "first" });
  await first.promise;
  await nextTick();
  assert.deepEqual(calls[1], ["app:5"]);
  assert.deepEqual(tiles.value.map((tile) => tile.id), initial.map((row) => row.id));
  assert.equal(tiles.value[0].icon, "first");
  assert.equal(tiles.value[2].icon, "cached");
  assert.equal(tiles.value[5].icon, "last");
  assert.equal(initial[0].icon, undefined);
});

test("changed search results cancel late icons and the rest of the old batch", async (t) => {
  const old = Promise.withResolvers();
  let calls = 0;
  const { rows, tiles } = setup(t, apps(8), () => {
    calls++;
    return old.promise;
  });
  rows.value = [{ id: "app:0", icon: "updated" }];
  await nextTick();
  old.resolve({ "app:0": "obsolete" });
  await old.promise;
  assert.equal(calls, 1);
  assert.deepEqual(tiles.value, rows.value);
});

test("a failed batch leaves placeholders and does not block subsequent icons", async (t) => {
  const { tiles } = setup(t, apps(5), async (ids) => {
    if (ids.includes("app:0")) throw new Error("unavailable");
    return { "app:4": "ok" };
  });
  await nextTick();
  await nextTick();
  assert.equal(tiles.value.length, 5);
  assert.equal(tiles.value[0].icon, undefined);
  assert.equal(tiles.value[4].icon, "ok");
});

test("loadMissingIcons skips requests once obsolete", async () => {
  let called = 0;
  await loadMissingIcons(
    ["app:0"],
    async () => {
      called++;
      return { "app:0": "icon" };
    },
    () => {
      throw new Error("should not emit batch");
    },
    () => true,
  );
  assert.equal(called, 0);
});
