import { tao } from "./sdk.js";
import {
  BILINGUAL_CATALOG,
  CORE_INDICES,
  QUICK_PICK_IDS,
  currencyForMarket,
  downsampleSeries,
  fetchBatchQuotes,
  fetchStockTrend,
  formatLargeNumber,
  formatVolume,
  getMarketTradingStatus,
  priceDecimals,
  searchLocalCatalog,
  searchStocks,
} from "./api.mjs";

const STORAGE_WATCHLIST_KEY = "watchlist_v1";
const STORAGE_PREFS_KEY = "prefs_v1";
const STORAGE_CACHE_KEY = "quote_cache_v1";
const MAX_WATCHLIST_SIZE = 120;
const POLL_INTERVAL_MS = 3_000;
const SPARKLINE_TTL_MS = 60_000;

const STARTER_PORTFOLIO_IDS = [
  "sh600519",
  "sz300750",
  "hk00700",
  "usNVDA",
  "usAAPL",
  "crypto_BTC",
  "crypto_ETH",
  "crypto_SOL",
];

// DOM References
const searchInput = document.getElementById("search-input");
const searchKbd = document.getElementById("search-kbd");
const searchClear = document.getElementById("search-clear");
const searchPopover = document.getElementById("search-popover");
const searchResultsList = document.getElementById("search-results-list");
const indicesStrip = document.getElementById("indices-strip");
const mainStage = document.getElementById("main-stage");
const watchlistScroll = document.getElementById("watchlist-scroll");
const detailPane = document.getElementById("detail-pane");
const quickPicksEl = document.getElementById("quick-picks");
const liveDot = document.getElementById("live-dot");
const liveStatusText = document.getElementById("live-status-text");
const refreshIcon = document.getElementById("refresh-icon");

// Runtime State
let watchlist = []; // Array of StockMetadata & { pinned?: boolean }
let quotesById = new Map(); // id -> QuoteData
let sparklinesById = new Map(); // id -> { points: [{label, price}], prevClose, fetchedAt }
let detailTrendCache = new Map(); // `${id}:${range}` -> { points, prevClose, fetchedAt }
let tickFlashById = new Map(); // id -> "tick-up" | "tick-down"

let selectedId = "";
let marketFilter = "ALL"; // "ALL" | "CN" | "HK" | "US"
let searchScope = "ALL";
let sortMode = "custom"; // "custom" | "pct-desc" | "pct-asc"
let colorMode = "red-up"; // "red-up" | "green-up" | "mono"
let layoutMode = "split"; // "split" | "table"
let badgeMetric = "pct"; // "pct" | "amt"
let chartRange = "1D"; // "1D" | "5D" | "1M"

let searchOpen = false;
let searchResults = [];
let searchQuotesById = new Map();
let searchActiveIndex = 0;
let searchLoading = false;
let searchSeq = 0;
let searchDebounceTimer = null;

let quoteFetchInFlight = false;
let sparklineQueueRunning = false;
let pollTimer = null;
let cacheSaveTimer = null;

const httpFetch = (url) => tao.http.fetch(url);

