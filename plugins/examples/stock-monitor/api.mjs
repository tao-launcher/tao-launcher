/**
 * Multi-market (A股 / 港股 / 美股 / 加密货币) search, real-time batch quotes,
 * intraday / 24H / K-line trends, and bilingual ticker normalization.
 */

const EASTMONEY_TOKEN = "D43BF722C8E33BDC906FB84D85E326E8";
const EASTMONEY_UT = "bd1d9ddb04089700cf9c27f6f7426281";

export const CORE_INDICES = [
  {
    id: "idx_sh",
    badge: "沪",
    market: "CN",
    name: "上证",
    secid: "1.000001",
    tencentCode: "sh000001",
  },
  {
    id: "idx_hk",
    badge: "港",
    market: "HK",
    name: "恒指",
    secid: "100.HSI",
    tencentCode: "hkHSI",
  },
  {
    id: "idx_us",
    badge: "美",
    market: "US",
    name: "纳指",
    secid: "100.NDX",
    tencentCode: "usIXIC",
  },
  {
    id: "idx_btc",
    badge: "币",
    market: "CRYPTO",
    code: "BTC",
    name: "BTC",
    binancePair: "BTCUSDT",
    cgId: "bitcoin",
  },
];

/**
 * Curated bilingual catalog of popular A-share, HK, US equities, and Cryptocurrencies.
 * Provides 0ms local search, English/Chinese brand matching, and quick-add presets.
 */
