import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import {
  downsampleSeries,
  fetchBatchQuotes,
  fetchStockTrend,
  formatLargeNumber,
  formatVolume,
  getMarketTradingStatus,
  normalizeEastmoneySuggestItem,
  normalizeSearchInput,
  parseBinance24hrTickers,
  parseCoinGeckoSearch,
  parseEastmoneyBatchQuotes,
  parseTencentQuotes,
  parseTencentSmartbox,
  priceDecimals,
  searchLocalCatalog,
  searchStocks,
} from "../../../plugins/examples/stock-monitor/api.mjs";

test("normalizes prefixed and suffixed stock search queries across CN, HK, and US", () => {
  assert.deepEqual(normalizeSearchInput("sh600519"), {
    keyword: "600519",
    hintedMarket: "CN",
  });
  assert.deepEqual(normalizeSearchInput("002594.SZ"), {
    keyword: "002594",
    hintedMarket: "CN",
  });
  assert.deepEqual(normalizeSearchInput("700.hk"), {
    keyword: "00700",
    hintedMarket: "HK",
  });
  assert.deepEqual(normalizeSearchInput("$nvda"), {
    keyword: "NVDA",
    hintedMarket: "US",
  });
  assert.deepEqual(normalizeSearchInput("AAPL.US"), {
    keyword: "AAPL",
    hintedMarket: "US",
  });
  assert.deepEqual(normalizeSearchInput("btc/usdt"), {
    keyword: "BTC",
    hintedMarket: "CRYPTO",
  });
  assert.deepEqual(normalizeSearchInput("$eth"), {
    keyword: "ETH",
    hintedMarket: "CRYPTO",
  });
});

test("bilingual local catalog matches Chinese names, English brands, codes, and pinyin", () => {
  assert.equal(searchLocalCatalog("茅台")[0]?.id, "sh600519");
  assert.equal(searchLocalCatalog("Moutai")[0]?.id, "sh600519");
  assert.equal(searchLocalCatalog("gzmt")[0]?.id, "sh600519");
  assert.equal(searchLocalCatalog("Tencent", "HK")[0]?.id, "hk00700");
  assert.equal(searchLocalCatalog("NVIDIA")[0]?.id, "usNVDA");
  assert.equal(searchLocalCatalog("比特币")[0]?.id, "crypto_BTC");
  assert.equal(searchLocalCatalog("Ethereum", "CRYPTO")[0]?.id, "crypto_ETH");
  assert.equal(searchLocalCatalog("00700", "CN").length, 0);
});

test("normalizes Eastmoney suggest items and filters non-equity instruments", () => {
  const cn = normalizeEastmoneySuggestItem({
    Code: "600519",
    Name: "贵州茅台",
    MktNum: "1",
    QuoteID: "1.600519",
    SecurityTypeName: "沪A",
    Classify: "AStock",
    PinYin: "GZMT",
  });
  assert.equal(cn?.id, "sh600519");
  assert.equal(cn?.symbol, "600519.SH");
  assert.equal(cn?.currency, "¥");

  const hk = normalizeEastmoneySuggestItem({
    Code: "700",
    Name: "腾讯控股",
    MktNum: "116",
    SecurityTypeName: "港股",
    Classify: "HK",
  });
  assert.equal(hk?.id, "hk00700");
  assert.equal(hk?.code, "00700");
  assert.equal(hk?.currency, "HK$");

  const us = normalizeEastmoneySuggestItem({
    Code: "BRK_B",
    Name: "伯克希尔-B",
    MktNum: "106",
    SecurityTypeName: "美股",
    Classify: "UsStock",
  });
  assert.equal(us?.id, "usBRK.B");
  assert.equal(us?.code, "BRK.B");
  assert.equal(us?.secid, "106.BRK_B");
  assert.equal(us?.currency, "$");

  const bond = normalizeEastmoneySuggestItem({
    Code: "113050",
    Name: "南银转债",
    MktNum: "1",
    SecurityTypeName: "可转债",
  });
  assert.equal(bond, null);
});