function escapeHtml(raw) {
  return String(raw ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function highlightMatch(rawText, rawQuery) {
  const text = String(rawText ?? "");
  const q = String(rawQuery ?? "").trim();
  if (!q) return escapeHtml(text);
  const idx = text.toLowerCase().indexOf(q.toLowerCase());
  if (idx === -1) return escapeHtml(text);
  return (
    escapeHtml(text.slice(0, idx)) +
    `<mark>${escapeHtml(text.slice(idx, idx + q.length))}</mark>` +
    escapeHtml(text.slice(idx + q.length))
  );
}

function formatSigned(val, decimals = 2, suffix = "") {
  if (typeof val !== "number" || !Number.isFinite(val)) return "—";
  const sign = val > 0.00005 ? "+" : "";
  return `${sign}${val.toFixed(decimals)}${suffix}`;
}

function formatPrice(stock, val) {
  if (typeof val !== "number" || !Number.isFinite(val) || val <= 0) return "—";
  return val.toFixed(priceDecimals(stock, val));
}

function dirClass(val) {
  if (typeof val !== "number" || !Number.isFinite(val)) return "flat";
  if (val > 0.00005) return "up";
  if (val < -0.00005) return "down";
  return "flat";
}

function textDirClass(val) {
  if (typeof val !== "number" || !Number.isFinite(val)) return "is-flat";
  if (val > 0.00005) return "is-up";
  if (val < -0.00005) return "is-down";
  return "is-flat";
}

function mktBadgeClass(market) {
  if (market === "CN") return "mkt-cn";
  if (market === "HK") return "mkt-hk";
  if (market === "CRYPTO") return "mkt-crypto";
  return "mkt-us";
}

function syncEscapeBehavior() {
  const interceptEsc =
    searchOpen || (document.activeElement === searchInput && searchInput.value.length > 0);
  tao.ui.setEscapeAutoClose(!interceptEsc);
}

function setSearchOpen(open) {
  searchOpen = open;
  searchPopover.hidden = !open;
  syncEscapeBehavior();
}

function applyColorMode(mode, persist = true) {
  colorMode = mode;
  if (mode === "green-up") {
    document.documentElement.setAttribute("data-color-mode", "green-up");
  } else if (mode === "mono") {
    document.documentElement.setAttribute("data-color-mode", "mono");
  } else {
    colorMode = "red-up";
    document.documentElement.removeAttribute("data-color-mode");
  }
  const labels = { "red-up": "红涨", "green-up": "绿涨", mono: "单色" };
  document.getElementById("color-label").textContent = labels[colorMode];
  if (persist) void savePrefs();
}

function applyLayoutMode(mode, persist = true) {
  layoutMode = mode === "table" ? "table" : "split";
  document.getElementById("layout-label").textContent =
    layoutMode === "split" ? "分栏" : "列表";
  renderWatchlist();
  if (persist) void savePrefs();
}

function applySortMode(mode, persist = true) {
  sortMode = mode;
  const labels = {
    custom: "自选序",
    "pct-desc": "涨幅↓",
    "pct-asc": "跌幅↑",
  };
  document.getElementById("sort-label").textContent = labels[sortMode] || "自选序";
  renderWatchlist();
  if (persist) void savePrefs();
}

// ---------- Persistence ----------
async function saveWatchlist() {
  const payload = watchlist.map((item) => ({
    id: item.id,
    market: item.market,
    exchange: item.exchange,
    code: item.code,
    symbol: item.symbol,
    secid: item.secid || "",
    tencentCode: item.tencentCode || "",
    binancePair: item.binancePair || "",
    cgId: item.cgId || "",
    name: item.name,
    enName: item.enName || "",
    pinyin: item.pinyin || "",
    pinned: Boolean(item.pinned),
  }));
  try {
    await tao.storage.setJSON(STORAGE_WATCHLIST_KEY, payload);
  } catch {
    // Ignore transient storage errors
  }
}

async function savePrefs() {
  try {
    await tao.storage.setJSON(STORAGE_PREFS_KEY, {
      layoutMode,
      colorMode,
      badgeMetric,
      sortMode,
      selectedId,
    });
  } catch {
    // Ignore
  }
}

function scheduleQuoteCacheSave() {
  clearTimeout(cacheSaveTimer);
  cacheSaveTimer = setTimeout(() => {
    const compact = {};
    const keepIds = new Set([
      ...watchlist.map((s) => s.id),
      ...CORE_INDICES.map((i) => i.id),
    ]);
    for (const id of keepIds) {
      const q = quotesById.get(id);
      if (!q || !q.price) continue;
      compact[id] = {
        p: q.price,
        pc: q.prevClose,
        o: q.open,
        h: q.high,
        l: q.low,
        d: q.diff,
        pct: q.pct,
        v: q.volume,
        t: q.turnover,
        tr: q.turnoverRate,
        mc: q.mktCap,
      };
    }
    void tao.storage.setJSON(STORAGE_CACHE_KEY, compact).catch(() => {});
  }, 600);
}

async function restoreState() {
  try {
    const [savedList, savedPrefs, savedCache] = await Promise.all([
      tao.storage.getJSON(STORAGE_WATCHLIST_KEY),
      tao.storage.getJSON(STORAGE_PREFS_KEY),
      tao.storage.getJSON(STORAGE_CACHE_KEY),
    ]);

    if (Array.isArray(savedList)) {
      watchlist = savedList
        .filter((item) => item && typeof item.id === "string" && item.code)
        .map((item) => ({
          ...item,
          currency: currencyForMarket(item.market),
          pinned: Boolean(item.pinned),
        }));
    }

    if (savedPrefs && typeof savedPrefs === "object") {
      if (savedPrefs.selectedId) selectedId = String(savedPrefs.selectedId);
      if (savedPrefs.badgeMetric === "amt") badgeMetric = "amt";
      if (savedPrefs.colorMode) applyColorMode(savedPrefs.colorMode, false);
      if (savedPrefs.sortMode) applySortMode(savedPrefs.sortMode, false);
      if (savedPrefs.layoutMode) layoutMode = savedPrefs.layoutMode === "table" ? "table" : "split";
      document.getElementById("layout-label").textContent =
        layoutMode === "split" ? "分栏" : "列表";
    }

    if (savedCache && typeof savedCache === "object") {
      for (const [id, c] of Object.entries(savedCache)) {
        if (!c || typeof c.p !== "number") continue;
        quotesById.set(id, {
          price: c.p,
          prevClose: c.pc ?? c.p,
          open: c.o ?? c.p,
          high: c.h ?? c.p,
          low: c.l ?? c.p,
          diff: c.d ?? 0,
          pct: c.pct ?? 0,
          volume: c.v ?? null,
          turnover: c.t ?? null,
          turnoverRate: c.tr ?? null,
          mktCap: c.mc ?? null,
        });
      }
    }
  } catch {
    // Fresh state on corrupt storage
  }
}

// ---------- SVG Chart Builders ----------
function buildSparklineSvg(entry, quote, dir) {
  const width = 66;
  const height = 22;
  const rawPts = entry?.points;
  let prices = Array.isArray(rawPts) && rawPts.length >= 2
    ? downsampleSeries(rawPts, 28).map((p) => p.price)
    : null;

  if (!prices && quote && quote.price > 0) {
    const pc = quote.prevClose || quote.price;
    const op = quote.open || pc;
    prices = [pc, op, (op + quote.price) / 2, quote.price];
  }

  if (!prices || prices.length < 2) {
    return `<svg width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" aria-hidden="true">
      <line x1="2" y1="11" x2="${width - 2}" y2="11" stroke="var(--tao-border)" stroke-dasharray="2 2" stroke-width="1" />
    </svg>`;
  }

  const prevClose = entry?.prevClose ?? quote?.prevClose ?? prices[0];
  const all = [...prices, prevClose];
  const min = Math.min(...all);
  const max = Math.max(...all);
  const span = max - min || 1;
  const pts = prices
    .map((v, i) => {
      const x = (i / (prices.length - 1)) * (width - 4) + 2;
      const y = height - 3 - ((v - min) / span) * (height - 6);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
  const baseY = (height - 3 - ((prevClose - min) / span) * (height - 6)).toFixed(1);
  const strokeVar =
    dir === "up"
      ? "var(--quote-up)"
      : dir === "down"
        ? "var(--quote-down)"
        : "var(--quote-flat)";

  return `<svg width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" aria-hidden="true">
    <line x1="1" y1="${baseY}" x2="${width - 1}" y2="${baseY}" stroke="var(--tao-border)" stroke-dasharray="2 2" stroke-width="1" />
    <polyline fill="none" stroke="${strokeVar}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" points="${pts}" />
  </svg>`;
}

function buildDetailChartSvg(stock, quote, trendEntry) {
  const width = 264;
  const height = 104;
  let points =
    trendEntry?.points && trendEntry.points.length >= 2
      ? downsampleSeries(trendEntry.points, 72)
      : null;

  if (!points && quote && quote.price > 0) {
    const pc = quote.prevClose || quote.price;
    const op = quote.open || pc;
    points = [
      { label: "开盘", price: op },
      { label: "盘中", price: quote.low || op },
      { label: "盘中", price: quote.high || quote.price },
      { label: "最新", price: quote.price },
    ];
  }

  if (!points || points.length < 2) {
    return {
      svg: `<svg width="100%" height="${height}" viewBox="0 0 ${width} ${height}">
        <text x="50%" y="52%" text-anchor="middle" fill="var(--tao-text-muted)" font-size="11">正在加载走势…</text>
      </svg>`,
      points: [],
      coords: [],
      prevClose: quote?.prevClose ?? 0,
    };
  }

  const prevClose =
    chartRange === "1D"
      ? (trendEntry?.prevClose ?? quote?.prevClose ?? points[0].price)
      : points[0].price;

  const prices = points.map((p) => p.price);
  const all = [...prices, prevClose];
  const min = Math.min(...all);
  const max = Math.max(...all);
  const span = max - min || 1;

  const coords = points.map((p, i) => {
    const x = (i / (points.length - 1)) * (width - 8) + 4;
    const y = height - 6 - ((p.price - min) / span) * (height - 14);
    return [x, y];
  });

  const linePts = coords
    .map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`)
    .join(" ");
  const areaPath =
    `M ${coords[0][0].toFixed(1)} ${height - 2} ` +
    coords.map(([x, y]) => `L ${x.toFixed(1)} ${y.toFixed(1)}`).join(" ") +
    ` L ${coords[coords.length - 1][0].toFixed(1)} ${height - 2} Z`;
  const baseY = (
    height -
    6 -
    ((prevClose - min) / span) * (height - 14)
  ).toFixed(1);

  const refDiff =
    chartRange === "1D"
      ? (quote?.diff ?? points[points.length - 1].price - prevClose)
      : points[points.length - 1].price - prevClose;
  const dir = dirClass(refDiff);
  const strokeVar =
    dir === "up"
      ? "var(--quote-up)"
      : dir === "down"
        ? "var(--quote-down)"
        : "var(--quote-flat)";
  const fillVar =
    dir === "up"
      ? "var(--quote-up-bg)"
      : dir === "down"
        ? "var(--quote-down-bg)"
        : "var(--quote-flat-bg)";
  const last = coords[coords.length - 1];

  const svg = `<svg id="detail-chart-svg" width="100%" height="${height}" viewBox="0 0 ${width} ${height}" preserveAspectRatio="none">
    <line x1="2" y1="${baseY}" x2="${width - 2}" y2="${baseY}" stroke="var(--tao-placeholder)" stroke-dasharray="3 3" stroke-width="1" />
    <path d="${areaPath}" fill="${fillVar}" opacity="0.72" />
    <polyline fill="none" stroke="${strokeVar}" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" points="${linePts}" />
    <line id="chart-crosshair" x1="0" y1="2" x2="0" y2="${height - 2}" stroke="var(--tao-text-muted)" stroke-width="0.9" stroke-dasharray="2 2" visibility="hidden" />
    <circle id="chart-dot" cx="${last[0].toFixed(1)}" cy="${last[1].toFixed(1)}" r="3" fill="${strokeVar}" />
  </svg>`;

  return { svg, points, coords, prevClose, width };
}

// ---------- Rendering ----------
function renderIndices() {
  indicesStrip.innerHTML = CORE_INDICES.map((idx) => {
    const q = quotesById.get(idx.id);
    const badgeCls = mktBadgeClass(idx.market);
    const isCrypto = idx.market === "CRYPTO";
    const fracDigits = isCrypto && q?.price >= 1000 ? 0 : 2;
    const priceText =
      q && q.price > 0
        ? (isCrypto ? "$" : "") +
          q.price.toLocaleString("en-US", {
            minimumFractionDigits: fracDigits,
            maximumFractionDigits: fracDigits,
          })
        : "—";
    const pctText = q ? formatSigned(q.pct, 2, "%") : "—";
    const tCls = q ? textDirClass(q.pct) : "is-flat";
    return `<div class="index-pill">
      <div class="index-left">
        <span class="mkt-badge ${badgeCls}">${escapeHtml(idx.badge)}</span>
        <span class="index-name">${escapeHtml(idx.name)}</span>
      </div>
      <div class="index-right">
        <span class="index-val">${escapeHtml(priceText)}</span>
        <span class="${tCls}">${escapeHtml(pctText)}</span>
      </div>
    </div>`;
  }).join("");
}

function renderQuickPicks() {
  const picks = QUICK_PICK_IDS.map((id) =>
    BILINGUAL_CATALOG.find((item) => item.id === id),
  ).filter(Boolean);

  quickPicksEl.innerHTML = picks
    .map(
      (s) => `<button class="quick-pick-btn" data-pick="${escapeHtml(s.id)}" type="button">
      <span class="mkt-badge ${mktBadgeClass(s.market)}">${escapeHtml(s.exchange)}</span>
      <span>+ ${escapeHtml(s.name)}</span>
      <span class="quick-pick-code">${escapeHtml(s.code)}</span>
    </button>`,
    )
    .join("");
}

function getFilteredWatchlist() {
  document.getElementById("cnt-ALL").textContent = String(watchlist.length);
  document.getElementById("cnt-CN").textContent = String(
    watchlist.filter((s) => s.market === "CN").length,
  );
  document.getElementById("cnt-HK").textContent = String(
    watchlist.filter((s) => s.market === "HK").length,
  );
  document.getElementById("cnt-US").textContent = String(
    watchlist.filter((s) => s.market === "US").length,
  );
  document.getElementById("cnt-CRYPTO").textContent = String(
    watchlist.filter((s) => s.market === "CRYPTO").length,
  );

  let items =
    marketFilter === "ALL"
      ? [...watchlist]
      : watchlist.filter((s) => s.market === marketFilter);

  if (sortMode === "custom") {
    items.sort((a, b) => Number(Boolean(b.pinned)) - Number(Boolean(a.pinned)));
  } else if (sortMode === "pct-desc") {
    items.sort(
      (a, b) =>
        (quotesById.get(b.id)?.pct ?? -Infinity) -
        (quotesById.get(a.id)?.pct ?? -Infinity),
    );
  } else if (sortMode === "pct-asc") {
    items.sort(
      (a, b) =>
        (quotesById.get(a.id)?.pct ?? Infinity) -
        (quotesById.get(b.id)?.pct ?? Infinity),
    );
  }

  return items;
}

let activeChartState = null;

function renderWatchlist() {
  const isEmpty = watchlist.length === 0;
  mainStage.classList.toggle("is-empty-mode", isEmpty);
  mainStage.classList.toggle(
    "is-table-mode",
    !isEmpty && layoutMode === "table",
  );

  if (isEmpty) {
    getFilteredWatchlist(); // sync zero tab counts
    renderQuickPicks();
    detailPane.innerHTML = "";
    return;
  }

  const items = getFilteredWatchlist();
  if (items.length > 0 && !items.some((s) => s.id === selectedId)) {
    selectedId = items[0].id;
  }

  if (items.length === 0) {
    watchlistScroll.innerHTML = `<div class="watchlist-filter-empty">当前市场分组暂无监控股票</div>`;
    detailPane.innerHTML = "";
    return;
  }

  const now = new Date();
  watchlistScroll.innerHTML = items
    .map((stock) => {
      const q = quotesById.get(stock.id);
      const dec = priceDecimals(stock, q?.price);
      const diff = q?.diff ?? null;
      const pct = q?.pct ?? null;
      const dir = q ? dirClass(diff) : "flat";
      const tCls = q ? textDirClass(diff) : "is-flat";
      const flash = tickFlashById.get(stock.id) || "";
      const session = getMarketTradingStatus(stock.market, now);
      const sparkEntry = sparklinesById.get(stock.id);

      const priceStr = q
        ? `${stock.currency}${formatPrice(stock, q.price)}`
        : "加载中…";
      const deltaStr = q ? formatSigned(diff, dec) : "—";
      const pillStr = q
        ? badgeMetric === "pct"
          ? formatSigned(pct, 2, "%")
          : formatSigned(diff, dec)
        : "—";
      const subRight = stock.enName || session.label;

      return `<div class="stock-row ${stock.id === selectedId ? "is-selected" : ""} ${flash}" data-id="${escapeHtml(stock.id)}">
        <div class="stock-ident">
          <div class="stock-title-line">
            <span class="mkt-badge ${mktBadgeClass(stock.market)}">${escapeHtml(stock.exchange)}</span>
            <span class="stock-name">${escapeHtml(stock.name)}</span>
            ${stock.pinned ? '<span class="pin-dot" title="已置顶">▲</span>' : ""}
          </div>
          <div class="stock-sub-line">
            <span class="stock-code">${escapeHtml(stock.code)}</span>
            <span>·</span>
            <span>${escapeHtml(subRight)}</span>
          </div>
        </div>

        <div class="table-only table-status-cell">
          <span class="status-dot ${session.kind}"></span>
          <span>${escapeHtml(session.label)}</span>
        </div>

        <div class="sparkline-cell">
          ${buildSparklineSvg(sparkEntry, q, dir)}
        </div>

        <div class="price-cell">
          <span class="price-main">${escapeHtml(priceStr)}</span>
          <span class="price-delta ${tCls}">${escapeHtml(deltaStr)}</span>
        </div>

        <div class="table-only table-diff-cell">
          <span class="${tCls}">${escapeHtml(deltaStr)}</span>
        </div>

        <div class="change-cell">
          <button class="change-pill ${dir}" data-action="cycle-metric" type="button" title="点击切换涨跌幅 / 涨跌额">
            ${escapeHtml(pillStr)}
          </button>
        </div>

        <div class="table-only table-range-cell">
          <span>高 ${escapeHtml(formatPrice(stock, q?.high))}</span>
          <span>低 ${escapeHtml(formatPrice(stock, q?.low))}</span>
        </div>

        <div class="table-only table-actions-cell">
          <button class="mini-icon-btn" data-action="pin" data-id="${escapeHtml(stock.id)}" type="button" title="${stock.pinned ? "取消置顶" : "置顶"}">▲</button>
          <button class="mini-icon-btn" data-action="remove" data-id="${escapeHtml(stock.id)}" type="button" title="移出监控">✕</button>
        </div>
      </div>`;
    })
    .join("");

  if (layoutMode === "split") {
    renderDetailPane();
  }
}

function renderDetailPane() {
  const stock = watchlist.find((s) => s.id === selectedId);
  if (!stock) {
    detailPane.innerHTML = "";
    activeChartState = null;
    return;
  }

  const q = quotesById.get(stock.id);
  const dec = priceDecimals(stock, q?.price);
  const tCls = q ? textDirClass(q.diff) : "is-flat";
  const session = getMarketTradingStatus(stock.market);
  const cacheKey = `${stock.id}:${chartRange}`;
  const trendEntry =
    chartRange === "1D"
      ? detailTrendCache.get(cacheKey) || sparklinesById.get(stock.id)
      : detailTrendCache.get(cacheKey);

  const chartBuilt = buildDetailChartSvg(stock, q, trendEntry);
  activeChartState = { ...chartBuilt, stock };

  const isCrypto = stock.market === "CRYPTO";
  const defaultReadout =
    chartRange === "1D"
      ? isCrypto
        ? `虚线24H开盘 ${formatPrice(stock, q?.open)}`
        : `虚线昨收 ${formatPrice(stock, q?.prevClose)}`
      : chartRange === "5D"
        ? isCrypto
          ? "近 5 日 2H K线走势"
          : "近 5 个交易日分时走势"
        : isCrypto
          ? "近 30 日日线收盘走势"
          : "近 25 个交易日日K收盘走势";

  const axisLabels =
    chartRange === "1D"
      ? isCrypto
        ? ["24H前", "12H前", "现在"]
        : stock.market === "US"
          ? ["09:30 ET", "12:45", "16:00"]
          : stock.market === "HK"
            ? ["09:30", "12:00/13:00", "16:00"]
            : ["09:30", "11:30/13:00", "15:00"]
      : [
          chartBuilt.points[0]?.label?.slice(0, 5) || "",
          "",
          chartBuilt.points[chartBuilt.points.length - 1]?.label?.slice(0, 5) || "",
        ];

  const priceHero = q
    ? `${stock.currency}${formatPrice(stock, q.price)}`
    : "加载中…";
  const changeHero = q
    ? `${formatSigned(q.diff, dec)} (${formatSigned(q.pct, 2, "%")})`
    : "";
  const turnoverRateStr =
    typeof q?.turnoverRate === "number" && Number.isFinite(q.turnoverRate)
      ? `${q.turnoverRate.toFixed(2)}%`
      : "—";
  const cryptoAmplitudeStr =
    isCrypto && q && q.open > 0 && q.high >= q.low
      ? `${(((q.high - q.low) / q.open) * 100).toFixed(2)}%`
      : "—";

  detailPane.innerHTML = `
    <div class="detail-head">
      <div class="detail-title-group">
        <h2 class="detail-name">${escapeHtml(stock.name)}</h2>
        <div class="detail-sub">
          <span class="mkt-badge ${mktBadgeClass(stock.market)}">${escapeHtml(stock.exchange)}</span>
          <span>${escapeHtml(stock.symbol)}</span>
          <span>·</span>
          <span class="status-dot ${session.kind}"></span>
          <span>${escapeHtml(session.label)}</span>
        </div>
      </div>
      <div class="detail-actions">
        <button class="mini-icon-btn" data-detail-action="pin" type="button" title="${stock.pinned ? "取消置顶" : "置顶该标的"}">${stock.pinned ? "★" : "☆"}</button>
        <button class="mini-icon-btn" data-detail-action="copy" type="button" title="复制实时行情 (⌘C)">⧉</button>
        <button class="mini-icon-btn" data-detail-action="remove" type="button" title="移出监控 (⌫)">✕</button>
      </div>
    </div>

    <div class="detail-hero">
      <div class="hero-price-row">
        <span class="hero-price ${tCls}">${escapeHtml(priceHero)}</span>
        <span class="hero-change ${tCls}">${escapeHtml(changeHero)}</span>
      </div>
      <div class="hero-ext">${escapeHtml(stock.enName || `${stock.symbol} · 实时监控标的`)}</div>
    </div>

    <div class="chart-card">
      <div class="chart-toolbar">
        <span class="chart-readout" id="chart-readout" data-default="${escapeHtml(defaultReadout)}">${escapeHtml(defaultReadout)}</span>
        <div class="range-pills">
          <button class="range-pill ${chartRange === "1D" ? "is-active" : ""}" data-range="1D" type="button">${isCrypto ? "24H" : "分时"}</button>
          <button class="range-pill ${chartRange === "5D" ? "is-active" : ""}" data-range="5D" type="button">5日</button>
          <button class="range-pill ${chartRange === "1M" ? "is-active" : ""}" data-range="1M" type="button">1月</button>
        </div>
      </div>
      <div class="chart-svg-wrap" id="detail-chart-wrap">
        ${chartBuilt.svg}
      </div>
      <div class="chart-axis">
        <span>${escapeHtml(axisLabels[0])}</span>
        <span>${escapeHtml(axisLabels[1])}</span>
        <span>${escapeHtml(axisLabels[2])}</span>
      </div>
    </div>

    <div class="metrics-grid">
      <div class="metric-item"><span class="metric-label">${isCrypto ? "24H开盘" : "今开"}</span><span class="metric-val">${escapeHtml(formatPrice(stock, q?.open))}</span></div>
      <div class="metric-item"><span class="metric-label">${isCrypto ? "24H涨跌" : "昨收"}</span><span class="metric-val">${escapeHtml(isCrypto ? (q ? formatSigned(q.diff, dec) : "—") : formatPrice(stock, q?.prevClose))}</span></div>
      <div class="metric-item"><span class="metric-label">${isCrypto ? "24H最高" : "最高"}</span><span class="metric-val">${escapeHtml(formatPrice(stock, q?.high))}</span></div>
      <div class="metric-item"><span class="metric-label">${isCrypto ? "24H最低" : "最低"}</span><span class="metric-val">${escapeHtml(formatPrice(stock, q?.low))}</span></div>
      <div class="metric-item"><span class="metric-label">${isCrypto ? "24H量" : "成交量"}</span><span class="metric-val">${escapeHtml(formatVolume(q?.volume, stock.market, stock.code))}</span></div>
      <div class="metric-item"><span class="metric-label">${isCrypto ? "24H额" : "成交额"}</span><span class="metric-val">${escapeHtml(isCrypto && q?.turnover ? `$${formatLargeNumber(q.turnover)}` : formatLargeNumber(q?.turnover))}</span></div>
      <div class="metric-item"><span class="metric-label">${isCrypto ? "24H振幅" : "换手率"}</span><span class="metric-val">${escapeHtml(isCrypto ? cryptoAmplitudeStr : turnoverRateStr)}</span></div>
      <div class="metric-item"><span class="metric-label">${isCrypto && !q?.mktCap ? "交易对" : "总市值"}</span><span class="metric-val">${escapeHtml(isCrypto && !q?.mktCap ? stock.symbol : formatLargeNumber(q?.mktCap))}</span></div>
    </div>
  `;
}

function renderSearchPopover() {
  const q = searchInput.value.trim();
  searchKbd.hidden = q.length > 0;
  searchClear.hidden = q.length === 0;

  if (searchResults.length === 0) {
    searchResultsList.innerHTML = `<div class="search-empty">${
      searchLoading
        ? "正在检索全球证券市场…"
        : `未找到匹配「${escapeHtml(q)}」的 A股 / 港股 / 美股 / 加密货币标的`
    }</div>`;
    return;
  }

  const watchedSet = new Set(watchlist.map((s) => s.id));
  if (searchActiveIndex >= searchResults.length) {
    searchActiveIndex = 0;
  }

  searchResultsList.innerHTML = searchResults
    .map((s, idx) => {
      const watched = watchedSet.has(s.id);
      const snap = quotesById.get(s.id) || searchQuotesById.get(s.id);
      const tCls = snap ? textDirClass(snap.pct) : "is-flat";
      const priceStr = snap
        ? `${s.currency}${formatPrice(s, snap.price)}`
        : "";
      const pctStr = snap ? formatSigned(snap.pct, 2, "%") : "";
      const enSuffix = s.enName
        ? ` <span class="search-item-en">· ${highlightMatch(s.enName, q)}</span>`
        : "";
      const pyText = s.pinyin ? ` · ${escapeHtml(s.pinyin.toUpperCase())}` : "";

      return `<div class="search-item ${idx === searchActiveIndex ? "is-active" : ""}" data-sid="${escapeHtml(s.id)}" data-sidx="${idx}">
        <div class="search-item-main">
          <span class="mkt-badge ${mktBadgeClass(s.market)}">${escapeHtml(s.exchange)}</span>
          <div class="search-item-titles">
            <span class="search-item-name">${highlightMatch(s.name, q)}${enSuffix}</span>
            <span class="search-item-sub">${highlightMatch(s.symbol, q)}${pyText}</span>
          </div>
        </div>
        <div class="search-item-right">
          ${
            snap
              ? `<div class="search-item-quote">
                  <div>${escapeHtml(priceStr)}</div>
                  <div class="${tCls}">${escapeHtml(pctStr)}</div>
                </div>`
              : ""
          }
          <button class="watch-toggle-btn ${watched ? "is-watched" : ""}" data-watch-id="${escapeHtml(s.id)}" type="button">
            ${watched ? "✓ 已监控" : "+ 加监控"}
          </button>
        </div>
      </div>`;
    })
    .join("");
}

// ---------- Data Fetching & Polling ----------
function formatNowTime() {
  const d = new Date();
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  return `${hh}:${mm}:${ss}`;
}

async function refreshAllQuotes(isManual = false) {
  if (quoteFetchInFlight) return;
  quoteFetchInFlight = true;
  if (isManual) refreshIcon.classList.add("is-spinning");

  try {
    const { quotes, resolvedSecids } = await fetchBatchQuotes(
      httpFetch,
      watchlist,
      true,
    );

    let secidUpdated = false;
    if (resolvedSecids.size > 0) {
      for (const stock of watchlist) {
        const nextSecid = resolvedSecids.get(stock.id);
        if (nextSecid && !stock.secid) {
          stock.secid = nextSecid;
          secidUpdated = true;
        }
      }
      if (secidUpdated) void saveWatchlist();
    }

    tickFlashById.clear();
    for (const [id, nextQuote] of quotes.entries()) {
      const prevQuote = quotesById.get(id);
      if (
        prevQuote &&
        prevQuote.price > 0 &&
        Math.abs(nextQuote.price - prevQuote.price) > 0.00005
      ) {
        tickFlashById.set(
          id,
          nextQuote.price > prevQuote.price ? "tick-up" : "tick-down",
        );
      }
      quotesById.set(id, nextQuote);

      // Append live point to existing 1D sparkline buffer
      const sp = sparklinesById.get(id);
      if (sp && Array.isArray(sp.points) && sp.points.length > 0) {
        const last = sp.points[sp.points.length - 1];
        if (Math.abs(last.price - nextQuote.price) > 0.00005) {
          sp.points.push({ label: formatNowTime().slice(0, 5), price: nextQuote.price });
        }
      }
    }

    if (quotes.size > 0) {
      liveDot.classList.add("live");
      liveStatusText.textContent = `实时监控 (3s) · 更新于 ${formatNowTime()}`;
      scheduleQuoteCacheSave();
    } else {
      liveDot.classList.remove("live");
      liveStatusText.textContent = "网络不可用，显示本地缓存行情";
    }

    renderIndices();
    renderWatchlist();
    void ensureSparklinesLoaded();
  } catch {
    liveDot.classList.remove("live");
    liveStatusText.textContent = "行情请求失败，稍后自动重试";
  } finally {
    quoteFetchInFlight = false;
    if (isManual) {
      setTimeout(() => refreshIcon.classList.remove("is-spinning"), 280);
    }
  }
}

async function ensureSelectedTrendLoaded(force = false) {
  const stock = watchlist.find((s) => s.id === selectedId);
  if (!stock) return;
  const cacheKey = `${stock.id}:${chartRange}`;
  const existing = detailTrendCache.get(cacheKey);
  const now = Date.now();
  if (!force && existing && now - existing.fetchedAt < SPARKLINE_TTL_MS) {
    return;
  }

  const targetId = stock.id;
  const targetRange = chartRange;
  const trend = await fetchStockTrend(httpFetch, stock, targetRange);
  if (!trend) return;

  const entry = { ...trend, fetchedAt: Date.now() };
  detailTrendCache.set(`${targetId}:${targetRange}`, entry);
  if (targetRange === "1D") {
    sparklinesById.set(targetId, entry);
  }
  if (selectedId === targetId && chartRange === targetRange) {
    renderWatchlist();
  }
}

async function ensureSparklinesLoaded() {
  if (sparklineQueueRunning || watchlist.length === 0) return;
  sparklineQueueRunning = true;
  try {
    const now = Date.now();
    const candidates = getFilteredWatchlist()
      .filter((s) => {
        const entry = sparklinesById.get(s.id);
        return !entry || now - entry.fetchedAt > SPARKLINE_TTL_MS;
      })
      .slice(0, 8);

    for (const stock of candidates) {
      const trend = await fetchStockTrend(httpFetch, stock, "1D");
      if (trend) {
        const entry = { ...trend, fetchedAt: Date.now() };
        sparklinesById.set(stock.id, entry);
        detailTrendCache.set(`${stock.id}:1D`, entry);
      }
    }
    if (candidates.length > 0) {
      renderWatchlist();
    }
  } finally {
    sparklineQueueRunning = false;
  }
}

function triggerSearch() {
  const q = searchInput.value;
  // Immediate 0ms local match
  searchResults = searchLocalCatalog(q, searchScope).slice(0, 12);
  searchActiveIndex = 0;
  searchLoading = Boolean(q.trim());
  renderSearchPopover();

  clearTimeout(searchDebounceTimer);
  const seq = ++searchSeq;
  if (!q.trim()) {
    searchLoading = false;
    void hydrateSearchQuotes(searchResults, seq);
    return;
  }

  searchDebounceTimer = setTimeout(async () => {
    const remote = await searchStocks(httpFetch, q, searchScope);
    if (seq !== searchSeq) return;
    searchResults = remote;
    searchLoading = false;
    searchActiveIndex = 0;
    renderSearchPopover();
    void hydrateSearchQuotes(remote.slice(0, 10), seq);
  }, 180);
}

async function hydrateSearchQuotes(items, seq) {
  const needed = items.filter(
    (s) => !quotesById.has(s.id) && !searchQuotesById.has(s.id),
  );
  if (needed.length === 0) return;
  const { quotes, resolvedSecids } = await fetchBatchQuotes(
    httpFetch,
    needed,
    false,
  );
  if (seq !== searchSeq) return;
  for (const [id, q] of quotes.entries()) {
    searchQuotesById.set(id, q);
  }
  for (const item of searchResults) {
    const secid = resolvedSecids.get(item.id);
    if (secid && !item.secid) item.secid = secid;
  }
  if (searchOpen) renderSearchPopover();
}

// ---------- Watchlist Mutations ----------
function addStockToWatchlist(stockItem, { select = true, toast = true } = {}) {
  if (!stockItem) return;
  const existingIdx = watchlist.findIndex((s) => s.id === stockItem.id);
  if (existingIdx !== -1) {
    if (select) {
      selectedId = stockItem.id;
      if (marketFilter !== "ALL" && marketFilter !== stockItem.market) {
        setMarketFilter("ALL");
      }
      renderWatchlist();
      void ensureSelectedTrendLoaded();
    }
    return;
  }

  if (watchlist.length >= MAX_WATCHLIST_SIZE) {
    void tao.ui.toast(`自选监控最多支持 ${MAX_WATCHLIST_SIZE} 只股票`);
    return;
  }

  const snap = searchQuotesById.get(stockItem.id);
  if (snap && !quotesById.has(stockItem.id)) {
    quotesById.set(stockItem.id, snap);
  }

  watchlist.unshift({
    ...stockItem,
    currency: currencyForMarket(stockItem.market),
    pinned: false,
  });

  if (select) {
    selectedId = stockItem.id;
    if (marketFilter !== "ALL" && marketFilter !== stockItem.market) {
      setMarketFilter("ALL");
    }
  }

  void saveWatchlist();
  void savePrefs();
  renderWatchlist();
  void refreshAllQuotes();
  void ensureSelectedTrendLoaded(true);

  if (toast) {
    void tao.ui.toast(`已加入监控：${stockItem.name} (${stockItem.symbol})`);
  }
}

function removeStockFromWatchlist(id, toast = true) {
  const idx = watchlist.findIndex((s) => s.id === id);
  if (idx === -1) return;
  const [removed] = watchlist.splice(idx, 1);
  if (selectedId === id) {
    const remaining = getFilteredWatchlist();
    selectedId = remaining[Math.min(idx, remaining.length - 1)]?.id || "";
  }
  void saveWatchlist();
  void savePrefs();
  renderWatchlist();
  if (searchOpen) renderSearchPopover();
  if (selectedId) void ensureSelectedTrendLoaded();
  if (toast) {
    void tao.ui.toast(`已移出监控：${removed.name}`);
  }
}

function togglePinStock(id) {
  const stock = watchlist.find((s) => s.id === id);
  if (!stock) return;
  stock.pinned = !stock.pinned;
  void saveWatchlist();
  renderWatchlist();
  void tao.ui.toast(
    stock.pinned ? `已置顶 ${stock.name}` : `已取消置顶 ${stock.name}`,
  );
}

async function copySelectedQuote() {
  const stock = watchlist.find((s) => s.id === selectedId);
  if (!stock) return;
  const q = quotesById.get(stock.id);
  if (!q) {
    await tao.ui.toast("行情仍在加载中");
    return;
  }
  const dec = priceDecimals(stock, q.price);
  const summary =
    `${stock.name} (${stock.symbol}) ${stock.currency}${formatPrice(stock, q.price)} ` +
    `${formatSigned(q.pct, 2, "%")} (${formatSigned(q.diff, dec)})`;
  try {
    await tao.clipboard.writeText(summary);
    await tao.ui.toast(`已复制：${summary}`);
  } catch (err) {
    await tao.ui.toast(err instanceof Error ? err.message : "复制失败");
  }
}

function setMarketFilter(nextMarket) {
  marketFilter = nextMarket;
  document.querySelectorAll(".market-tab").forEach((el) => {
    el.classList.toggle("is-active", el.dataset.market === nextMarket);
  });
  renderWatchlist();
  void ensureSelectedTrendLoaded();
}

// ---------- Event Listeners ----------
searchInput.addEventListener("focus", () => {
  setSearchOpen(true);
  triggerSearch();
});

searchInput.addEventListener("input", () => {
  setSearchOpen(true);
  syncEscapeBehavior();
  triggerSearch();
});

searchClear.addEventListener("click", () => {
  searchInput.value = "";
  syncEscapeBehavior();
  triggerSearch();
  searchInput.focus();
});

document.addEventListener("mousedown", (event) => {
  if (
    searchOpen &&
    !event.target.closest("#search-box") &&
    !event.target.closest("#search-popover")
  ) {
    setSearchOpen(false);
  }
});

document.getElementById("search-scope-chips").addEventListener("click", (event) => {
  const btn = event.target.closest("[data-sscope]");
  if (!btn) return;
  searchScope = btn.dataset.sscope;
  document
    .querySelectorAll("[data-sscope]")
    .forEach((el) => el.classList.toggle("is-active", el === btn));
  triggerSearch();
  searchInput.focus();
});

searchResultsList.addEventListener("click", (event) => {
  const watchBtn = event.target.closest("[data-watch-id]");
  const row = event.target.closest("[data-sid]");
  const id = watchBtn?.dataset.watchId || row?.dataset.sid;
  if (!id) return;
  const item = searchResults.find((s) => s.id === id);
  if (!item) return;

  if (watchBtn) {
    if (watchlist.some((s) => s.id === id)) {
      removeStockFromWatchlist(id);
    } else {
      addStockToWatchlist(item, { select: true });
    }
    renderSearchPopover();
    searchInput.focus();
  } else if (row) {
    addStockToWatchlist(item, { select: true });
    setSearchOpen(false);
    searchInput.blur();
  }
});

document.getElementById("market-tabs").addEventListener("click", (event) => {
  const tab = event.target.closest("[data-market]");
  if (!tab) return;
  setMarketFilter(tab.dataset.market);
});

document.getElementById("btn-sort").addEventListener("click", () => {
  const order = ["custom", "pct-desc", "pct-asc"];
  const next = order[(order.indexOf(sortMode) + 1) % order.length];
  applySortMode(next);
});

document.getElementById("btn-color-cycle").addEventListener("click", () => {
  const modes = ["red-up", "green-up", "mono"];
  const next = modes[(modes.indexOf(colorMode) + 1) % modes.length];
  applyColorMode(next);
});

document.getElementById("btn-layout-toggle").addEventListener("click", () => {
  applyLayoutMode(layoutMode === "split" ? "table" : "split");
});

document.getElementById("btn-refresh").addEventListener("click", () => {
  void refreshAllQuotes(true);
  void ensureSelectedTrendLoaded(true);
});

watchlistScroll.addEventListener("click", (event) => {
  const actionBtn = event.target.closest("[data-action]");
  if (actionBtn) {
    const action = actionBtn.dataset.action;
    if (action === "cycle-metric") {
      badgeMetric = badgeMetric === "pct" ? "amt" : "pct";
      void savePrefs();
      renderWatchlist();
      return;
    }
    const id = actionBtn.dataset.id;
    if (action === "pin") {
      togglePinStock(id);
      return;
    }
    if (action === "remove") {
      removeStockFromWatchlist(id);
      return;
    }
  }

  const row = event.target.closest(".stock-row");
  if (row && row.dataset.id) {
    selectedId = row.dataset.id;
    tickFlashById.clear();
    void savePrefs();
    renderWatchlist();
    void ensureSelectedTrendLoaded();
  }
});

detailPane.addEventListener("click", (event) => {
  const rangeBtn = event.target.closest("[data-range]");
  if (rangeBtn) {
    chartRange = rangeBtn.dataset.range;
    renderDetailPane();
    void ensureSelectedTrendLoaded();
    return;
  }

  const act = event.target.closest("[data-detail-action]");
  if (!act || !selectedId) return;
  const kind = act.dataset.detailAction;
  if (kind === "pin") togglePinStock(selectedId);
  else if (kind === "copy") void copySelectedQuote();
  else if (kind === "remove") removeStockFromWatchlist(selectedId);
});

// Interactive hover crosshair on detail SVG chart
detailPane.addEventListener("mousemove", (event) => {
  const wrap = event.target.closest("#detail-chart-wrap");
  if (!wrap || !activeChartState || activeChartState.points.length < 2) return;

  const rect = wrap.getBoundingClientRect();
  if (rect.width <= 0) return;
  const ratio = Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
  const idx = Math.round(ratio * (activeChartState.points.length - 1));
  const pt = activeChartState.points[idx];
  const coord = activeChartState.coords[idx];
  if (!pt || !coord) return;

  const cross = document.getElementById("chart-crosshair");
  const dot = document.getElementById("chart-dot");
  const readout = document.getElementById("chart-readout");
  if (cross) {
    cross.setAttribute("x1", coord[0].toFixed(1));
    cross.setAttribute("x2", coord[0].toFixed(1));
    cross.setAttribute("visibility", "visible");
  }
  if (dot) {
    dot.setAttribute("cx", coord[0].toFixed(1));
    dot.setAttribute("cy", coord[1].toFixed(1));
  }
  if (readout) {
    const base = activeChartState.prevClose;
    const pct = base > 0 ? ((pt.price - base) / base) * 100 : 0;
    const label = pt.label.length > 11 ? pt.label.slice(5) : pt.label;
    readout.textContent = `${label} · ${activeChartState.stock.currency}${formatPrice(activeChartState.stock, pt.price)} (${formatSigned(pct, 2, "%")})`;
  }
});

detailPane.addEventListener("mouseleave", (event) => {
  if (!event.target.closest || !activeChartState) return;
  const cross = document.getElementById("chart-crosshair");
  const dot = document.getElementById("chart-dot");
  const readout = document.getElementById("chart-readout");
  if (cross) cross.setAttribute("visibility", "hidden");
  if (dot && activeChartState.coords.length > 0) {
    const last = activeChartState.coords[activeChartState.coords.length - 1];
    dot.setAttribute("cx", last[0].toFixed(1));
    dot.setAttribute("cy", last[1].toFixed(1));
  }
  if (readout && readout.dataset.default) {
    readout.textContent = readout.dataset.default;
  }
}, true);

quickPicksEl.addEventListener("click", (event) => {
  const btn = event.target.closest("[data-pick]");
  if (!btn) return;
  const item = BILINGUAL_CATALOG.find((s) => s.id === btn.dataset.pick);
  if (item) addStockToWatchlist(item);
});

document.getElementById("btn-add-starter").addEventListener("click", () => {
  for (const id of [...STARTER_PORTFOLIO_IDS].reverse()) {
    const item = BILINGUAL_CATALOG.find((s) => s.id === id);
    if (item && !watchlist.some((w) => w.id === id)) {
      watchlist.unshift({
        ...item,
        currency: currencyForMarket(item.market),
        pinned: id === "sh600519" || id === "usNVDA" || id === "crypto_BTC",
      });
    }
  }
  selectedId = watchlist[0]?.id || "";
  void saveWatchlist();
  void savePrefs();
  renderWatchlist();
  void refreshAllQuotes(true);
  void ensureSelectedTrendLoaded(true);
  void tao.ui.toast("已导入 A股 / 港股 / 美股 / 加密 示例监控组合");
});

// Global Keyboard Flow
window.addEventListener("keydown", (event) => {
  if (event.isComposing) return;

  const inSearchInput = document.activeElement === searchInput;

  if (event.key === "Escape") {
    if (searchOpen || (inSearchInput && searchInput.value.length > 0)) {
      event.preventDefault();
      searchInput.value = "";
      setSearchOpen(false);
      searchInput.blur();
      return;
    }
  }

  if (searchOpen) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      if (searchResults.length > 0) {
        event.preventDefault();
        searchActiveIndex =
          event.key === "ArrowDown"
            ? (searchActiveIndex + 1) % searchResults.length
            : (searchActiveIndex - 1 + searchResults.length) % searchResults.length;
        renderSearchPopover();
        const activeEl = searchResultsList.querySelector(".search-item.is-active");
        activeEl?.scrollIntoView({ block: "nearest" });
      }
      return;
    }

    if (event.key === "Enter" && searchResults[searchActiveIndex]) {
      event.preventDefault();
      const picked = searchResults[searchActiveIndex];
      if (event.metaKey || event.ctrlKey) {
        if (watchlist.some((s) => s.id === picked.id)) {
          removeStockFromWatchlist(picked.id);
        } else {
          addStockToWatchlist(picked, { select: true });
        }
        renderSearchPopover();
      } else {
        addStockToWatchlist(picked, { select: true });
        searchInput.value = "";
        setSearchOpen(false);
        searchInput.blur();
      }
      return;
    }
  }

  if (
    (event.key === "/" && !inSearchInput) ||
    ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "f")
  ) {
    event.preventDefault();
    searchInput.focus();
    searchInput.select();
    return;
  }

  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "d") {
    event.preventDefault();
    applyLayoutMode(layoutMode === "split" ? "table" : "split");
    return;
  }

  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "r") {
    event.preventDefault();
    void refreshAllQuotes(true);
    void ensureSelectedTrendLoaded(true);
    return;
  }

  if (inSearchInput) return;

  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "c") {
    const selection = window.getSelection()?.toString();
    if (!selection && selectedId) {
      event.preventDefault();
      void copySelectedQuote();
      return;
    }
  }

  if (event.key === "Tab") {
    event.preventDefault();
    const order = ["ALL", "CN", "HK", "US", "CRYPTO"];
    const step = event.shiftKey ? -1 : 1;
    const next = order[(order.indexOf(marketFilter) + step + order.length) % order.length];
    setMarketFilter(next);
    return;
  }

  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    const items = getFilteredWatchlist();
    if (items.length === 0) return;
    event.preventDefault();
    const curIdx = items.findIndex((s) => s.id === selectedId);
    const nextIdx =
      event.key === "ArrowDown"
        ? (curIdx + 1) % items.length
        : (curIdx - 1 + items.length) % items.length;
    selectedId = items[nextIdx].id;
    tickFlashById.clear();
    void savePrefs();
    renderWatchlist();
    const rowEl = watchlistScroll.querySelector(".stock-row.is-selected");
    rowEl?.scrollIntoView({ block: "nearest" });
    void ensureSelectedTrendLoaded();
    return;
  }

  if ((event.key === "Backspace" || event.key === "Delete") && selectedId) {
    event.preventDefault();
    removeStockFromWatchlist(selectedId);
  }
});

// ---------- Bootstrap ----------
function startPolling() {
  clearInterval(pollTimer);
  pollTimer = setInterval(() => {
    if (!document.hidden) {
      void refreshAllQuotes(false);
    }
  }, POLL_INTERVAL_MS);
}

renderIndices();
renderQuickPicks();

void (async () => {
  const ctx = await tao.ready();
  await restoreState();

  renderIndices();
  renderWatchlist();

  if (ctx.initialQuery && ctx.initialQuery.trim()) {
    searchInput.value = ctx.initialQuery.trim();
    searchInput.focus();
    setSearchOpen(true);
    triggerSearch();
  } else if (watchlist.length === 0) {
    searchInput.focus();
  }

  void refreshAllQuotes(false);
  if (selectedId) {
    void ensureSelectedTrendLoaded(true);
  }
  startPolling();
})();