export const BILINGUAL_CATALOG = [
  // A-shares (沪 / 深)
  { id: "sh600519", market: "CN", exchange: "沪A", code: "600519", symbol: "600519.SH", secid: "1.600519", tencentCode: "sh600519", name: "贵州茅台", enName: "Kweichow Moutai", pinyin: "gzmt" },
  { id: "sz300750", market: "CN", exchange: "深A", code: "300750", symbol: "300750.SZ", secid: "0.300750", tencentCode: "sz300750", name: "宁德时代", enName: "CATL", pinyin: "ndsd" },
  { id: "sz002594", market: "CN", exchange: "深A", code: "002594", symbol: "002594.SZ", secid: "0.002594", tencentCode: "sz002594", name: "比亚迪", enName: "BYD Company", pinyin: "byd" },
  { id: "sh600036", market: "CN", exchange: "沪A", code: "600036", symbol: "600036.SH", secid: "1.600036", tencentCode: "sh600036", name: "招商银行", enName: "China Merchants Bank", pinyin: "zsyh" },
  { id: "sh601318", market: "CN", exchange: "沪A", code: "601318", symbol: "601318.SH", secid: "1.601318", tencentCode: "sh601318", name: "中国平安", enName: "Ping An Insurance", pinyin: "zgpa" },
  { id: "sz000858", market: "CN", exchange: "深A", code: "000858", symbol: "000858.SZ", secid: "0.000858", tencentCode: "sz000858", name: "五粮液", enName: "Wuliangye", pinyin: "wly" },
  { id: "sz000333", market: "CN", exchange: "深A", code: "000333", symbol: "000333.SZ", secid: "0.000333", tencentCode: "sz000333", name: "美的集团", enName: "Midea Group", pinyin: "mdjt" },
  { id: "sh600900", market: "CN", exchange: "沪A", code: "600900", symbol: "600900.SH", secid: "1.600900", tencentCode: "sh600900", name: "长江电力", enName: "CYPC", pinyin: "cjdl" },
  { id: "sh688981", market: "CN", exchange: "沪A", code: "688981", symbol: "688981.SH", secid: "1.688981", tencentCode: "sh688981", name: "中芯国际", enName: "SMIC", pinyin: "zxgj" },
  { id: "sz300059", market: "CN", exchange: "深A", code: "300059", symbol: "300059.SZ", secid: "0.300059", tencentCode: "sz300059", name: "东方财富", enName: "East Money", pinyin: "dfcf" },
  { id: "sh601899", market: "CN", exchange: "沪A", code: "601899", symbol: "601899.SH", secid: "1.601899", tencentCode: "sh601899", name: "紫金矿业", enName: "Zijin Mining", pinyin: "zjky" },
  { id: "sh600276", market: "CN", exchange: "沪A", code: "600276", symbol: "600276.SH", secid: "1.600276", tencentCode: "sh600276", name: "恒瑞医药", enName: "Hengrui Medicine", pinyin: "hryy" },
  { id: "sh510300", market: "CN", exchange: "沪ETF", code: "510300", symbol: "510300.SH", secid: "1.510300", tencentCode: "sh510300", name: "沪深300ETF", enName: "CSI 300 ETF", pinyin: "hs300etf" },

  // Hong Kong (港股)
  { id: "hk00700", market: "HK", exchange: "港股", code: "00700", symbol: "00700.HK", secid: "116.00700", tencentCode: "hk00700", name: "腾讯控股", enName: "Tencent Holdings", pinyin: "txkg" },
  { id: "hk09988", market: "HK", exchange: "港股", code: "09988", symbol: "09988.HK", secid: "116.09988", tencentCode: "hk09988", name: "阿里巴巴-W", enName: "Alibaba Group", pinyin: "albb" },
  { id: "hk01810", market: "HK", exchange: "港股", code: "01810", symbol: "01810.HK", secid: "116.01810", tencentCode: "hk01810", name: "小米集团-W", enName: "Xiaomi Corp", pinyin: "xmjt" },
  { id: "hk03690", market: "HK", exchange: "港股", code: "03690", symbol: "03690.HK", secid: "116.03690", tencentCode: "hk03690", name: "美团-W", enName: "Meituan", pinyin: "mt" },
  { id: "hk09618", market: "HK", exchange: "港股", code: "09618", symbol: "09618.HK", secid: "116.09618", tencentCode: "hk09618", name: "京东集团-SW", enName: "JD.com", pinyin: "jdjt" },
  { id: "hk09999", market: "HK", exchange: "港股", code: "09999", symbol: "09999.HK", secid: "116.09999", tencentCode: "hk09999", name: "网易-S", enName: "NetEase", pinyin: "wy" },
  { id: "hk01211", market: "HK", exchange: "港股", code: "01211", symbol: "01211.HK", secid: "116.01211", tencentCode: "hk01211", name: "比亚迪股份", enName: "BYD HK", pinyin: "bydgf" },
  { id: "hk00981", market: "HK", exchange: "港股", code: "00981", symbol: "00981.HK", secid: "116.00981", tencentCode: "hk00981", name: "中芯国际", enName: "SMIC HK", pinyin: "zxgj" },
  { id: "hk02015", market: "HK", exchange: "港股", code: "02015", symbol: "02015.HK", secid: "116.02015", tencentCode: "hk02015", name: "理想汽车-W", enName: "Li Auto", pinyin: "lxqc" },
  { id: "hk09888", market: "HK", exchange: "港股", code: "09888", symbol: "09888.HK", secid: "116.09888", tencentCode: "hk09888", name: "百度集团-SW", enName: "Baidu HK", pinyin: "bdjt" },
  { id: "hk00388", market: "HK", exchange: "港股", code: "00388", symbol: "00388.HK", secid: "116.00388", tencentCode: "hk00388", name: "香港交易所", enName: "HKEX", pinyin: "xgjys" },
  { id: "hk00941", market: "HK", exchange: "港股", code: "00941", symbol: "00941.HK", secid: "116.00941", tencentCode: "hk00941", name: "中国移动", enName: "China Mobile", pinyin: "zgyd" },

  // US Stocks (美股)
  { id: "usNVDA", market: "US", exchange: "美股", code: "NVDA", symbol: "NVDA.US", secid: "105.NVDA", tencentCode: "usNVDA", name: "英伟达", enName: "NVIDIA Corp.", pinyin: "ywd" },
  { id: "usAAPL", market: "US", exchange: "美股", code: "AAPL", symbol: "AAPL.US", secid: "105.AAPL", tencentCode: "usAAPL", name: "苹果", enName: "Apple Inc.", pinyin: "pg" },
  { id: "usMSFT", market: "US", exchange: "美股", code: "MSFT", symbol: "MSFT.US", secid: "105.MSFT", tencentCode: "usMSFT", name: "微软", enName: "Microsoft Corp.", pinyin: "wr" },
  { id: "usTSLA", market: "US", exchange: "美股", code: "TSLA", symbol: "TSLA.US", secid: "105.TSLA", tencentCode: "usTSLA", name: "特斯拉", enName: "Tesla Inc.", pinyin: "tsl" },
  { id: "usGOOGL", market: "US", exchange: "美股", code: "GOOGL", symbol: "GOOGL.US", secid: "105.GOOGL", tencentCode: "usGOOGL", name: "谷歌-A", enName: "Alphabet / Google", pinyin: "gg" },
  { id: "usAMZN", market: "US", exchange: "美股", code: "AMZN", symbol: "AMZN.US", secid: "105.AMZN", tencentCode: "usAMZN", name: "亚马逊", enName: "Amazon.com", pinyin: "ymx" },
  { id: "usMETA", market: "US", exchange: "美股", code: "META", symbol: "META.US", secid: "105.META", tencentCode: "usMETA", name: "Meta", enName: "Meta Platforms", pinyin: "meta" },
  { id: "usTSM", market: "US", exchange: "美股", code: "TSM", symbol: "TSM.US", secid: "106.TSM", tencentCode: "usTSM", name: "台积电", enName: "TSMC", pinyin: "tjd" },
  { id: "usAVGO", market: "US", exchange: "美股", code: "AVGO", symbol: "AVGO.US", secid: "105.AVGO", tencentCode: "usAVGO", name: "博通", enName: "Broadcom Inc.", pinyin: "bt" },
  { id: "usAMD", market: "US", exchange: "美股", code: "AMD", symbol: "AMD.US", secid: "105.AMD", tencentCode: "usAMD", name: "超威半导体", enName: "AMD", pinyin: "cw" },
  { id: "usNFLX", market: "US", exchange: "美股", code: "NFLX", symbol: "NFLX.US", secid: "105.NFLX", tencentCode: "usNFLX", name: "奈飞", enName: "Netflix Inc.", pinyin: "nf" },
  { id: "usBABA", market: "US", exchange: "美股", code: "BABA", symbol: "BABA.US", secid: "106.BABA", tencentCode: "usBABA", name: "阿里巴巴", enName: "Alibaba ADR", pinyin: "albb" },
  { id: "usPDD", market: "US", exchange: "美股", code: "PDD", symbol: "PDD.US", secid: "105.PDD", tencentCode: "usPDD", name: "拼多多", enName: "PDD Holdings", pinyin: "pdd" },
  { id: "usCOIN", market: "US", exchange: "美股", code: "COIN", symbol: "COIN.US", secid: "105.COIN", tencentCode: "usCOIN", name: "Coinbase", enName: "Coinbase Global", pinyin: "coinbase" },
  { id: "usPLTR", market: "US", exchange: "美股", code: "PLTR", symbol: "PLTR.US", secid: "105.PLTR", tencentCode: "usPLTR", name: "Palantir", enName: "Palantir Technologies", pinyin: "palantir" },
  { id: "usQQQ", market: "US", exchange: "美ETF", code: "QQQ", symbol: "QQQ.US", secid: "105.QQQ", tencentCode: "usQQQ", name: "纳指100ETF", enName: "Invesco QQQ", pinyin: "qqq" },
  { id: "usSPY", market: "US", exchange: "美ETF", code: "SPY", symbol: "SPY.US", secid: "107.SPY", tencentCode: "usSPY", name: "标普500ETF", enName: "SPDR S&P 500 ETF", pinyin: "spy" },

  // Cryptocurrencies (加密货币)
  { id: "crypto_BTC", market: "CRYPTO", exchange: "加密", code: "BTC", symbol: "BTC/USDT", binancePair: "BTCUSDT", cgId: "bitcoin", name: "比特币", enName: "Bitcoin", pinyin: "btb" },
  { id: "crypto_ETH", market: "CRYPTO", exchange: "加密", code: "ETH", symbol: "ETH/USDT", binancePair: "ETHUSDT", cgId: "ethereum", name: "以太坊", enName: "Ethereum", pinyin: "ytf" },
  { id: "crypto_SOL", market: "CRYPTO", exchange: "加密", code: "SOL", symbol: "SOL/USDT", binancePair: "SOLUSDT", cgId: "solana", name: "索拉纳", enName: "Solana", pinyin: "sln" },
  { id: "crypto_BNB", market: "CRYPTO", exchange: "加密", code: "BNB", symbol: "BNB/USDT", binancePair: "BNBUSDT", cgId: "binancecoin", name: "币安币", enName: "BNB", pinyin: "bab" },
  { id: "crypto_XRP", market: "CRYPTO", exchange: "加密", code: "XRP", symbol: "XRP/USDT", binancePair: "XRPUSDT", cgId: "ripple", name: "瑞波币", enName: "XRP / Ripple", pinyin: "rbb" },
  { id: "crypto_DOGE", market: "CRYPTO", exchange: "加密", code: "DOGE", symbol: "DOGE/USDT", binancePair: "DOGEUSDT", cgId: "dogecoin", name: "狗狗币", enName: "Dogecoin", pinyin: "ggb" },
  { id: "crypto_ADA", market: "CRYPTO", exchange: "加密", code: "ADA", symbol: "ADA/USDT", binancePair: "ADAUSDT", cgId: "cardano", name: "艾达币", enName: "Cardano", pinyin: "adb" },
  { id: "crypto_TRX", market: "CRYPTO", exchange: "加密", code: "TRX", symbol: "TRX/USDT", binancePair: "TRXUSDT", cgId: "tron", name: "波场", enName: "TRON", pinyin: "bc" },
  { id: "crypto_AVAX", market: "CRYPTO", exchange: "加密", code: "AVAX", symbol: "AVAX/USDT", binancePair: "AVAXUSDT", cgId: "avalanche-2", name: "雪崩", enName: "Avalanche", pinyin: "xb" },
  { id: "crypto_SUI", market: "CRYPTO", exchange: "加密", code: "SUI", symbol: "SUI/USDT", binancePair: "SUIUSDT", cgId: "sui", name: "Sui", enName: "Sui Network", pinyin: "sui" },
  { id: "crypto_TON", market: "CRYPTO", exchange: "加密", code: "TON", symbol: "TON/USDT", binancePair: "TONUSDT", cgId: "the-open-network", name: "Toncoin", enName: "The Open Network", pinyin: "ton" },
  { id: "crypto_LINK", market: "CRYPTO", exchange: "加密", code: "LINK", symbol: "LINK/USDT", binancePair: "LINKUSDT", cgId: "chainlink", name: "Chainlink", enName: "Chainlink", pinyin: "link" },
  { id: "crypto_DOT", market: "CRYPTO", exchange: "加密", code: "DOT", symbol: "DOT/USDT", binancePair: "DOTUSDT", cgId: "polkadot", name: "波卡", enName: "Polkadot", pinyin: "bk" },
  { id: "crypto_LTC", market: "CRYPTO", exchange: "加密", code: "LTC", symbol: "LTC/USDT", binancePair: "LTCUSDT", cgId: "litecoin", name: "莱特币", enName: "Litecoin", pinyin: "ltb" },
  { id: "crypto_BCH", market: "CRYPTO", exchange: "加密", code: "BCH", symbol: "BCH/USDT", binancePair: "BCHUSDT", cgId: "bitcoin-cash", name: "比特币现金", enName: "Bitcoin Cash", pinyin: "btbxj" },
  { id: "crypto_SHIB", market: "CRYPTO", exchange: "加密", code: "SHIB", symbol: "SHIB/USDT", binancePair: "SHIBUSDT", cgId: "shiba-inu", name: "柴犬币", enName: "Shiba Inu", pinyin: "cqb" },
  { id: "crypto_PEPE", market: "CRYPTO", exchange: "加密", code: "PEPE", symbol: "PEPE/USDT", binancePair: "PEPEUSDT", cgId: "pepe", name: "Pepe", enName: "Pepe", pinyin: "pepe" },
  { id: "crypto_UNI", market: "CRYPTO", exchange: "加密", code: "UNI", symbol: "UNI/USDT", binancePair: "UNIUSDT", cgId: "uniswap", name: "Uniswap", enName: "Uniswap", pinyin: "uni" },
  { id: "crypto_NEAR", market: "CRYPTO", exchange: "加密", code: "NEAR", symbol: "NEAR/USDT", binancePair: "NEARUSDT", cgId: "near", name: "NEAR", enName: "NEAR Protocol", pinyin: "near" },
  { id: "crypto_APT", market: "CRYPTO", exchange: "加密", code: "APT", symbol: "APT/USDT", binancePair: "APTUSDT", cgId: "aptos", name: "Aptos", enName: "Aptos", pinyin: "apt" },
  { id: "crypto_TAO", market: "CRYPTO", exchange: "加密", code: "TAO", symbol: "TAO/USDT", binancePair: "TAOUSDT", cgId: "bittensor", name: "Bittensor", enName: "Bittensor", pinyin: "tao" },
  { id: "crypto_ARB", market: "CRYPTO", exchange: "加密", code: "ARB", symbol: "ARB/USDT", binancePair: "ARBUSDT", cgId: "arbitrum", name: "Arbitrum", enName: "Arbitrum", pinyin: "arb" },
  { id: "crypto_OP", market: "CRYPTO", exchange: "加密", code: "OP", symbol: "OP/USDT", binancePair: "OPUSDT", cgId: "optimism", name: "Optimism", enName: "Optimism", pinyin: "op" },
  { id: "crypto_AAVE", market: "CRYPTO", exchange: "加密", code: "AAVE", symbol: "AAVE/USDT", binancePair: "AAVEUSDT", cgId: "aave", name: "Aave", enName: "Aave", pinyin: "aave" },
  { id: "crypto_USDT", market: "CRYPTO", exchange: "加密", code: "USDT", symbol: "USDT/USD", binancePair: "", cgId: "tether", name: "泰达币", enName: "Tether", pinyin: "tdb" },
  { id: "crypto_BUSD", market: "CRYPTO", exchange: "加密", code: "BUSD", symbol: "BUSD/USD", binancePair: "", cgId: "binance-usd", name: "币安美元", enName: "Binance USD", pinyin: "bamy" },
];