test("decodes Tencent Smartbox unicode escapes across CN, HK, and US", () => {
  const payload =
    'v_hint="sh~600519~\\u8d35\\u5dde\\u8305\\u53f0~gzmt~GP-A^hk~00700~\\u817e\\u8baf\\u63a7\\u80a1~txkg~GP^us~ORCL.N~\\u7532\\u9aa8\\u6587~jgw~GP";';
  const parsed = parseTencentSmartbox(payload);
  assert.equal(parsed.length, 3);
  assert.equal(parsed[0].id, "sh600519");
  assert.equal(parsed[0].name, "贵州茅台");
  assert.equal(parsed[1].id, "hk00700");
  assert.equal(parsed[1].name, "腾讯控股");
  assert.equal(parsed[2].id, "usORCL");
  assert.equal(parsed[2].code, "ORCL");
  assert.equal(parsed[2].name, "甲骨文");
});

test("searchStocks merges remote Eastmoney results and falls back to Tencent Smartbox", async () => {
  const calls = [];
  const mockFetch = async (url) => {
    calls.push(url);
    if (url.includes("searchapi.eastmoney.com")) {
      return { ok: false, status: 503, body: "", json: () => ({}) };
    }
    return {
      ok: true,
      status: 200,
      body: 'v_hint="us~CRM.N~\\u8d5b\\u5bcc\\u65f6~sfs~GP";',
      json: () => ({}),
    };
  };

  const results = await searchStocks(mockFetch, "CRM", "US");
  assert.ok(calls.some((u) => u.includes("smartbox.gtimg.cn")));
  assert.equal(results[0]?.id, "usCRM");
  assert.equal(results[0]?.name, "赛富时");
});

test("parses Eastmoney batch quotes including pre-open '-' fallback and resolves unknown US secids", async () => {
  const parsed = parseEastmoneyBatchQuotes({
    data: {
      diff: [
        {
          f12: "600519",
          f13: 1,
          f14: "贵州茅台",
          f2: "-",
          f3: "-",
          f4: "-",
          f15: "-",
          f16: "-",
          f17: "-",
          f18: 1530.5,
          f20: 1920000000000,
        },
      ],
    },
  });
  const moutai = parsed.get("1.600519");
  assert.equal(moutai?.price, 1530.5);
  assert.equal(moutai?.diff, 0);
  assert.equal(moutai?.pct, 0);

  // Batch quote failover + US secid resolution
  const mockFetch = async (url) => {
    if (url.includes("push2.eastmoney.com")) {
      return {
        ok: true,
        status: 200,
        body: "",
        json: () => ({
          data: {
            diff: [
              {
                f12: "ORCL",
                f13: 106,
                f14: "甲骨文",
                f2: 178.4,
                f3: 2.35,
                f4: 4.1,
                f5: 9500000,
                f6: 1690000000,
                f8: 0.34,
                f15: 180.0,
                f16: 175.2,
                f17: 175.8,
                f18: 174.3,
                f20: 495000000000,
              },
            ],
          },
        }),
      };
    }
    // Missing HK quote filled by Tencent fallback
    const fields = new Array(48).fill("0");
    fields[1] = "腾讯控股";
    fields[2] = "00700";
    fields[3] = "418.60";
    fields[4] = "411.00";
    fields[5] = "413.20";
    fields[6] = "18420000";
    fields[31] = "7.60";
    fields[32] = "1.85";
    fields[33] = "420.40";
    fields[34] = "412.00";
    fields[37] = "768000";
    fields[38] = "0.20";
    fields[45] = "38800";
    return {
      ok: true,
      status: 200,
      body: `v_hk00700="${fields.join("~")}";`,
      json: () => ({}),
    };
  };

  const { quotes, resolvedSecids } = await fetchBatchQuotes(
    mockFetch,
    [
      { id: "usORCL", market: "US", code: "ORCL", secid: "", tencentCode: "usORCL" },
      { id: "hk00700", market: "HK", code: "00700", secid: "116.00700", tencentCode: "hk00700" },
    ],
    false,
  );

  assert.equal(resolvedSecids.get("usORCL"), "106.ORCL");
  assert.equal(quotes.get("usORCL")?.price, 178.4);
  assert.equal(quotes.get("hk00700")?.price, 418.6);
  assert.equal(quotes.get("hk00700")?.pct, 1.85);
  assert.equal(parseTencentQuotes("").size, 0);
});

