export type TaoTheme = "light" | "dark";

export type TaoHttpMethod =
  | "GET"
  | "POST"
  | "PUT"
  | "PATCH"
  | "DELETE"
  | "HEAD";

export interface TaoContext {
  pluginId: string;
  apiVersion: number;
  theme: TaoTheme;
  initialQuery: string;
  matchType: string | null;
}

export interface TaoHttpFetchInit {
  method?: TaoHttpMethod;
  headers?: Record<string, string>;
  body?: string;
}

export interface TaoHttpResponse {
  status: number;
  ok: boolean;
  headers: Record<string, string>;
  body: string;
  truncated: boolean;
  json<T = unknown>(): T;
}

export class TaoBridgeError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "TaoBridgeError";
    this.code = code;
  }
}

interface PendingCall {
  resolve: (value: unknown) => void;
  reject: (reason: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

interface QueuedCall {
  method: string;
  params: Record<string, unknown>;
  resolve: (value: unknown) => void;
  reject: (reason: Error) => void;
  timeoutMs: number;
}

interface RpcIncomingMessage {
  jsonrpc?: string;
  id?: string;
  method?: string;
  params?: Record<string, unknown>;
  result?: unknown;
  error?: {
    code?: string;
    message?: string;
  };
}

interface RawHttpResult {
  status: number;
  ok: boolean;
  headers: Record<string, string>;
  body: string;
  truncated: boolean;
}

const DEFAULT_CALL_TIMEOUT_MS = 12_000;

let activePort: MessagePort | null = null;
let currentContext: TaoContext | null = null;
let sequence = 0;
let escapeAutoClose = true;

const pending = new Map<string, PendingCall>();
const preHandshakeQueue: QueuedCall[] = [];
const themeListeners = new Set<(theme: TaoTheme) => void>();

let resolveContextReady: ((ctx: TaoContext) => void) | null = null;
const contextReadyPromise = new Promise<TaoContext>((resolve) => {
  resolveContextReady = resolve;
});

function detectFallbackTheme(): TaoTheme {
  if (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-color-scheme: light)").matches
  ) {
    return "light";
  }
  return "dark";
}

function applyTheme(theme: TaoTheme) {
  if (typeof document !== "undefined" && document.documentElement) {
    document.documentElement.dataset.theme = theme;
  }
  for (const listener of themeListeners) {
    try {
      listener(theme);
    } catch {
      // Theme subscriber errors must not break the RPC channel.
    }
  }
}

function dispatchOverPort(
  port: MessagePort,
  method: string,
  params: Record<string, unknown>,
  resolve: (value: unknown) => void,
  reject: (reason: Error) => void,
  timeoutMs: number,
) {
  const id = String(++sequence);
  const timer = globalThis.setTimeout(() => {
    pending.delete(id);
    reject(
      new TaoBridgeError(
        "TIMEOUT",
        `Tao bridge 调用超时（${method}, ${timeoutMs}ms）`,
      ),
    );
  }, timeoutMs);

  pending.set(id, { resolve, reject, timer });
  port.postMessage({
    jsonrpc: "2.0",
    id,
    method,
    params,
  });
}

function call<T = unknown>(
  method: string,
  params: Record<string, unknown> = {},
  timeoutMs = DEFAULT_CALL_TIMEOUT_MS,
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const typedResolve = (value: unknown) => resolve(value as T);
    if (activePort) {
      dispatchOverPort(
        activePort,
        method,
        params,
        typedResolve,
        reject,
        timeoutMs,
      );
    } else {
      preHandshakeQueue.push({
        method,
        params,
        resolve: typedResolve,
        reject,
        timeoutMs,
      });
    }
  });
}

function handlePortMessage(event: MessageEvent<unknown>) {
  const message = event.data as RpcIncomingMessage | null;
  if (!message || message.jsonrpc !== "2.0") return;

  if (message.method === "host.themeChanged") {
    const nextTheme: TaoTheme =
      message.params?.theme === "light" ? "light" : "dark";
    if (currentContext) {
      currentContext = { ...currentContext, theme: nextTheme };
    }
    applyTheme(nextTheme);
    return;
  }

  if (!message.id) return;
  const entry = pending.get(message.id);
  if (!entry) return;

  pending.delete(message.id);
  globalThis.clearTimeout(entry.timer);

  if (message.error) {
    entry.reject(
      new TaoBridgeError(
        message.error.code ?? "PLUGIN_ERROR",
        message.error.message ?? "插件能力调用失败",
      ),
    );
  } else {
    entry.resolve(message.result);
  }
}