export const QUICK_PICK_IDS = [
  "sh600519",
  "sz300750",
  "hk00700",
  "hk01810",
  "usNVDA",
  "usAAPL",
  "crypto_BTC",
  "crypto_ETH",
  "crypto_SOL",
];

const CATALOG_BY_ID = new Map(BILINGUAL_CATALOG.map((item) => [item.id, item]));
// An explicit empty pair uses the USD feed only. Older watchlist entries
// may not contain this field, so fall back to the catalog before deriving it.
function binancePairFor(stock) {
  const pair = stock.binancePair ?? CATALOG_BY_ID.get(stock.id)?.binancePair;
  return (pair ?? (stock.code ? stock.code + "USDT" : "")).toUpperCase();
}

// Session cache for coins discovered not to have a Binance USDT spot pair
const unsupportedBinancePairs = new Set();

export function currencyForMarket(market) {
  if (market === "HK") return "HK$";
  if (market === "US" || market === "CRYPTO") return "$";
  return "¥";
}

export function priceDecimals(stock, price) {
  if (!stock) return 2;
  if (stock.market === "CRYPTO") {
    if (typeof price !== "number" || !Number.isFinite(price) || price <= 0) {
      return 2;
    }
    if (price >= 1) return 2;
    if (price >= 0.05) return 4;
    if (price >= 0.0005) return 6;
    return 8;
  }
  if (stock.market === "CN" && /^(51|56|58|15|16|50)/.test(stock.code)) {
    return 3;
  }
  if (typeof price === "number" && Number.isFinite(price) && price > 0) {
    if (price < 1) return 3;
    const third = Math.round(price * 1000) % 10;
    if (stock.market === "HK" && third !== 0) return 3;
  }
  return 2;
}

export function formatLargeNumber(num, suffix = "") {
  if (typeof num !== "number" || !Number.isFinite(num) || num <= 0) {
    return "—";
  }
  if (num >= 1e12) return `${(num / 1e12).toFixed(2)}万亿${suffix}`;
  if (num >= 1e8) return `${(num / 1e8).toFixed(num >= 1e10 ? 1 : 2)}亿${suffix}`;
  if (num >= 1e4) return `${(num / 1e4).toFixed(1)}万${suffix}`;
  if (num >= 100) return `${Math.round(num)}${suffix}`;
  return `${num.toFixed(2)}${suffix}`;
}

export function formatVolume(vol, market, code = "") {
  if (typeof vol !== "number" || !Number.isFinite(vol) || vol <= 0) {
    return "—";
  }
  if (market === "CRYPTO") {
    return formatLargeNumber(vol, code ? ` ${code}` : "");
  }
  const unit = market === "CN" ? "手" : "股";
  return formatLargeNumber(vol, unit);
}

function toFiniteNumber(val) {
  if (typeof val === "number") {
    return Number.isFinite(val) ? val : null;
  }
  if (typeof val === "string") {
    const trimmed = val.trim();
    if (!trimmed || trimmed === "-") return null;
    const n = Number(trimmed);
    return Number.isFinite(n) ? n : null;
  }
  return null;
}

/**
 * Strip user-typed ticker decorations (`$AAPL`, `$BTC`, `BTC/USDT`, `sh600519`,
 * `600519.SH`, `00700.HK`) into a clean search keyword and optional market hint.
 */
export function normalizeSearchInput(raw) {
  const trimmed = String(raw ?? "").trim();
  if (!trimmed) return { keyword: "", hintedMarket: null };

  // Parse explicit pairs before treating a dollar prefix as a US cashtag.
  const cashtag = trimmed.startsWith("$");
  const symbol = (cashtag ? trimmed.slice(1) : trimmed).trim().toUpperCase();
  const pair = /^([A-Z0-9]{2,10})(?:[-/](?:USDT?|BUSD)|\.CRYPTO)$/.exec(symbol);
  if (pair) return { keyword: pair[1], hintedMarket: "CRYPTO" };

  const compact = /^([A-Z]{2,10})USDT?$/.exec(symbol);
  if (compact && (cashtag || CATALOG_BY_ID.has("crypto_" + compact[1]))) {
    return { keyword: compact[1], hintedMarket: "CRYPTO" };
  }
  if (cashtag && symbol) {
    return {
      keyword: symbol,
      hintedMarket: CATALOG_BY_ID.has("crypto_" + symbol) ? "CRYPTO" : "US",
    };
  }

  // `sh600519` / `sz002594` / `bj832566`
  const cnPrefixed = /^(sh|sz|bj)(\d{6})$/i.exec(trimmed);
  if (cnPrefixed) {
    return { keyword: cnPrefixed[2], hintedMarket: "CN" };
  }

  // `600519.SH` / `002594.SZ`
  const cnSuffixed = /^(\d{6})\.(sh|sz|bj)$/i.exec(trimmed);
  if (cnSuffixed) {
    return { keyword: cnSuffixed[1], hintedMarket: "CN" };
  }

  // `hk00700` / `00700.HK` / `700.HK`
  const hkPrefixed = /^hk(\d{1,5})$/i.exec(trimmed);
  if (hkPrefixed) {
    return { keyword: hkPrefixed[1].padStart(5, "0"), hintedMarket: "HK" };
  }
  const hkSuffixed = /^(\d{1,5})\.hk$/i.exec(trimmed);
  if (hkSuffixed) {
    return { keyword: hkSuffixed[1].padStart(5, "0"), hintedMarket: "HK" };
  }

  // `NVDA.US`
  const usSuffixed = /^([a-z]{1,5}(?:\.[a-z])?)\.us$/i.exec(trimmed);
  if (usSuffixed) {
    return { keyword: usSuffixed[1].toUpperCase(), hintedMarket: "US" };
  }

  return { keyword: trimmed, hintedMarket: null };
}

/**
 * Normalize an Eastmoney suggest item into our canonical StockMetadata shape.
 */