test("fetches trend data with automatic fallback and formats financial numbers", async () => {
  const mockFetch = async (url) => {
    if (url.includes("eastmoney.com")) {
      return { ok: false, status: 500, body: "", json: () => ({}) };
    }
    return {
      ok: true,
      status: 200,
      body: "",
      json: () => ({
        data: {
          sh600519: {
            data: {
              data: ["0930 1536.00 120", "1030 1552.40 340", "1130 1568.00 560"],
            },
            qt: {
              sh600519: ["1", "贵州茅台", "600519", "1568.00", "1530.50"],
            },
          },
        },
      }),
    };
  };

  const trend = await fetchStockTrend(
    mockFetch,
    { id: "sh600519", market: "CN", secid: "1.600519", tencentCode: "sh600519" },
    "1D",
  );
  assert.equal(trend?.prevClose, 1530.5);
  assert.equal(trend?.points.length, 3);
  assert.equal(trend?.points[0].label, "09:30");

  const dense = Array.from({ length: 120 }, (_, i) => ({ label: String(i), price: 100 + i }));
  const sampled = downsampleSeries(dense, 24);
  assert.equal(sampled.length, 24);
  assert.equal(sampled[0].price, 100);
  assert.equal(sampled[23].price, 219);

  assert.equal(priceDecimals({ market: "CN", code: "510300" }, 3.942), 3);
  assert.equal(priceDecimals({ market: "CN", code: "600519" }, 1568), 2);
  assert.equal(formatLargeNumber(1.97e12), "1.97万亿");
  assert.equal(formatVolume(34200, "CN"), "3.4万手");

  // Trading status on a Monday during Shanghai morning trading (02:00 UTC = 10:00 CST)
  const monMorningUtc = new Date("2026-12-14T02:00:00Z");
  assert.equal(getMarketTradingStatus("CN", monMorningUtc).kind, "live");
  const sundayUtc = new Date("2026-12-13T02:00:00Z");
  assert.equal(getMarketTradingStatus("US", sundayUtc).kind, "closed");
  assert.equal(getMarketTradingStatus("CRYPTO", sundayUtc).kind, "live");
});

