import assert from "node:assert/strict";
import test from "node:test";
import { effectScope, nextTick } from "vue";
import { groupResults, pluginLaunchInput, useLauncherSearch } from "../src/lib/search.ts";

const item = (kind, id, score = 500) => ({ kind, id, score });
const app = item("app", "safari");
const file = item("file", "notes");
const command = item("command", "settings", 970);

function setup(t, local, files = async () => []) {
  const scope = effectScope();
  t.after(() => scope.stop());
  return scope.run(() => useLauncherSearch({ local, files }));
}

test("quick Enter flushes debounce and activates an app before Spotlight returns", async (t) => {
  const local = Promise.withResolvers();
  const files = Promise.withResolvers();
  const search = setup(t, () => local.promise, () => files.promise);
  const acted = [];
  search.query.value = "saf";
  await nextTick();
  search.requestEnter(() => acted.push(search.orderedItems.value[0].id));
  assert.deepEqual(acted, []);
  local.resolve([app]);
  await local.promise;
  assert.equal(search.filesPending.value, true);
  assert.deepEqual(acted, ["safari"]);
  files.resolve([file]);
  await files.promise;
  assert.deepEqual(acted, ["safari"]);
});

test("new input and panel dismissal invalidate pending actions and results", async (t) => {
  const old = Promise.withResolvers();
  const fresh = Promise.withResolvers();
  const search = setup(t, (q) => q === "old" ? old.promise : fresh.promise);
  let count = 0;
  for (const query of ["old", "new"]) {
    search.query.value = query;
    await nextTick();
    search.requestEnter(() => count++);
  }
  old.resolve([app]);
  await old.promise;
  assert.deepEqual(search.orderedItems.value, []);
  search.cancelSearch();
  fresh.resolve([command]);
  await fresh.promise;
  assert.equal(count, 0);
  assert.deepEqual(search.orderedItems.value, []);
});

test("files can precede commands but preserve a deliberate selection by ID", async (t) => {
  const files = Promise.withResolvers();
  const search = setup(t, async () => [app, command], () => files.promise);
  search.query.value = "notes";
  await nextTick();
  const done = search.runSearch();
  await nextTick();
  search.select(1);
  files.resolve([file]);
  await done;
  assert.equal(search.selected.value, 2);
  assert.equal(search.orderedItems.value[2].id, command.id);
});

test("a background refresh preserves a selected file through both batches and reordering", async (t) => {
  const a = item("file", "file:/a/notes.txt");
  const b = item("file", "file:/b/notes.txt");
  const update = Promise.withResolvers();
  let calls = 0;
  const search = setup(t, async () => [app], () => ++calls === 1 ? [a, b] : update.promise);
  search.query.value = "notes";
  await nextTick();
  await search.runSearch();
  search.select(2);
  const current = () => search.orderedItems.value[search.selected.value]?.id;
  const done = search.refreshSearch();
  await nextTick();
  assert.equal(current(), b.id);
  update.resolve([b, a]);
  await done;
  const opened = [];
  search.requestEnter(() => opened.push(current()));
  assert.deepEqual(opened, [b.id]);
  search.query.value = "safari";
  await nextTick();
  await search.runSearch();
  assert.equal(current(), app.id);
});

test("a pending Enter survives index refresh exactly once and ignores obsolete file results", async (t) => {
  const first = Promise.withResolvers();
  const next = Promise.withResolvers();
  let calls = 0;
  const search = setup(t, async () => [], () => ++calls === 1 ? first.promise : next.promise);
  search.scope.value = "files";
  search.query.value = "notes";
  await nextTick();
  const opened = [];
  search.requestEnter(() => opened.push(search.orderedItems.value[search.selected.value].id));
  const done = search.refreshSearch();
  first.resolve([item("file", "old")]);
  await first.promise;
  assert.deepEqual(opened, []);
  next.resolve([file]);
  await done;
  assert.deepEqual(opened, [file.id]);
});

test("opening or reopening clipboard sends one empty clipboard query per show", async (t) => {
  const calls = [];
  const search = setup(t, async (query, scope) => {
    calls.push([query, scope]);
    return [];
  });
  search.query.value = "old";
  await nextTick();
  for (let i = 0; i < 2; i++) {
    search.cancelSearch();
    search.showClipboard();
    await nextTick();
    assert.deepEqual(calls.splice(0), [["", "clipboard"]]);
  }
});