export function normalizeEastmoneySuggestItem(item) {
  if (!item || typeof item !== "object") return null;

  const rawCode = String(item.Code ?? "").trim();
  const name = String(item.Name ?? "").trim();
  const mktNum = String(item.MktNum ?? "").trim();
  const quoteId = String(
    item.QuoteID ?? (mktNum && rawCode ? `${mktNum}.${rawCode}` : ""),
  ).trim();
  const typeName = String(item.SecurityTypeName ?? "").trim();
  const classify = String(item.Classify ?? "").trim();
  const pinyin = String(item.PinYin ?? "").trim().toLowerCase();

  if (!rawCode || !name) return null;
  if (/期权|期货|债|权证|牛熊|涡轮|外汇/.test(typeName)) {
    return null;
  }

  let market = null;
  let exchange = "";
  let id = "";
  let code = rawCode;
  let symbol = "";
  let tencentCode = "";
  let secid = quoteId;

  if (mktNum === "1" || (classify === "AStock" && /^[569]/.test(rawCode))) {
    if (
      !/^(?:AStock|Index|Fund)$/i.test(classify) &&
      !/沪|指数|ETF|基金|A股/.test(typeName)
    ) {
      if (!/^\d{6}$/.test(rawCode)) return null;
    }
    market = "CN";
    exchange = /ETF|基金/.test(typeName)
      ? "沪ETF"
      : /指数/.test(typeName)
        ? "沪指"
        : "沪A";
    id = `sh${rawCode}`;
    symbol = `${rawCode}.SH`;
    tencentCode = `sh${rawCode}`;
    secid = `1.${rawCode}`;
  } else if (mktNum === "0") {
    if (!/^\d{6}$/.test(rawCode)) return null;
    const isBj = /^(43|83|87|92)/.test(rawCode) || /京|北/.test(typeName);
    market = "CN";
    exchange = isBj
      ? "北A"
      : /ETF|基金/.test(typeName)
        ? "深ETF"
        : /指数/.test(typeName)
          ? "深指"
          : "深A";
    const prefix = isBj ? "bj" : "sz";
    id = `${prefix}${rawCode}`;
    symbol = `${rawCode}.${isBj ? "BJ" : "SZ"}`;
    tencentCode = `${prefix}${rawCode}`;
    secid = `0.${rawCode}`;
  } else if (mktNum === "116" || classify === "HK" || /港股/.test(typeName)) {
    if (!/^\d{1,5}$/.test(rawCode)) return null;
    code = rawCode.padStart(5, "0");
    market = "HK";
    exchange = "港股";
    id = `hk${code}`;
    symbol = `${code}.HK`;
    tencentCode = `hk${code}`;
    secid = `116.${code}`;
  } else if (
    mktNum === "105" ||
    mktNum === "106" ||
    mktNum === "107" ||
    classify === "UsStock" ||
    /美股/.test(typeName)
  ) {
    code = rawCode.replace(/_/g, ".").toUpperCase();
    if (!/^[A-Z]{1,6}(?:\.[A-Z])?$/.test(code)) return null;
    market = "US";
    exchange = /ETF/.test(typeName) ? "美ETF" : "美股";
    id = `us${code}`;
    symbol = `${code}.US`;
    tencentCode = `us${code}`;
    secid = mktNum ? `${mktNum}.${rawCode}` : `105.${rawCode}`;
  } else {
    return null;
  }

  const preset = CATALOG_BY_ID.get(id);
  return {
    id,
    market,
    exchange: preset?.exchange ?? exchange,
    code,
    symbol,
    secid,
    tencentCode,
    name: preset?.name ?? name,
    enName: preset?.enName ?? "",
    pinyin: pinyin || preset?.pinyin || "",
    currency: currencyForMarket(market),
  };
}

/**
 * Normalize CoinGecko `/api/v3/search` response coins into canonical CRYPTO items.
 */
export function parseCoinGeckoSearch(payload) {
  const coins = payload?.coins;
  if (!Array.isArray(coins)) return [];

  const seenSymbols = new Set();
  const results = [];

  for (const coin of coins) {
    if (!coin || !coin.symbol || !coin.id) continue;
    const code = String(coin.symbol).trim().toUpperCase();
    if (!/^[A-Z0-9]{2,12}$/.test(code)) continue;
    if (code === "USDT" || code === "USDC" || code === "FDUSD" || code === "DAI") {
      continue;
    }
    // Keep highest market-cap-ranked coin per ticker symbol to avoid wrapped duplicates
    if (seenSymbols.has(code)) continue;
    seenSymbols.add(code);

    const id = `crypto_${code}`;
    const preset = CATALOG_BY_ID.get(id);
    const enName = String(coin.name ?? preset?.enName ?? code).trim();
    results.push({
      id,
      market: "CRYPTO",
      exchange: "加密",
      code,
      symbol: preset?.symbol ?? `${code}/USDT`,
      binancePair: preset?.binancePair ?? `${code}USDT`,
      cgId: String(coin.id).trim(),
      secid: "",
      tencentCode: "",
      name: preset?.name ?? enName,
      enName: preset?.name ? enName : "",
      pinyin: preset?.pinyin ?? code.toLowerCase(),
      currency: "$",
    });
  }

  return results;
}

/**
 * Decode `\uXXXX` unicode escapes in Tencent Smartbox payload (`v_hint="..."`).
 */
export function parseTencentSmartbox(body) {
  if (typeof body !== "string" || !body) return [];
  const match = /v_hint="([^"]*)"/.exec(body);
  if (!match || !match[1] || match[1] === "N") return [];

  const decoded = match[1].replace(/\\u([0-9a-fA-F]{4})/g, (_, hex) =>
    String.fromCharCode(parseInt(hex, 16)),
  );

  const items = [];
  for (const entry of decoded.split("^")) {
    const parts = entry.split("~");
    if (parts.length < 5) continue;
    const [rawMkt, rawCode, rawName, rawPinyin, rawType] = parts;
    const mkt = rawMkt.trim().toLowerCase();
    const type = rawType.trim().toUpperCase();

    if (type && !/^(GP|ETF|ZS|JJ)/.test(type)) continue;

    let market = null;
    let exchange = "";
    let code = rawCode.trim();
    let id = "";
    let symbol = "";
    let secid = "";
    let tencentCode = "";

    if (mkt === "sh" || mkt === "sz" || mkt === "bj") {
      if (!/^\d{6}$/.test(code)) continue;
      market = "CN";
      exchange = mkt === "sh" ? "沪A" : mkt === "bj" ? "北A" : "深A";
      if (type === "ZS") exchange = mkt === "sh" ? "沪指" : "深指";
      if (type === "ETF" || type === "JJ") {
        exchange = mkt === "sh" ? "沪ETF" : "深ETF";
      }
      id = `${mkt}${code}`;
      symbol = `${code}.${mkt.toUpperCase()}`;
      secid = `${mkt === "sh" ? "1" : "0"}.${code}`;
      tencentCode = `${mkt}${code}`;
    } else if (mkt === "hk") {
      if (!/^\d{1,5}$/.test(code)) continue;
      code = code.padStart(5, "0");
      market = "HK";
      exchange = "港股";
      id = `hk${code}`;
      symbol = `${code}.HK`;
      secid = `116.${code}`;
      tencentCode = `hk${code}`;
    } else if (mkt === "us") {
      code = code.replace(/\.(OQ|N|AM|PS|PK|ARC|US)$/i, "").toUpperCase();
      if (!/^[A-Z]{1,6}(?:\.[A-Z])?$/.test(code)) continue;
      market = "US";
      exchange = "美股";
      id = `us${code}`;
      symbol = `${code}.US`;
      secid = CATALOG_BY_ID.get(id)?.secid ?? "";
      tencentCode = `us${code}`;
    } else {
      continue;
    }

    const preset = CATALOG_BY_ID.get(id);
    items.push({
      id,
      market,
      exchange: preset?.exchange ?? exchange,
      code,
      symbol,
      secid: secid || preset?.secid || "",
      tencentCode,
      name: rawName.trim() || preset?.name || code,
      enName: preset?.enName ?? "",
      pinyin: (rawPinyin || preset?.pinyin || "").trim().toLowerCase(),
      currency: currencyForMarket(market),
    });
  }

  return items;
}