function installBrowserBindings() {
  if (typeof window === "undefined") return;

  applyTheme(detectFallbackTheme());

  window.addEventListener("message", (event: MessageEvent) => {
    if (event.source !== window.parent || activePort !== null) {
      return;
    }
    const data = event.data as Record<string, unknown> | null;
    if (!data || data.type !== "tao:init" || !event.ports || !event.ports[0]) {
      return;
    }

    const port = event.ports[0];
    activePort = port;
    port.onmessage = handlePortMessage;

    const theme: TaoTheme =
      data.theme === "light" || data.theme === "dark"
        ? data.theme
        : detectFallbackTheme();

    const ctx: TaoContext = {
      pluginId: typeof data.pluginId === "string" ? data.pluginId : "",
      apiVersion: typeof data.apiVersion === "number" ? data.apiVersion : 1,
      theme,
      initialQuery:
        typeof data.initialQuery === "string" ? data.initialQuery : "",
      matchType: typeof data.matchType === "string" ? data.matchType : null,
    };
    currentContext = ctx;
    applyTheme(theme);

    port.postMessage({
      jsonrpc: "2.0",
      id: "ready",
      method: "ready",
      params: {},
    });

    resolveContextReady?.(ctx);

    while (preHandshakeQueue.length > 0) {
      const queued = preHandshakeQueue.shift()!;
      dispatchOverPort(
        port,
        queued.method,
        queued.params,
        queued.resolve,
        queued.reject,
        queued.timeoutMs,
      );
    }
  });

  window.addEventListener("keydown", (event: KeyboardEvent) => {
    if (
      escapeAutoClose &&
      !event.defaultPrevented &&
      !event.isComposing &&
      event.key === "Escape"
    ) {
      event.preventDefault();
      void call("ui.close").catch(() => {});
    }
  });
}

installBrowserBindings();

export const tao = {
  /** Wait for the Tao host handshake and return plugin launch metadata. */
  ready(): Promise<TaoContext> {
    return currentContext
      ? Promise.resolve(currentContext)
      : contextReadyPromise;
  },

  /** Alias for `tao.ready()`. */
  context(): Promise<TaoContext> {
    return this.ready();
  },

  /** Subscribe to live macOS Dark / Light theme switches. Returns an unsubscribe callback. */
  onThemeChange(listener: (theme: TaoTheme) => void): () => void {
    themeListeners.add(listener);
    if (currentContext) {
      listener(currentContext.theme);
    }
    return () => {
      themeListeners.delete(listener);
    };
  },

  storage: {
    async get(key: string): Promise<string | null> {
      const res = await call<{ value: string | null }>("storage.get", { key });
      return res?.value ?? null;
    },

    async set(key: string, value: string): Promise<void> {
      await call("storage.set", { key, value });
    },

    async remove(key: string): Promise<void> {
      await call("storage.remove", { key });
    },

    async keys(): Promise<string[]> {
      const res = await call<{ keys: string[] }>("storage.keys");
      return Array.isArray(res?.keys) ? res.keys : [];
    },

    async getJSON<T = unknown>(key: string): Promise<T | null> {
      const raw = await this.get(key);
      if (raw === null) return null;
      return JSON.parse(raw) as T;
    },

    async setJSON(key: string, value: unknown): Promise<void> {
      await this.set(key, JSON.stringify(value));
    },
  },

  clipboard: {
    async readText(): Promise<string | null> {
      const res = await call<{ text: string | null }>("clipboard.readText");
      return res?.text ?? null;
    },

    async writeText(text: string): Promise<void> {
      await call("clipboard.writeText", { text });
    },
  },

  http: {
    async fetch(
      url: string,
      init: TaoHttpFetchInit = {},
    ): Promise<TaoHttpResponse> {
      const raw = await call<RawHttpResult>(
        "http.fetch",
        {
          url,
          method: init.method ?? "GET",
          headers: init.headers,
          body: init.body,
        },
        15_000,
      );

      return {
        status: raw.status,
        ok: raw.ok,
        headers: raw.headers ?? {},
        body: raw.body ?? "",
        truncated: Boolean(raw.truncated),
        json<T = unknown>(): T {
          return JSON.parse(raw.body) as T;
        },
      };
    },
  },

  async openExternal(url: string): Promise<void> {
    await call("system.openExternal", { url });
  },

  ui: {
    async setHeight(height: number): Promise<number> {
      const res = await call<{ height: number }>("ui.setHeight", { height });
      return typeof res?.height === "number" ? res.height : height;
    },

    async toast(message: string, durationMs = 1800): Promise<void> {
      await call("ui.toast", { message, durationMs });
    },

    async close(): Promise<void> {
      await call("ui.close");
    },

    /** Configure whether an unhandled `Escape` key closes the plugin back to search (default: `true`). */
    setEscapeAutoClose(enabled: boolean): void {
      escapeAutoClose = enabled;
    },
  },
};

export default tao;