test("leaving for settings discards clipboard results before the next search returns", async (t) => {
  const next = Promise.withResolvers();
  let calls = 0;
  const search = setup(t, async () => ++calls === 1 ? [item("clipboard", "clip:1")] : next.promise);
  search.scope.value = "clipboard";
  await nextTick();
  await nextTick();
  assert.equal(search.orderedItems.value[0].id, "clip:1");
  search.cancelSearch();
  search.refreshSearch();
  assert.equal(calls, 1);
  const done = search.runSearch();
  assert.deepEqual(search.orderedItems.value, []);
  next.resolve([]);
  await done;
  assert.deepEqual(search.orderedItems.value, []);
});

test("a clear completing after return invalidates any pre-clear response", async (t) => {
  const old = Promise.withResolvers();
  let calls = 0;
  const search = setup(t, () => ++calls === 1 ? old.promise : Promise.resolve([]));
  search.scope.value = "clipboard";
  await nextTick();
  await search.onClipboardCleared();
  old.resolve([item("clipboard", "clip:old")]);
  await nextTick();
  assert.deepEqual(search.orderedItems.value, []);
  assert.equal(search.loading.value, false);
});

test("Enter on a visible command cannot be redirected to a late file", async (t) => {
  const files = Promise.withResolvers();
  const search = setup(t, async () => [command], () => files.promise);
  search.query.value = "settings";
  await nextTick();
  const done = search.runSearch();
  await nextTick();
  const acted = [];
  search.requestEnter(() => acted.push(search.orderedItems.value[search.selected.value].id));
  assert.deepEqual(acted, ["settings"]);
  files.resolve([file]);
  await done;
  assert.deepEqual(acted, ["settings"]);
});

test("IME composition cancels queued Enter and ignores obsolete file results", async (t) => {
  const files = Promise.withResolvers();
  const search = setup(t, async () => [], () => files.promise);
  search.query.value = "wen";
  await nextTick();
  const done = search.runSearch();
  await nextTick();
  let count = 0;
  search.requestEnter(() => count++);
  search.onCompositionStart();
  search.requestEnter(() => count++);
  files.resolve([file]);
  await done;
  assert.equal(count, 0);
  assert.deepEqual(search.orderedItems.value, []);
});

test("files-only Enter waits for results, command prefixes skip Spotlight", async (t) => {
  let calls = 0;
  const search = setup(t, async () => [command], async () => { calls++; return [file]; });
  search.scope.value = "files";
  search.query.value = "note";
  await nextTick();
  const actions = [];
  const activate = () => actions.push(search.orderedItems.value[0].id);
  search.requestEnter(activate);
  await nextTick();
  assert.deepEqual(actions, ["notes"]);
  search.query.value = "＞ 设置";
  await nextTick();
  search.requestEnter(activate);
  await nextTick();
  assert.deepEqual(actions, ["notes", "settings"]);
  assert.equal(calls, 1);
});

test("row cap, section offsets and keyboard order use the same result list", () => {
  const plugin = { ...item("plugin", "format", 900), matchType: "json" };
  const files = Array.from({ length: 33 }, (_, i) => item("file", "file" + i, 500 - i));
  const results = groupResults([command, ...files, plugin, app]);
  assert.equal(results.ordered.length, 31);
  assert.deepEqual(results.sections.map(s => [s.title, s.offset]), [
    ["推荐插件", 1], ["文件", 2], ["命令", 30],
  ]);
  assert.equal(results.ordered[0].id, app.id);
  assert.equal(results.ordered.at(-1).id, command.id);
});

test("a selected clipboard entry survives the combined row cap", () => {
  const clips = Array.from({ length: 8 }, (_, i) => item("clipboard", "clip" + i, 450 - i));
  const files = Array.from({ length: 24 }, (_, i) => item("file", "file" + i));
  const results = groupResults([...clips, ...files], "clip7");
  assert.equal(results.ordered.length, 30);
  assert.equal(results.ordered.at(-1).id, "clip7");
  assert.equal(new Set(results.ordered.map((row) => row.id)).size, 30);
});

test("plugin launch only carries input when a content match survives grouping", () => {
  const plugin = item("plugin", "plugin:com.tao.stock-monitor");
  const { ordered } = groupResults([{ ...plugin, matchType: "regex" }]);
  assert.deepEqual(pluginLaunchInput(ordered[0], " BTC "), {
    pluginId: "com.tao.stock-monitor",
    initialQuery: "BTC",
    matchType: "regex",
  });
  assert.deepEqual(pluginLaunchInput(plugin, "sol"), {
    pluginId: "com.tao.stock-monitor",
    initialQuery: "",
    matchType: null,
  });
});
