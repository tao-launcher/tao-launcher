import assert from "node:assert/strict";
import test from "node:test";
import { createPanelResizer } from "../src/lib/panelHeight.ts";

test("opening a plugin supersedes pending search measurements", async () => {
  const searchResize = Promise.withResolvers();
  const heights = [];
  const resize = createPanelResizer(async (height) => {
    heights.push(height);
    if (height === 188) await searchResize.promise;
  });

  const finished = resize(188);
  void resize(252);
  void resize(580);
  assert.deepEqual(heights, [188]);
  searchResize.resolve();
  await finished;
  await resize(580);
  assert.deepEqual(heights, [188, 580]);
});

test("returning to search restores its height even during a plugin resize", async () => {
  const pluginResize = Promise.withResolvers();
  const heights = [];
  const resize = createPanelResizer(async (height) => {
    heights.push(height);
    if (height === 580) await pluginResize.promise;
  });

  await resize(188);
  const finished = resize(580);
  void resize(620);
  void resize(188);
  pluginResize.resolve();
  await finished;
  assert.deepEqual(heights, [188, 580, 188]);
});

test("failed window updates do not poison the height cache", async () => {
  const heights = [];
  const resize = createPanelResizer(async (height) => {
    heights.push(height);
    if (heights.length === 1) throw new Error("window not ready");
  });
  await resize(580);
  await resize(580);
  await resize(580);
  assert.deepEqual(heights, [580, 580]);
});