export function searchLocalCatalog(query, scope = "ALL") {
  return catalogSearch(query, scope).localMatches;
}

function catalogSearch(query, scope) {
  const { keyword, hintedMarket } = normalizeSearchInput(query);
  const effectiveScope = scope !== "ALL" ? scope : hintedMarket || "ALL";
  const needle = keyword.toLowerCase();

  const localMatches = BILINGUAL_CATALOG.filter((item) => {
    if (effectiveScope !== "ALL" && item.market !== effectiveScope) return false;
    if (!needle) return true;
    return (
      item.code.toLowerCase().includes(needle) ||
      // Quote currencies alone should not match every trading pair.
      ((item.market !== "CRYPTO" || needle.includes("/")) &&
        item.symbol.toLowerCase().includes(needle)) ||
      item.name.toLowerCase().includes(needle) ||
      item.enName.toLowerCase().includes(needle) ||
      item.pinyin.toLowerCase().includes(needle)
    );
  }).map((item) => ({
    ...item,
    currency: currencyForMarket(item.market),
  }));
  return { keyword, effectiveScope, localMatches };
}

async function searchRemoteEquities(httpFetch, keyword, localMatches, effectiveScope) {
  const results = [];
  const remoteQueries = [keyword];
  const equityLocals = localMatches.filter((m) => m.market !== "CRYPTO");
  if (/^[a-zA-Z\s.&-]+$/.test(keyword) && equityLocals.length > 0) {
    const topPreset = equityLocals[0];
    if (topPreset.code.toLowerCase() !== keyword.toLowerCase()) {
      remoteQueries.push(topPreset.code);
    }
  }

  let eastmoneySucceeded = false;
  for (const q of remoteQueries.slice(0, 2)) {
    try {
      const url =
        `https://searchapi.eastmoney.com/api/suggest/get?input=${encodeURIComponent(q)}` +
        `&type=14&token=${EASTMONEY_TOKEN}&count=20`;
      const res = await httpFetch(url);
      if (res.ok) {
        const payload = res.json();
        const rows = payload?.QuotationCodeTable?.Data;
        if (Array.isArray(rows)) {
          eastmoneySucceeded = true;
          for (const row of rows) {
            const norm = normalizeEastmoneySuggestItem(row);
            if (!norm) continue;
            if (effectiveScope !== "ALL" && norm.market !== effectiveScope) continue;
            results.push(norm);
          }
        }
      }
    } catch {
      // Fallback below
    }
  }

  if (!eastmoneySucceeded || results.length < 2) {
    try {
      const url = `https://smartbox.gtimg.cn/s3/?v=2&t=all&c=1&q=${encodeURIComponent(keyword)}`;
      const res = await httpFetch(url);
      if (res.ok) {
        for (const norm of parseTencentSmartbox(res.body)) {
          if (effectiveScope !== "ALL" && norm.market !== effectiveScope) continue;
          results.push(norm);
        }
      }
    } catch {
      // Ignore
    }
  }

  return results;
}

async function searchRemoteCrypto(httpFetch, keyword, localMatches) {
  const results = [];
  const cryptoLocals = localMatches.filter((m) => m.market === "CRYPTO");
  // Translate Chinese crypto search (e.g. "瑞波" -> "XRP") for CoinGecko if matched locally
  const remoteQuery =
    /[\u4e00-\u9fff]/.test(keyword) && cryptoLocals.length > 0
      ? cryptoLocals[0].code
      : keyword;

  try {
    const url = `https://api.coingecko.com/api/v3/search?query=${encodeURIComponent(remoteQuery)}`;
    const res = await httpFetch(url);
    if (res.ok) {
      results.push(...parseCoinGeckoSearch(res.json()).slice(0, 12));
    }
  } catch {
    // Fallback to direct Binance Spot symbol probe below
  }

  // Direct Binance USDT pair probe when CoinGecko fails or user typed an exact ticker (e.g. "WIF", "PENDLE")
  if (results.length === 0 && /^[a-zA-Z0-9]{2,10}$/.test(remoteQuery)) {
    const code = remoteQuery.toUpperCase();
    if (code !== "USDT" && !cryptoLocals.some((c) => c.code === code)) {
      try {
        const pair = `${code}USDT`;
        const url = `https://data-api.binance.vision/api/v3/ticker/24hr?symbol=${encodeURIComponent(pair)}`;
        const res = await httpFetch(url);
        if (res.ok) {
          const data = res.json();
          if (data && data.symbol === pair && toFiniteNumber(data.lastPrice) > 0) {
            results.push({
              id: `crypto_${code}`,
              market: "CRYPTO",
              exchange: "加密",
              code,
              symbol: `${code}/USDT`,
              binancePair: pair,
              cgId: "",
              secid: "",
              tencentCode: "",
              name: code,
              enName: `${code} Spot`,
              pinyin: code.toLowerCase(),
              currency: "$",
            });
          }
        }
      } catch {
        // Ignore
      }
    }
  }

  return results;
}

/**
 * Search stocks & cryptocurrencies across A股, 港股, 美股, 加密 by CN/EN name, code, or pinyin.
 */
export async function searchStocks(httpFetch, rawQuery, scope = "ALL") {
  const { keyword, effectiveScope, localMatches } = catalogSearch(rawQuery, scope);
  if (!keyword) {
    return localMatches.slice(0, 14);
  }

  const merged = new Map();
  for (const item of localMatches) {
    merged.set(item.id, item);
  }

  const wantEquities = effectiveScope !== "CRYPTO";
  // Skip CoinGecko when user typed a 6-digit pure A-share number in ALL mode
  const wantCrypto =
    effectiveScope === "CRYPTO" ||
    (effectiveScope === "ALL" && !/^\d{5,6}$/.test(keyword));

  const [equityItems, cryptoItems] = await Promise.all([
    wantEquities
      ? searchRemoteEquities(httpFetch, keyword, localMatches, effectiveScope)
      : Promise.resolve([]),
    wantCrypto
      ? searchRemoteCrypto(httpFetch, keyword, localMatches)
      : Promise.resolve([]),
  ]);

  for (const norm of [...equityItems, ...cryptoItems]) {
    if (!merged.has(norm.id)) {
      merged.set(norm.id, norm);
    } else {
      const existing = merged.get(norm.id);
      if (!existing.secid && norm.secid) existing.secid = norm.secid;
      if (!existing.cgId && norm.cgId) existing.cgId = norm.cgId;
    }
  }

  const needle = keyword.toLowerCase();
  return Array.from(merged.values())
    .sort((a, b) => scoreSearchMatch(b, needle) - scoreSearchMatch(a, needle))
    .slice(0, 22);
}

function scoreSearchMatch(item, needle) {
  const code = item.code.toLowerCase();
  const name = item.name.toLowerCase();
  const en = (item.enName || "").toLowerCase();
  const py = (item.pinyin || "").toLowerCase();
  if (code === needle || item.symbol.toLowerCase() === needle) return 100;
  if (name === needle || py === needle || en === needle) return 95;
  if (code.startsWith(needle)) return 85;
  if (name.startsWith(needle) || py.startsWith(needle) || en.startsWith(needle)) {
    return 80;
  }
  if (name.includes(needle) || en.includes(needle)) return 70;
  return 60;
}

const marketClocks = new Map();

/**
 * Compute exchange trading session status (`24H 交易` for CRYPTO; real exchange
 * timezones `Asia/Shanghai` for CN/HK and `America/New_York` for US).
 */
