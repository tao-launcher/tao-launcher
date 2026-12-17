import assert from "node:assert/strict";
import test from "node:test";
import { effectScope } from "vue";
import { useStoreCatalog } from "../src/lib/storeCatalog.ts";

function catalog(url, id, warning = null) {
  return {
    registryUrl: url,
    defaultRegistryUrl: "default",
    updatedAt: warning ? null : "2026-12-01",
    fromCache: !warning,
    items: [{ id }],
    warning,
  };
}

function setup(t, fetchCatalog, saveSource = async (url) => url) {
  const scope = effectScope();
  t.after(() => scope.stop());
  const messages = [];
  const store = scope.run(() =>
    useStoreCatalog(fetchCatalog, saveSource, (message) => messages.push(message)),
  );
  return { ...store, messages };
}

test("switching registries clears stale cards even if the new request fails", async (t) => {
  const pending = Promise.withResolvers();
  const store = setup(t, async (force) =>
    force ? pending.promise : catalog("old", "old-item"),
  );
  await store.loadCatalog();
  store.showSourceEditor.value = true;
  store.sourceInput.value = "  new  ";
  const saving = store.saveRegistrySource();
  await Promise.resolve();
  assert.equal(store.registryUrl.value, "new");
  assert.deepEqual(store.items.value, []);
  assert.equal(store.updatedAt.value, null);
  assert.equal(store.fromCache.value, false);
  pending.reject(new Error("offline"));
  await saving;
  assert.deepEqual(store.items.value, []);
  assert.match(store.errorMessage.value, /offline/);
  assert.equal(store.savingSource.value, false);
  assert.equal(store.loading.value, false);
});

test("a late response cannot replace the new source or its offline items", async (t) => {
  const old = Promise.withResolvers();
  const store = setup(t, async (force) =>
    force ? catalog("new", "local", "offline") : old.promise,
  );
  const first = store.loadCatalog();
  store.sourceInput.value = "new";
  await store.saveRegistrySource();
  old.resolve(catalog("old", "old-item"));
  await first;
  assert.equal(store.registryUrl.value, "new");
  assert.deepEqual(store.items.value, [{ id: "local" }]);
  assert.equal(store.errorMessage.value, "offline");
  assert.deepEqual(store.messages, []);
});

test("catalog refresh and failed validation leave a source draft intact", async (t) => {
  const store = setup(t, async () => catalog("old", "original"), async () => {
    throw new Error("invalid URL");
  });
  store.showSourceEditor.value = true;
  store.sourceInput.value = "draft";
  await store.loadCatalog();
  await store.saveRegistrySource();
  assert.equal(store.sourceInput.value, "draft");
  assert.equal(store.registryUrl.value, "old");
  assert.equal(store.showSourceEditor.value, true);
  assert.deepEqual(store.items.value, [{ id: "original" }]);
  assert.match(store.errorMessage.value, /invalid URL/);
});
