import assert from "node:assert/strict";
import test from "node:test";
import { tao } from "../../../plugins/examples/stock-monitor/sdk.js";
import { BILINGUAL_CATALOG } from "../../../plugins/examples/stock-monitor/api.mjs";

const flush = () => new Promise((resolve) => setImmediate(resolve));
const click = (dataset) => ({ target: { closest: () => ({ dataset }) } });
const trend = {
  ok: true,
  json: () => ({ data: { trends: ["09:30,10,10", "09:31,12,12"] } }),
};

async function mountMonitor(t, watchlist, fetch) {
  const nodes = new Map();
  function node(id) {
    if (!nodes.has(id)) {
      nodes.set(id, {
        classList: { add() {}, remove() {}, toggle() {} },
        addEventListener(event, handler) { this[event] = handler; },
        value: "",
        writes: 0,
        get innerHTML() { return this.html ?? ""; },
        set innerHTML(html) { this.html = html; this.writes++; },
      });
    }
    return nodes.get(id);
  }
  globalThis.document = {
    getElementById: node,
    querySelectorAll: () => [],
    addEventListener() {},
  };
  globalThis.window = node("window");
  window.getSelection = () => "";
  t.after(() => {
    delete globalThis.window;
    delete globalThis.document;
  });
  const [stock] = watchlist;
  const saved = {
    watchlist_v1: watchlist,
    prefs_v1: { selectedId: stock.id, sortMode: "custom", layoutMode: "split" },
    quote_cache_v1: { [stock.id]: { p: 12, o: 11, l: 9, h: 13 } },
  };
  let poll;
  t.mock.method(globalThis, "setInterval", (callback) => {
    poll = callback;
    return 1;
  });
  t.mock.method(tao, "ready", async () => ({}));
  t.mock.method(tao.storage, "getJSON", async (key) => saved[key]);
  const save = t.mock.method(tao.storage, "setJSON", async () => {});
  const copy = t.mock.method(tao.clipboard, "writeText", async () => {});
  t.mock.method(tao.ui, "toast", async () => {});
  t.mock.method(tao.http, "fetch", fetch);
  // Each test needs a fresh instance of the plugin's module-level state.
  const entry = new URL("../../../plugins/examples/stock-monitor/app.js", import.meta.url);
  entry.searchParams.set("test", t.name);
  await import(entry.href);
  await flush();
  return { node, save, copy, poll };
}

test("a shared trend updates one cell and the detail chart without rebuilding the list", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: Date.parse("2026-12-14T14:29:00Z") });
  const clock = t.mock.method(Intl.DateTimeFormat.prototype, "formatToParts");
  const stock = BILINGUAL_CATALOG.find((s) => s.id === "usAAPL");
  const stocks = Array.from({ length: 120 }, (_, i) => ({
    ...stock, id: "us" + i, secid: "105.S" + i,
  }));
  const pending = Promise.withResolvers();
  const { node, poll } = await mountMonitor(t, stocks, async (url) => {
    if (url.includes("/trends2/") && url.includes("secid=105.S0&")) return pending.promise;
    return { ok: false };
  });
  const list = node("watchlist-scroll");
  const detail = node("detail-pane");
  assert.equal(list.writes, 1);
  assert.equal(clock.mock.callCount(), 1, "the entire market shares one clock reading");
  assert.match(list.innerHTML, /id="spark-us0"/);
  assert.match(detail.innerHTML, /美股盘前/);
  pending.resolve(trend);
  await flush();
  assert.equal(list.writes, 1);
  assert.equal(detail.writes, 2);
  assert.equal(node("spark-us0").writes, 1);
  assert.match(node("spark-us0").innerHTML, /<polyline/);
  assert.match(detail.innerHTML, /chart-crosshair/);

  poll();
  await flush();
  assert.equal(list.writes, 1, "a failed poll has no visible price changes");
  t.mock.timers.tick(60_000);
  poll();
  await flush();
  assert.equal(list.writes, 2);
  assert.match(detail.innerHTML, /交易中/);
});

test("trend requests follow the selected period and shortcuts only act on visible stocks", async (t) => {
  const stock = BILINGUAL_CATALOG.find((s) => s.id === "usAAPL");
  const intraday = Promise.withResolvers();
  const fiveDay = Promise.withResolvers();
  let intradayRequests = 0;
  const { node, save, copy } = await mountMonitor(t, [stock], async (url) => {
    if (url.includes("/trends2/") && url.includes("ndays=5")) return fiveDay.promise;
    if (url.includes("/trends2/") && url.includes("ndays=1")) {
      return ++intradayRequests === 1 ? intraday.promise : trend;
    }
    return { ok: false };
  });
  assert.equal(intradayRequests, 1, "detail and sparkline should share the pending request");

  const detail = node("detail-pane");
  const list = node("watchlist-scroll");
  assert.match(list.innerHTML, /usAAPL/);
  assert.doesNotMatch(list.innerHTML, /<polyline/);
  detail.click(click({ range: "5D" }));
  intraday.resolve({ ok: false });
  await flush();
  assert.match(detail.innerHTML, /暂无走势/);
  assert.doesNotMatch(detail.innerHTML, /chart-crosshair|<polyline/);

  detail.click(click({ range: "1D" }));
  await flush();
  assert.equal(intradayRequests, 2, "failed requests must be retryable");
  assert.match(node("spark-usAAPL").innerHTML, /<polyline/);
  assert.match(detail.innerHTML, /chart-crosshair/);
  const writes = detail.writes;
  fiveDay.resolve(trend);
  await flush();
  assert.equal(detail.writes, writes, "a late 5D response must not replace the 1D chart");
  detail.click(click({ range: "5D" }));
  assert.match(detail.innerHTML, /chart-crosshair/);
  detail.click(click({ range: "1D" }));
  assert.equal(intradayRequests, 2, "switching back should reuse the fresh series");

  node("market-tabs").click(click({ market: "HK" }));
  assert.match(list.innerHTML, /当前市场分组暂无/);
  assert.equal(detail.innerHTML, "");
  for (const key of ["Backspace", "Delete", "c"]) {
    window.keydown({ key, metaKey: key === "c", preventDefault() {} });
  }
  assert.equal(save.mock.callCount(), 0);
  assert.equal(copy.mock.callCount(), 0);
  node("market-tabs").click(click({ market: "US" }));
  assert.match(list.innerHTML, /usAAPL/);
  window.keydown({ key: "Delete", preventDefault() {} });
  assert.equal(list.innerHTML, "");
  assert.ok(save.mock.callCount() > 0);
});

test("unavailable history for the first batch does not starve later stocks", async (t) => {
  const stocks = BILINGUAL_CATALOG.filter((s) => s.market === "US" && s.secid).slice(0, 9);
  const requested = new Set();
  const { poll } = await mountMonitor(t, stocks, async (url) => {
    if (url.includes("/trends2/")) requested.add(new URL(url).searchParams.get("secid"));
    return { ok: false };
  });
  assert.equal(requested.size, 8);
  poll();
  await flush();
  assert.ok(requested.has(stocks[8].secid));
});