export function getMarketTradingStatus(market, now = new Date()) {
  if (market === "CRYPTO") {
    return { label: "24H 交易", kind: "live" };
  }
  try {
    const tz = market === "US" ? "America/New_York" : "Asia/Shanghai";
    if (!marketClocks.has(tz)) {
      marketClocks.set(tz, new Intl.DateTimeFormat("en-US", {
        timeZone: tz,
        weekday: "short",
        hour: "2-digit",
        minute: "2-digit",
        hour12: false,
      }));
    }
    const map = {};
    for (const p of marketClocks.get(tz).formatToParts(now)) map[p.type] = p.value;
    const weekday = map.weekday;
    if (weekday === "Sat" || weekday === "Sun") {
      return { label: "周末休市", kind: "closed" };
    }
    const hh = Number(map.hour) % 24;
    const mm = Number(map.minute);
    const mins = hh * 60 + mm;

    if (market === "CN") {
      if (mins >= 555 && mins < 570) return { label: "集合竞价", kind: "ext" };
      if ((mins >= 570 && mins <= 690) || (mins >= 780 && mins <= 900)) {
        return { label: "交易中", kind: "live" };
      }
      if (mins > 690 && mins < 780) return { label: "午间休市", kind: "closed" };
      return { label: mins < 555 ? "未开盘" : "已收盘", kind: "closed" };
    }

    if (market === "HK") {
      if (mins >= 540 && mins < 570) return { label: "盘前竞价", kind: "ext" };
      if ((mins >= 570 && mins <= 720) || (mins >= 780 && mins <= 960)) {
        return { label: "交易中", kind: "live" };
      }
      if (mins > 720 && mins < 780) return { label: "午间休市", kind: "closed" };
      if (mins > 960 && mins <= 970) return { label: "收市竞价", kind: "ext" };
      return { label: mins < 540 ? "未开盘" : "已收盘", kind: "closed" };
    }

    // US (America/New_York)
    if (mins >= 240 && mins < 570) return { label: "美股盘前", kind: "ext" };
    if (mins >= 570 && mins < 960) return { label: "交易中", kind: "live" };
    if (mins >= 960 && mins < 1200) return { label: "美股盘后", kind: "ext" };
    return { label: "已收盘", kind: "closed" };
  } catch {
    return { label: "实时", kind: "live" };
  }
}

/**
 * Parse Binance `/api/v3/ticker/24hr` single object or array response.
 */
export function parseBinance24hrTickers(payload) {
  const byPair = new Map();
  const rows = Array.isArray(payload)
    ? payload
    : payload && typeof payload === "object" && payload.symbol
      ? [payload]
      : [];

  for (const row of rows) {
    const pair = String(row.symbol ?? "").trim().toUpperCase();
    const price = toFiniteNumber(row.lastPrice);
    if (!pair || price === null || price <= 0) continue;

    const open = toFiniteNumber(row.openPrice) ?? price;
    const high = toFiniteNumber(row.highPrice) ?? price;
    const low = toFiniteNumber(row.lowPrice) ?? price;
    const diff = toFiniteNumber(row.priceChange) ?? price - open;
    const pct =
      toFiniteNumber(row.priceChangePercent) ??
      (open > 0 ? ((price - open) / open) * 100 : 0);

    byPair.set(pair, {
      name: pair.replace(/USDT$/, ""),
      price,
      prevClose: open, // 24h rolling open serves as baseline
      open,
      high: high > 0 ? high : price,
      low: low > 0 ? low : price,
      diff,
      pct,
      volume: toFiniteNumber(row.volume),
      turnover: toFiniteNumber(row.quoteVolume),
      turnoverRate: null,
      mktCap: null,
    });
  }

  return byPair;
}

/**
 * Parse CoinGecko `/api/v3/coins/markets` array response.
 */
export function parseCoinGeckoMarkets(payload) {
  const byCgId = new Map();
  if (!Array.isArray(payload)) return byCgId;

  for (const row of payload) {
    if (!row || !row.id) continue;
    const price = toFiniteNumber(row.current_price);
    if (price === null || price <= 0) continue;

    const diff = toFiniteNumber(row.price_change_24h) ?? 0;
    const open = price - diff > 0 ? price - diff : price;
    const pct =
      toFiniteNumber(row.price_change_percentage_24h) ??
      (open > 0 ? (diff / open) * 100 : 0);

    byCgId.set(String(row.id).toLowerCase(), {
      name: String(row.name ?? ""),
      price,
      prevClose: open,
      open,
      high: toFiniteNumber(row.high_24h) ?? price,
      low: toFiniteNumber(row.low_24h) ?? price,
      diff,
      pct,
      volume: null,
      turnover: toFiniteNumber(row.total_volume),
      turnoverRate: null,
      mktCap: toFiniteNumber(row.market_cap),
    });
  }

  return byCgId;
}

/**
 * Parse Tencent `qt.gtimg.cn` batch quote response.
 */
export function parseTencentQuotes(body) {
  const quotesByTencentCode = new Map();
  if (typeof body !== "string" || !body) return quotesByTencentCode;

  const regex = /v_([a-zA-Z0-9._]+)="([^"]*)";/g;
  let match;
  while ((match = regex.exec(body)) !== null) {
    const rawKey = match[1];
    const fields = match[2].split("~");
    if (fields.length < 35) continue;

    const name = fields[1]?.trim() || "";
    const prevClose = toFiniteNumber(fields[4]) ?? 0;
    const rawPrice = toFiniteNumber(fields[3]);
    const price = rawPrice && rawPrice > 0 ? rawPrice : prevClose;
    const open = toFiniteNumber(fields[5]) ?? prevClose;
    const high = toFiniteNumber(fields[33]) ?? price;
    const low = toFiniteNumber(fields[34]) ?? price;
    const diff =
      toFiniteNumber(fields[31]) ?? (prevClose > 0 ? price - prevClose : 0);
    const pct =
      toFiniteNumber(fields[32]) ??
      (prevClose > 0 ? ((price - prevClose) / prevClose) * 100 : 0);

    const isCn = /^(sh|sz|bj)/i.test(rawKey);
    const isHk = /^hk/i.test(rawKey);
    const rawVol = toFiniteNumber(fields[6]);
    const rawTurnover = toFiniteNumber(fields[37]);
    const turnoverRate = toFiniteNumber(fields[38]);
    const mktCapYi = toFiniteNumber(fields[45]);

    const turnoverAmount =
      rawTurnover === null
        ? null
        : isCn || isHk
          ? rawTurnover * 10_000
          : rawTurnover;

    quotesByTencentCode.set(rawKey.toLowerCase(), {
      name,
      price,
      prevClose,
      open,
      high: high > 0 ? high : price,
      low: low > 0 ? low : price,
      diff,
      pct,
      volume: rawVol,
      turnover: turnoverAmount,
      turnoverRate,
      mktCap: mktCapYi !== null && mktCapYi > 0 ? mktCapYi * 1e8 : null,
    });
  }

  return quotesByTencentCode;
}

/**
 * Parse Eastmoney `ulist.np/get` batch quote JSON payload.
 */
export function parseEastmoneyBatchQuotes(payload) {
  const bySecid = new Map();
  const diffList = payload?.data?.diff;
  if (!Array.isArray(diffList)) return bySecid;

  for (const row of diffList) {
    if (!row || row.f12 === undefined || row.f13 === undefined) continue;
    const code = String(row.f12).trim();
    const mkt = String(row.f13).trim();
    const secid = `${mkt}.${code}`;

    const prevClose = toFiniteNumber(row.f18) ?? 0;
    const rawPrice = toFiniteNumber(row.f2);
    const price = rawPrice !== null && rawPrice > 0 ? rawPrice : prevClose;
    const diff =
      toFiniteNumber(row.f4) ?? (prevClose > 0 ? price - prevClose : 0);
    const pct =
      toFiniteNumber(row.f3) ??
      (prevClose > 0 ? ((price - prevClose) / prevClose) * 100 : 0);

    const open = toFiniteNumber(row.f17) ?? prevClose;
    const high = toFiniteNumber(row.f15) ?? price;
    const low = toFiniteNumber(row.f16) ?? price;

    bySecid.set(secid.toUpperCase(), {
      secid,
      name: typeof row.f14 === "string" ? row.f14.trim() : "",
      price,
      prevClose,
      open: open > 0 ? open : price,
      high: high > 0 ? high : price,
      low: low > 0 ? low : price,
      diff,
      pct,
      volume: toFiniteNumber(row.f5),
      turnover: toFiniteNumber(row.f6),
      turnoverRate: toFiniteNumber(row.f8),
      mktCap: toFiniteNumber(row.f20),
    });
  }

  return bySecid;
}

