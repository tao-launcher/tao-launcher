export class TaoBridgeError extends Error {
    code;
    constructor(code, message) {
        super(message);
        this.name = "TaoBridgeError";
        this.code = code;
    }
}
const DEFAULT_CALL_TIMEOUT_MS = 12_000;
let activePort = null;
let currentContext = null;
let sequence = 0;
let escapeAutoClose = true;
const pending = new Map();
const preHandshakeQueue = [];
const themeListeners = new Set();
let resolveContextReady = null;
const contextReadyPromise = new Promise((resolve) => {
    resolveContextReady = resolve;
});
function detectFallbackTheme() {
    if (typeof window !== "undefined" &&
        typeof window.matchMedia === "function" &&
        window.matchMedia("(prefers-color-scheme: light)").matches) {
        return "light";
    }
    return "dark";
}
function applyTheme(theme) {
    if (typeof document !== "undefined" && document.documentElement) {
        document.documentElement.dataset.theme = theme;
    }
    for (const listener of themeListeners) {
        try {
            listener(theme);
        }
        catch {
            // Theme subscriber errors must not break the RPC channel.
        }
    }
}
function dispatchOverPort(port, method, params, resolve, reject, timeoutMs) {
    const id = String(++sequence);
    const timer = globalThis.setTimeout(() => {
        pending.delete(id);
        reject(new TaoBridgeError("TIMEOUT", `Tao bridge 调用超时（${method}, ${timeoutMs}ms）`));
    }, timeoutMs);
    pending.set(id, { resolve, reject, timer });
    port.postMessage({
        jsonrpc: "2.0",
        id,
        method,
        params,
    });
}
function call(method, params = {}, timeoutMs = DEFAULT_CALL_TIMEOUT_MS) {
    return new Promise((resolve, reject) => {
        const typedResolve = (value) => resolve(value);
        if (activePort) {
            dispatchOverPort(activePort, method, params, typedResolve, reject, timeoutMs);
        }
        else {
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
function handlePortMessage(event) {
    const message = event.data;
    if (!message || message.jsonrpc !== "2.0")
        return;
    if (message.method === "host.themeChanged") {
        const nextTheme = message.params?.theme === "light" ? "light" : "dark";
        if (currentContext) {
            currentContext = { ...currentContext, theme: nextTheme };
        }
        applyTheme(nextTheme);
        return;
    }
    if (!message.id)
        return;
    const entry = pending.get(message.id);
    if (!entry)
        return;
    pending.delete(message.id);
    globalThis.clearTimeout(entry.timer);
    if (message.error) {
        entry.reject(new TaoBridgeError(message.error.code ?? "PLUGIN_ERROR", message.error.message ?? "插件能力调用失败"));
    }
    else {
        entry.resolve(message.result);
    }
}
function installBrowserBindings() {
    if (typeof window === "undefined")
        return;
    applyTheme(detectFallbackTheme());
    window.addEventListener("message", (event) => {
        if (event.source !== window.parent || activePort !== null) {
            return;
        }
        const data = event.data;
        if (!data || data.type !== "tao:init" || !event.ports || !event.ports[0]) {
            return;
        }
        const port = event.ports[0];
        activePort = port;
        port.onmessage = handlePortMessage;
        const theme = data.theme === "light" || data.theme === "dark"
            ? data.theme
            : detectFallbackTheme();
        const ctx = {
            pluginId: typeof data.pluginId === "string" ? data.pluginId : "",
            apiVersion: typeof data.apiVersion === "number" ? data.apiVersion : 1,
            theme,
            initialQuery: typeof data.initialQuery === "string" ? data.initialQuery : "",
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
            const queued = preHandshakeQueue.shift();
            dispatchOverPort(port, queued.method, queued.params, queued.resolve, queued.reject, queued.timeoutMs);
        }
    });
    window.addEventListener("keydown", (event) => {
        if (escapeAutoClose &&
            !event.defaultPrevented &&
            !event.isComposing &&
            event.key === "Escape") {
            event.preventDefault();
            void call("ui.close").catch(() => { });
        }
    });
}
installBrowserBindings();
export const tao = {
    /** Wait for the Tao host handshake and return plugin launch metadata. */
    ready() {
        return currentContext
            ? Promise.resolve(currentContext)
            : contextReadyPromise;
    },
    /** Alias for `tao.ready()`. */
    context() {
        return this.ready();
    },
    /** Subscribe to live macOS Dark / Light theme switches. Returns an unsubscribe callback. */
    onThemeChange(listener) {
        themeListeners.add(listener);
        if (currentContext) {
            listener(currentContext.theme);
        }
        return () => {
            themeListeners.delete(listener);
        };
    },
    storage: {
        async get(key) {
            const res = await call("storage.get", { key });
            return res?.value ?? null;
        },
        async set(key, value) {
            await call("storage.set", { key, value });
        },
        async remove(key) {
            await call("storage.remove", { key });
        },
        async keys() {
            const res = await call("storage.keys");
            return Array.isArray(res?.keys) ? res.keys : [];
        },
        async getJSON(key) {
            const raw = await this.get(key);
            if (raw === null)
                return null;
            return JSON.parse(raw);
        },
        async setJSON(key, value) {
            await this.set(key, JSON.stringify(value));
        },
    },
    clipboard: {
        async readText() {
            const res = await call("clipboard.readText");
            return res?.text ?? null;
        },
        async writeText(text) {
            await call("clipboard.writeText", { text });
        },
    },
    http: {
        async fetch(url, init = {}) {
            const raw = await call("http.fetch", {
                url,
                method: init.method ?? "GET",
                headers: init.headers,
                body: init.body,
            }, 15_000);
            return {
                status: raw.status,
                ok: raw.ok,
                headers: raw.headers ?? {},
                body: raw.body ?? "",
                truncated: Boolean(raw.truncated),
                json() {
                    return JSON.parse(raw.body);
                },
            };
        },
    },
    async openExternal(url) {
        await call("system.openExternal", { url });
    },
    ui: {
        async setHeight(height) {
            const res = await call("ui.setHeight", { height });
            return typeof res?.height === "number" ? res.height : height;
        },
        async toast(message, durationMs = 1800) {
            await call("ui.toast", { message, durationMs });
        },
        async close() {
            await call("ui.close");
        },
        /** Configure whether an unhandled `Escape` key closes the plugin back to search (default: `true`). */
        setEscapeAutoClose(enabled) {
            escapeAutoClose = enabled;
        },
    },
};
export default tao;