test("supports cryptocurrency search, Binance + CoinGecko quote failover, and 24H klines", async () => {
  const cgCoins = parseCoinGeckoSearch({
    coins: [
      { id: "tether", name: "Tether", symbol: "USDT" },
      { id: "hyperliquid", name: "Hyperliquid", symbol: "HYPE" },
      { id: "wrapped-hype", name: "Wrapped HYPE", symbol: "HYPE" },
    ],
  });
  assert.equal(cgCoins.length, 1);
  assert.equal(cgCoins[0].id, "crypto_HYPE");
  assert.equal(cgCoins[0].symbol, "HYPE/USDT");

  // Direct Binance symbol fallback when CoinGecko fails
  const probeResults = await searchStocks(
    async (url) => {
      if (url.includes("coingecko.com")) {
        return { ok: false, status: 429, body: "", json: () => ({}) };
      }
      if (url.includes("data-api.binance.vision/api/v3/ticker/24hr?symbol=WIFUSDT")) {
        return {
          ok: true,
          status: 200,
          body: "",
          json: () => ({ symbol: "WIFUSDT", lastPrice: "2.4500" }),
        };
      }
      return { ok: false, status: 404, body: "", json: () => ({}) };
    },
    "WIF",
    "CRYPTO",
  );
  assert.equal(probeResults[0]?.id, "crypto_WIF");

  // Batch quote isolation when one crypto token is CoinGecko-only (400 on Binance batch)
  const { quotes } = await fetchBatchQuotes(
    async (url) => {
      if (url.includes("symbols=")) {
        return { ok: false, status: 400, body: "", json: () => ({ code: -1121 }) };
      }
      if (url.includes("symbol=BTCUSDT")) {
        return {
          ok: true,
          status: 200,
          body: "",
          json: () => ({
            symbol: "BTCUSDT",
            lastPrice: "104280.50",
            openPrice: "101588.00",
            highPrice: "105120.00",
            lowPrice: "100940.00",
            priceChange: "2692.50",
            priceChangePercent: "2.65",
            volume: "24100.5",
            quoteVolume: "2510000000",
          }),
        };
      }
      if (url.includes("symbol=HYPEUSDT")) {
        return { ok: false, status: 400, body: "", json: () => ({ code: -1121 }) };
      }
      if (url.includes("api.coingecko.com/api/v3/coins/markets")) {
        return {
          ok: true,
          status: 200,
          body: "",
          json: () => [
            {
              id: "hyperliquid",
              name: "Hyperliquid",
              current_price: 28.45,
              high_24h: 29.8,
              low_24h: 26.1,
              price_change_24h: 1.95,
              price_change_percentage_24h: 7.36,
              total_volume: 420000000,
              market_cap: 9500000000,
            },
          ],
        };
      }
      return { ok: false, status: 500, body: "", json: () => ({}) };
    },
    [
      { id: "crypto_BTC", market: "CRYPTO", code: "BTC", binancePair: "BTCUSDT", cgId: "bitcoin" },
      { id: "crypto_HYPE", market: "CRYPTO", code: "HYPE", binancePair: "HYPEUSDT", cgId: "hyperliquid" },
    ],
    false,
  );

  assert.equal(quotes.get("crypto_BTC")?.price, 104280.5);
  assert.equal(quotes.get("crypto_HYPE")?.price, 28.45);
  assert.equal(quotes.get("crypto_HYPE")?.mktCap, 9500000000);
  assert.equal(parseBinance24hrTickers({}).size, 0);

  // Adaptive crypto decimal places & volume formatting
  assert.equal(priceDecimals({ market: "CRYPTO", code: "BTC" }, 104280.5), 2);
  assert.equal(priceDecimals({ market: "CRYPTO", code: "DOGE" }, 0.3842), 4);
  assert.equal(priceDecimals({ market: "CRYPTO", code: "PEPE" }, 0.00002138), 8);
  assert.equal(formatVolume(24100, "CRYPTO", "BTC"), "2.4万 BTC");

  // Crypto 24H trend via Binance klines
  const cryptoTrend = await fetchStockTrend(
    async () => ({
      ok: true,
      status: 200,
      body: "",
      json: () => [
        [1734480000000, "101500.0", "102200.0", "101200.0", "102100.0"],
        [1734483600000, "102100.0", "104500.0", "102000.0", "104280.5"],
      ],
    }),
    { id: "crypto_BTC", market: "CRYPTO", code: "BTC", binancePair: "BTCUSDT", cgId: "bitcoin" },
    "1D",
  );
  assert.equal(cryptoTrend?.prevClose, 101500);
  assert.equal(cryptoTrend?.points.length, 2);
});

test("interprets the same ticker inputs as the launcher", () => {
  const cases = JSON.parse(readFileSync(new URL("./stockQueries.json", import.meta.url), "utf8"));
  for (const [input, keyword, hintedMarket] of cases) {
    assert.deepEqual(normalizeSearchInput(input), { keyword, hintedMarket }, input);
  }
});

test("daily candles never substitute for intraday or five-day trends", async () => {
  const stock = { market: "US", secid: "105.ABC", tencentCode: "usABC" };
  const urls = [];
  const fetch = async (url) => {
    urls.push(url);
    if (url.includes("eastmoney.com")) return { ok: false };
    const day = [["2026-12-10", 5, 6], ["2026-12-11", 7, 9]];
    return { ok: true, json: () => ({ data: { usABC: { day } } }) };
  };
  for (const range of ["1D", "5D"]) {
    assert.equal(await fetchStockTrend(fetch, stock, range), null);
  }
  assert.ok(!urls.some((url) => url.includes("fqkline")));
  assert.equal((await fetchStockTrend(fetch, stock, "1M")).points.length, 2);
});

test("stablecoin cashtags use USD quotes and stay out of equity searches", async () => {
  const urls = [];
  const fetch = async (url) => {
    urls.push(new URL(url));
    return { ok: false };
  };
  for (const code of ["USDT", "BUSD"]) {
    const [stock] = await searchStocks(fetch, "$" + code);
    assert.equal(stock.id, "crypto_" + code);
    assert.equal(stock.symbol, code + "/USD");
    await fetchBatchQuotes(fetch, [stock], false);
    await fetchStockTrend(fetch, stock, "1D");
    assert.ok(urls.some((url) => url.searchParams.get("ids") === stock.cgId));
  }
  assert.ok(urls.every((url) => url.hostname === "api.coingecko.com"));
});