async function fetchEquityQuotesBatch(httpFetch, equityTargets, quotes, resolvedSecids) {
  if (equityTargets.length === 0) return;

  const secidSet = new Set();
  for (const item of equityTargets) {
    if (item.secid) {
      secidSet.add(item.secid);
    } else if (item.market === "US" && item.code) {
      const emCode = item.code.replace(/\./g, "_");
      secidSet.add(`105.${emCode}`);
      secidSet.add(`106.${emCode}`);
      secidSet.add(`107.${emCode}`);
    }
  }

  if (secidSet.size > 0) {
    try {
      const secidsParam = Array.from(secidSet).join(",");
      const url =
        `https://push2.eastmoney.com/api/qt/ulist.np/get?fltt=2&invt=2` +
        `&ut=${EASTMONEY_UT}` +
        `&fields=f2,f3,f4,f5,f6,f8,f12,f13,f14,f15,f16,f17,f18,f20` +
        `&secids=${encodeURIComponent(secidsParam)}`;
      const res = await httpFetch(url);
      if (res.ok) {
        const bySecid = parseEastmoneyBatchQuotes(res.json());
        for (const item of equityTargets) {
          let hit = item.secid ? bySecid.get(item.secid.toUpperCase()) : null;
          if (!hit && item.market === "US" && item.code) {
            const emCode = item.code.replace(/\./g, "_").toUpperCase();
            hit =
              bySecid.get(`105.${emCode}`) ||
              bySecid.get(`106.${emCode}`) ||
              bySecid.get(`107.${emCode}`);
            if (hit?.secid) {
              resolvedSecids.set(item.id, hit.secid);
            }
          }
          if (hit && hit.price > 0) {
            quotes.set(item.id, hit);
          }
        }
      }
    } catch {
      // Fallback to Tencent below
    }
  }

  const missing = equityTargets.filter(
    (item) => !quotes.has(item.id) && item.tencentCode,
  );
  if (missing.length > 0) {
    try {
      const codes = missing.map((item) => item.tencentCode).join(",");
      const url = `https://qt.gtimg.cn/q=${encodeURIComponent(codes)}`;
      const res = await httpFetch(url);
      if (res.ok) {
        const tMap = parseTencentQuotes(res.body);
        for (const item of missing) {
          const hit = tMap.get(item.tencentCode.toLowerCase());
          if (hit && hit.price > 0) {
            quotes.set(item.id, hit);
          }
        }
      }
    } catch {
      // Ignore
    }
  }
}

async function fetchCryptoQuotesBatch(httpFetch, cryptoTargets, quotes) {
  if (cryptoTargets.length === 0) return;

  const pairToItems = new Map();
  for (const item of cryptoTargets) {
    const pair = binancePairFor(item);
    if (!pair || unsupportedBinancePairs.has(pair)) continue;
    if (!pairToItems.has(pair)) pairToItems.set(pair, []);
    pairToItems.get(pair).push(item);
  }

  const pairs = Array.from(pairToItems.keys());
  if (pairs.length > 0) {
    try {
      const url =
        pairs.length === 1
          ? `https://data-api.binance.vision/api/v3/ticker/24hr?symbol=${encodeURIComponent(pairs[0])}`
          : `https://data-api.binance.vision/api/v3/ticker/24hr?symbols=${encodeURIComponent(JSON.stringify(pairs))}`;
      const res = await httpFetch(url);
      if (res.ok) {
        const byPair = parseBinance24hrTickers(res.json());
        for (const [pair, items] of pairToItems.entries()) {
          const hit = byPair.get(pair);
          if (hit) {
            for (const item of items) quotes.set(item.id, hit);
          }
        }
      } else if (res.status === 400 && pairs.length > 1) {
        // One of the pairs is not listed on Binance Spot; probe individually once
        await Promise.all(
          pairs.map(async (pair) => {
            try {
              const singleRes = await httpFetch(
                `https://data-api.binance.vision/api/v3/ticker/24hr?symbol=${encodeURIComponent(pair)}`,
              );
              if (singleRes.ok) {
                const hit = parseBinance24hrTickers(singleRes.json()).get(pair);
                if (hit) {
                  for (const item of pairToItems.get(pair)) {
                    quotes.set(item.id, hit);
                  }
                }
              } else if (singleRes.status === 400) {
                unsupportedBinancePairs.add(pair);
              }
            } catch {
              // Ignore
            }
          }),
        );
      }
    } catch {
      // Fallback to CoinGecko below
    }
  }

  // Fallback for CoinGecko-only tokens or when Binance Vision is unreachable
  const missingCg = cryptoTargets.filter((item) => !quotes.has(item.id) && item.cgId);
  if (missingCg.length > 0) {
    try {
      const cgIds = Array.from(
        new Set(missingCg.map((item) => item.cgId.toLowerCase())),
      );
      const url =
        `https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd` +
        `&ids=${encodeURIComponent(cgIds.join(","))}&price_change_percentage=24h`;
      const res = await httpFetch(url);
      if (res.ok) {
        const byCg = parseCoinGeckoMarkets(res.json());
        for (const item of missingCg) {
          const hit = byCg.get(item.cgId.toLowerCase());
          if (hit) quotes.set(item.id, hit);
        }
      }
    } catch {
      // Ignore
    }
  }
}

/**
 * Fetch real-time quotes for all requested stocks & cryptocurrencies + core indices.
 */
export async function fetchBatchQuotes(httpFetch, items, includeIndices = true) {
  const targets = includeIndices ? [...items, ...CORE_INDICES] : [...items];
  if (targets.length === 0) {
    return { quotes: new Map(), resolvedSecids: new Map() };
  }

  const equityTargets = targets.filter((t) => t.market !== "CRYPTO");
  const cryptoTargets = targets.filter((t) => t.market === "CRYPTO");

  const quotes = new Map();
  const resolvedSecids = new Map();

  await Promise.all([
    fetchEquityQuotesBatch(httpFetch, equityTargets, quotes, resolvedSecids),
    fetchCryptoQuotesBatch(httpFetch, cryptoTargets, quotes),
  ]);

  return { quotes, resolvedSecids };
}

/**
 * Parse Binance `/api/v3/klines` array (`[[openTime, open, high, low, close, ...], ...]`).
 */
export function parseBinanceKlines(payload, range = "1D") {
  if (!Array.isArray(payload) || payload.length < 2) return null;
  const points = [];
  let firstOpen = null;

  for (const bar of payload) {
    if (!Array.isArray(bar) || bar.length < 5) continue;
    const ts = Number(bar[0]);
    const open = toFiniteNumber(bar[1]);
    const close = toFiniteNumber(bar[4]);
    if (close === null || close <= 0) continue;
    if (firstOpen === null && open !== null && open > 0) {
      firstOpen = open;
    }

    let label = "";
    if (Number.isFinite(ts) && ts > 0) {
      const d = new Date(ts);
      const mm = String(d.getMonth() + 1).padStart(2, "0");
      const dd = String(d.getDate()).padStart(2, "0");
      const hh = String(d.getHours()).padStart(2, "0");
      const mi = String(d.getMinutes()).padStart(2, "0");
      label = range === "1D" ? `${hh}:${mi}` : `${mm}-${dd} ${hh}:${mi}`.replace(" 00:00", "");
    }
    points.push({ label, price: close });
  }

  if (points.length < 2) return null;
  return { points, prevClose: firstOpen ?? points[0].price };
}

/**
 * Parse CoinGecko `/api/v3/coins/{id}/market_chart` (`{ prices: [[ts, price], ...] }`).
 */
export function parseCoinGeckoMarketChart(payload, range = "1D") {
  const prices = payload?.prices;
  if (!Array.isArray(prices) || prices.length < 2) return null;
  const points = [];
  for (const entry of prices) {
    if (!Array.isArray(entry) || entry.length < 2) continue;
    const ts = Number(entry[0]);
    const price = toFiniteNumber(entry[1]);
    if (price === null || price <= 0) continue;
    const d = new Date(ts);
    const mm = String(d.getMonth() + 1).padStart(2, "0");
    const dd = String(d.getDate()).padStart(2, "0");
    const hh = String(d.getHours()).padStart(2, "0");
    const mi = String(d.getMinutes()).padStart(2, "0");
    const label = range === "1D" ? hh + ":" + mi : mm + "-" + dd + " " + hh + ":" + mi;
    points.push({ label, price });
  }
  return points.length >= 2 ? { points, prevClose: points[0].price } : null;
}

async function fetchCryptoTrend(httpFetch, stock, range) {
  const pair = binancePairFor(stock);

  if (pair && !unsupportedBinancePairs.has(pair)) {
    try {
      const spec =
        range === "1D"
          ? { interval: "15m", limit: 96 }
          : range === "5D"
            ? { interval: "2h", limit: 60 }
            : { interval: "1d", limit: 30 };
      const url =
        `https://data-api.binance.vision/api/v3/klines?symbol=${encodeURIComponent(pair)}` +
        `&interval=${spec.interval}&limit=${spec.limit}`;
      const res = await httpFetch(url);
      if (res.ok) {
        const parsed = parseBinanceKlines(res.json(), range);
        if (parsed) return parsed;
      }
    } catch {
      // Fallback to CoinGecko below
    }
  }

  if (stock.cgId) {
    try {
      const days = range === "1D" ? 1 : range === "5D" ? 5 : 30;
      const url =
        `https://api.coingecko.com/api/v3/coins/${encodeURIComponent(stock.cgId)}` +
        `/market_chart?vs_currency=usd&days=${days}`;
      const res = await httpFetch(url);
      if (res.ok) {
        const parsed = parseCoinGeckoMarketChart(res.json(), range);
        if (parsed) return parsed;
      }
    } catch {
      // Ignore
    }
  }

  return null;
}

/**
 * Fetch chart series (`"1D"` intraday/24H, `"5D"` 5-day trend, `"1M"` daily K-line).
 */
export async function fetchStockTrend(httpFetch, stock, range = "1D") {
  if (!stock) return null;

  if (stock.market === "CRYPTO") {
    return fetchCryptoTrend(httpFetch, stock, range);
  }

  // 1. Primary: Eastmoney trends2 / kline
  if (stock.secid) {
    try {
      if (range === "1D" || range === "5D") {
        const ndays = range === "5D" ? 5 : 1;
        const url =
          `https://push2.eastmoney.com/api/qt/stock/trends2/get?secid=${encodeURIComponent(stock.secid)}` +
          `&fields1=f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,f12,f13` +
          `&fields2=f51,f52,f53,f54,f55,f56,f57,f58&iscr=0&ndays=${ndays}&ut=${EASTMONEY_UT}`;
        const res = await httpFetch(url);
        if (res.ok) {
          const parsed = parseEastmoneyTrends(res.json());
          if (parsed && parsed.points.length >= 2) return parsed;
        }
      } else {
        const url =
          `https://push2his.eastmoney.com/api/qt/stock/kline/get?secid=${encodeURIComponent(stock.secid)}` +
          `&fields1=f1,f2,f3,f4,f5,f6&fields2=f51,f52,f53,f54,f55,f56,f57` +
          `&klt=101&fqt=1&lmt=25&end=20500101&ut=${EASTMONEY_UT}`;
        const res = await httpFetch(url);
        if (res.ok) {
          const parsed = parseEastmoneyKlines(res.json());
          if (parsed && parsed.points.length >= 2) return parsed;
        }
      }
    } catch {
      // Fallback to Tencent below
    }
  }

  // 2. Fallback: Tencent minute/query & fqkline/get
  if (stock.tencentCode) {
    if (range === "1D" && stock.market !== "US") {
      try {
        const url = `https://web.ifzq.gtimg.cn/appstock/app/minute/query?code=${encodeURIComponent(stock.tencentCode)}`;
        const res = await httpFetch(url);
        if (res.ok) {
          const parsed = parseTencentMinute(res.json(), stock.tencentCode);
          if (parsed && parsed.points.length >= 2) return parsed;
        }
      } catch {
        // Fall through
      }
    }

    // Daily candles cannot substitute for a one-day or five-day intraday series.
    if (range !== "1M") return null;
    try {
      const count = 25;
      const url =
        `https://web.ifzq.gtimg.cn/appstock/app/fqkline/get?param=` +
        `${encodeURIComponent(stock.tencentCode)},day,,,${count},qfq`;
      const res = await httpFetch(url);
      if (res.ok) {
        const parsed = parseTencentKline(res.json(), stock.tencentCode);
        if (parsed && parsed.points.length >= 2) return parsed;
      }
    } catch {
      // Ignore
    }
  }

  return null;
}

export function parseEastmoneyTrends(payload) {
  const trends = payload?.data?.trends;
  if (!Array.isArray(trends) || trends.length === 0) return null;
  const prevClose = toFiniteNumber(payload?.data?.preClose) ?? null;
  const points = [];
  for (const line of trends) {
    if (typeof line !== "string") continue;
    const cols = line.split(",");
    const price = toFiniteNumber(cols[2]) ?? toFiniteNumber(cols[1]);
    if (price !== null && price > 0) {
      points.push({ label: cols[0] || "", price });
    }
  }
  return points.length > 0 ? { points, prevClose } : null;
}

export function parseEastmoneyKlines(payload) {
  const klines = payload?.data?.klines;
  if (!Array.isArray(klines) || klines.length === 0) return null;
  const points = [];
  for (const line of klines) {
    if (typeof line !== "string") continue;
    const cols = line.split(",");
    const close = toFiniteNumber(cols[2]);
    if (close !== null && close > 0) {
      points.push({ label: cols[0] || "", price: close });
    }
  }
  const prevClose = points.length > 0 ? points[0].price : null;
  return points.length > 0 ? { points, prevClose } : null;
}

export function parseTencentMinute(payload, tencentCode) {
  const node = payload?.data?.[tencentCode];
  const rawList = node?.data?.data;
  if (!Array.isArray(rawList) || rawList.length === 0) return null;
  const qtRow = node?.qt?.[tencentCode];
  const prevClose = Array.isArray(qtRow) ? toFiniteNumber(qtRow[4]) : null;
  const points = [];
  for (const line of rawList) {
    if (typeof line !== "string") continue;
    const cols = line.trim().split(/\s+/);
    const rawTime = cols[0] || "";
    const label =
      rawTime.length === 4
        ? `${rawTime.slice(0, 2)}:${rawTime.slice(2)}`
        : rawTime;
    const price = toFiniteNumber(cols[1]);
    if (price !== null && price > 0) {
      points.push({ label, price });
    }
  }
  return points.length > 0 ? { points, prevClose } : null;
}

export function parseTencentKline(payload, tencentCode) {
  const node = payload?.data?.[tencentCode];
  const rows = node?.qfqday || node?.day;
  if (!Array.isArray(rows) || rows.length === 0) return null;
  const points = [];
  for (const row of rows) {
    if (!Array.isArray(row) || row.length < 3) continue;
    const close = toFiniteNumber(row[2]);
    if (close !== null && close > 0) {
      points.push({ label: String(row[0] ?? ""), price: close });
    }
  }
  const prevClose = points.length > 0 ? points[0].price : null;
  return points.length > 0 ? { points, prevClose } : null;
}

export function downsampleSeries(points, maxPoints = 48) {
  if (!Array.isArray(points) || points.length <= maxPoints) {
    return points || [];
  }
  const result = [points[0]];
  const bucketSize = (points.length - 2) / (maxPoints - 2);
  for (let i = 0; i < maxPoints - 2; i++) {
    const start = Math.floor(1 + i * bucketSize);
    const end = Math.min(
      points.length - 1,
      Math.floor(1 + (i + 1) * bucketSize),
    );
    const idx = Math.min(points.length - 2, Math.floor((start + end) / 2));
    result.push(points[idx]);
  }
  result.push(points[points.length - 1]);
  return result;
}
