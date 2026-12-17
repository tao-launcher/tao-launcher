<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import AppGridTile from "./components/AppGridTile.vue";
import IconSprite from "./components/IconSprite.vue";
import PluginHost from "./components/PluginHost.vue";
import PluginStore from "./components/PluginStore.vue";
import ResultRow from "./components/ResultRow.vue";
import SettingsView from "./components/SettingsView.vue";
import {
  createEventRegistry,
  executeItem,
  fetchAppIcons,
  fetchBootstrap,
  hideLauncherPanel,
  openPluginSession,
  pasteClipboardItem,
  searchFiles,
  searchItems,
  setPanelHeight,
  syncSystemAppIcon,
} from "./lib/ipc";
import { useLauncherSearch } from "./lib/search";
import { useAppIcons } from "./lib/appIcons";
import { useResultNavigation } from "./lib/navigation";
import { createPanelResizer } from "./lib/panelHeight";
import { useTheme } from "./lib/theme";
import {
  SCOPE_LABELS,
  SCOPE_ORDER,
  hasCommandPrefix,
  stripCommandPrefix,
  type AppSettings,
  type PluginSessionInfo,
} from "./types";

const MAX_BODY_HEIGHT = 464;
const PLUGIN_PANEL_HEIGHT = 500;
const STORE_PANEL_HEIGHT = 560;
const SETTINGS_PANEL_HEIGHT = 560;

const search = useLauncherSearch({ local: searchItems, files: searchFiles });
const {
  query, scope, displayScope, composing, loading, filesPending, errorMessage,
  appItems, sections, orderedItems, selected, runSearch, cancelSearch,
  refreshSearch, requestEnter, onCompositionStart, onCompositionEnd,
} = search;
const entering = ref(false);
const appCount = ref<number | null>(null);
const tiles = useAppIcons(appItems, fetchAppIcons);
const initializingApps = computed(() =>
  appCount.value === null && loading.value && (displayScope.value === "all" || displayScope.value === "apps"),
);

const headerEl = ref<HTMLElement | null>(null);
const errorEl = ref<HTMLElement | null>(null);
const inputEl = ref<HTMLInputElement | null>(null);
const resultsEl = ref<HTMLDivElement | null>(null);
const resultsContentEl = ref<HTMLDivElement | null>(null);
const footerEl = ref<HTMLElement | null>(null);
type View = "search" | "store" | "settings" |
  (PluginSessionInfo & { initialQuery: string; matchType: string | null });
const view = ref<View>("search");
const pluginView = computed(() => typeof view.value === "object" ? view.value : null);
const { themePreference, resolvedTheme } = useTheme((systemDark) => {
  void syncSystemAppIcon(systemDark).catch(() => {});
});
const { onItemHover, clearItemHover, handleNavigationKey, lowerItemCount } =
  useResultNavigation(search, inputEl, resultsEl);
const inSearch = computed(() => view.value === "search");

let pluginSequence = 0;
let enterTimer: ReturnType<typeof setTimeout> | undefined;
let activating = false;
const resizePanel = createPanelResizer(setPanelHeight);
const events = createEventRegistry();

const isIdle = computed(() => query.value.trim().length === 0);

const placeholder = computed(() =>
  scope.value === "clipboard"
    ? "搜索剪贴板历史…"
    : "搜索应用、文件、剪贴板或插件…",
);

const inAppGrid = computed(
  () => appItems.value.length > 0 && selected.value < appItems.value.length,
);

const statusSummary = computed(() => {
  if (appCount.value === null) return `${orderedItems.value.length} 项`;
  if (isIdle.value && (displayScope.value === "all" || displayScope.value === "apps")) {
    return `常用 ${appItems.value.length} 项 · 共 ${appCount.value} 应用`;
  }
  if (appItems.value.length > 0 && lowerItemCount.value > 0) {
    return `${appItems.value.length} 应用 · ${lowerItemCount.value} 条目`;
  }
  return `${orderedItems.value.length} 项 · 共 ${appCount.value} 应用`;
});

watch(
  [orderedItems, view, () => pluginView.value?.requestedHeight, errorMessage, loading, filesPending],
  syncPanelHeight,
  { flush: "post" },
);

function syncPanelHeight() {
  let target: number;
  if (pluginView.value) {
    target = pluginView.value.requestedHeight ?? PLUGIN_PANEL_HEIGHT;
  } else if (view.value === "store") {
    target = STORE_PANEL_HEIGHT;
  } else if (view.value === "settings") {
    target = SETTINGS_PANEL_HEIGHT;
  } else {
    const headerH = headerEl.value?.offsetHeight ?? 60;
    const errorH = errorEl.value?.offsetHeight ?? 0;
    const contentH =
      resultsContentEl.value?.offsetHeight ??
      resultsEl.value?.scrollHeight ??
      180;
    const bodyH = Math.min(contentH, MAX_BODY_HEIGHT);
    const footerH = footerEl.value?.offsetHeight ?? 36;
    target = Math.ceil(headerH + errorH + bodyH + footerH);
  }

  void resizePanel(target);
}

function focusInput() {
  inputEl.value?.focus();
}

function triggerEntrance() {
  window.clearTimeout(enterTimer);
  entering.value = true;
  enterTimer = window.setTimeout(() => {
    entering.value = false;
  }, 140);
}

async function loadBootstrap() {
  try {
    const info = await fetchBootstrap();
    appCount.value = info.appCount;
    themePreference.value = info.theme;
  } catch {
    // Diagnostics failure must not break the launcher panel.
  }
}

function cycleScope() {
  if (hasCommandPrefix(query.value)) {
    query.value = stripCommandPrefix(query.value);
  }
  const current = SCOPE_ORDER.indexOf(scope.value);
  scope.value = SCOPE_ORDER[(current + 1) % SCOPE_ORDER.length];
  nextTick(focusInput);
}

function clearQuery() {
  query.value = "";
  nextTick(focusInput);
}

async function openPlugin(
  pluginId: string,
  initialQuery = "",
  matchType: string | null = null,
) {
  cancelSearch();
  const sequence = ++pluginSequence;
  const session = await openPluginSession(pluginId);
  if (sequence !== pluginSequence) return;
  view.value = { ...session, initialQuery, matchType };
}

function switchView(next: "store" | "settings" | "search") {
  pluginSequence++;
  cancelSearch();
  clearItemHover();
  errorMessage.value = "";
  view.value = next;
}

function returnToSearch() {
  switchView("search");
  void runSearch();
  void nextTick(focusInput);
}

async function openPluginFromStore(pluginId: string) {
  try {
    await openPlugin(pluginId);
  } catch (error) {
    switchView("search");
    errorMessage.value = String(error);
  }
}

function onPluginResize(height: number) {
  if (pluginView.value) {
    pluginView.value.requestedHeight = height;
  }
}

async function activateSelected(index = selected.value) {
  if (activating || loading.value) return;

  const item = orderedItems.value[index];
  if (!item) return;

  clearItemHover();
  search.select(index);
  activating = true;

  try {
    if (item.id === "cmd:settings") {
      switchView("settings");
      return;
    }

    if (item.id === "cmd:plugin-store") {
      switchView("store");
      return;
    }

    if (item.kind === "plugin") {
      const pluginId = item.id.startsWith("plugin:")
        ? item.id.slice("plugin:".length)
        : item.id;
      const inferredMatchType = item.matchType ?? null;
      const payload = inferredMatchType
        ? stripCommandPrefix(query.value).trim()
        : "";
      await openPlugin(pluginId, payload, inferredMatchType);
      return;
    }

    if (item.kind === "clipboard") {
      const outcome = await pasteClipboardItem(item.id);
      if (!outcome.pasted) {
        await hideLauncherPanel();
      }
      return;
    }

    await executeItem(item.id);

    if (item.id === "cmd:reindex") return; // app-index:updated refreshes the results.
    if (item.id === "cmd:reload-plugins") {
      void refreshSearch();
      return;
    }

    await hideLauncherPanel();
  } catch (error) {
    errorMessage.value = String(error);
  } finally {
    activating = false;
  }
}

async function onKeydown(event: KeyboardEvent) {
  if (event.isComposing || composing.value) return;

  if (view.value === "store" || view.value === "settings") {
    return;
  }

  if (pluginView.value) {
    if (event.key === "Escape") {
      event.preventDefault();
      returnToSearch();
    }
    return;
  }

  const target = event.target;
  if (
    target instanceof HTMLElement &&
    target.closest("button") &&
    (event.key === "Enter" || event.key === " ")
  ) {
    return;
  }

  if (event.metaKey && event.key === ",") {
    event.preventDefault();
    switchView("settings");
    return;
  }

  if (event.metaKey && event.key === "/") {
    event.preventDefault();
    cycleScope();
    return;
  }

  if (event.key === "Escape") {
    event.preventDefault();
    if (query.value) {
      query.value = "";
      await nextTick();
      focusInput();
    } else {
      cancelSearch();
      await hideLauncherPanel();
    }
    return;
  }

  if (handleNavigationKey(event)) {
    return;
  }

  if (event.key === "Enter" && !event.repeat) {
    event.preventDefault();
    requestEnter(() => void activateSelected());
  }
}

onMounted(() => {
  window.addEventListener("keydown", onKeydown);
  window.addEventListener("focus", focusInput);
  nextTick(() => {
    focusInput();
    syncPanelHeight();
  });

  events.on("panel:shown", () => {
    triggerEntrance();
    nextTick(() => {
      focusInput();
      syncPanelHeight();
    });
    void runSearch();
  });

  events.on<string>("panel:scope", (event) => {
    switchView("search");
    if (event.payload === "clipboard") {
      const unchanged = scope.value === "clipboard" && !query.value;
      scope.value = "clipboard";
      query.value = "";
      if (unchanged) void runSearch();
    }
    nextTick(focusInput);
  });

  events.on("panel:store", () => {
    switchView("store");
  });

  events.on("panel:settings", () => {
    switchView("settings");
  });

  events.on<AppSettings>("settings:updated", (event) => {
    themePreference.value = event.payload.theme;
    if (inSearch.value) {
      void refreshSearch();
    }
  });

  events.on("panel:hidden", () => {
    switchView("search");
  });

  events.on("clipboard:cleared", () => {
    void search.onClipboardCleared();
  });

  events.on("plugins:updated", () => {
    if (inSearch.value) {
      void refreshSearch();
    }
  });

  events.on<number>("app-index:updated", (event) => {
    appCount.value = event.payload;
    if (inSearch.value) {
      void refreshSearch();
    }
  });
  void loadBootstrap();
  void runSearch();
});

onUnmounted(() => {
  window.removeEventListener("keydown", onKeydown);
  window.removeEventListener("focus", focusInput);
  window.clearTimeout(enterTimer);
  clearItemHover();
  events.dispose();
  pluginSequence++;
});
</script>

<template>
  <div class="panel" :class="{ 'is-entering': entering }">
    <IconSprite />

    <template v-if="inSearch">
      <header ref="headerEl" class="search-row" data-tauri-drag-region="deep">
        <svg class="search-icon stroke-icon" aria-hidden="true">
          <use href="#i-search" />
        </svg>
        <input
          ref="inputEl"
          v-model="query"
          class="search-input"
          type="text"
          role="combobox"
          aria-autocomplete="list"
          aria-controls="search-results"
          :aria-expanded="orderedItems.length > 0"
          :aria-activedescendant="
            orderedItems.length > 0 ? `result-${selected}` : undefined
          "
          :aria-label="placeholder"
          :placeholder="placeholder"
          autocomplete="off"
          spellcheck="false"
          @compositionstart="onCompositionStart"
          @compositionend="onCompositionEnd"
        />
        <button
          v-if="query"
          class="clear-btn"
          type="button"
          aria-label="清空搜索"
          @click="clearQuery"
        >
          ×
        </button>
        <button
          class="scope-pill"
          type="button"
          :aria-label="`搜索范围：${SCOPE_LABELS[displayScope]}，点击切换`"
          @click="cycleScope"
        >
          {{ SCOPE_LABELS[displayScope] }}
          <svg class="stroke-icon" aria-hidden="true">
            <use href="#i-caret" />
          </svg>
        </button>
      </header>

      <div v-if="errorMessage" ref="errorEl" class="error-banner" role="alert">
        {{ errorMessage }}
      </div>

      <div
        id="search-results"
        ref="resultsEl"
        class="panel-body"
        role="listbox"
        aria-label="搜索结果"
        :aria-busy="loading || filesPending"
      >
        <div ref="resultsContentEl" class="panel-body-inner">
          <section
            v-if="appItems.length > 0"
            class="section-block"
            :aria-label="isIdle ? '常用应用' : '应用'"
          >
            <div class="section-header">
              <span class="section-title">{{ isIdle ? "常用应用" : "应用" }}</span>
              <span v-if="!isIdle" class="section-count">{{ appItems.length }} 项</span>
            </div>
            <div class="app-grid">
              <AppGridTile
                v-for="(item, idx) in tiles"
                :key="item.id"
                :item="item"
                :index="idx"
                :selected="idx === selected"
                :query="query"
                @hover="onItemHover"
                @leave="clearItemHover"
                @activate="activateSelected"
              />
            </div>
          </section>

          <section
            v-for="section in sections"
            :key="section.key"
            class="section-block"
            :aria-label="section.title"
          >
            <div class="section-header">
              <span class="section-title">{{ section.title }}</span>
              <span class="section-header-right">
                <button
                  v-if="section.key === 'plugin'"
                  class="section-action"
                  type="button"
                  @click="switchView('store')"
                >
                  插件商店 →
                </button>
                <span class="section-count">{{ section.items.length }} 项</span>
              </span>
            </div>
            <div class="row-list">
              <ResultRow
                v-for="(item, idx) in section.items"
                :key="item.id"
                :item="item"
                :index="section.offset + idx"
                :selected="section.offset + idx === selected"
                :query="query"
                @hover="onItemHover"
                @leave="clearItemHover"
                @activate="activateSelected"
              />
            </div>
          </section>

          <div v-if="orderedItems.length === 0" class="empty">
            <template v-if="initializingApps">正在加载应用…</template>
            <template v-else-if="loading || filesPending">正在搜索…</template>
            <template v-else-if="!errorMessage && isIdle && displayScope === 'files'">
              输入文件名关键词开始检索…
            </template>
            <template v-else-if="!errorMessage && isIdle && displayScope === 'clipboard'">
              暂无剪贴板记录
            </template>
            <template v-else-if="!errorMessage && isIdle && displayScope === 'plugins'">
              <span>暂无已安装插件</span>
              <button
                class="inline-action-btn"
                type="button"
                @click="switchView('store')"
              >
                前往插件商店
              </button>
            </template>
            <template v-else-if="!errorMessage && query">
              没有找到匹配项 · 试试应用名、拼音首字母或输入 <kbd>&gt;</kbd> 运行命令
            </template>
            <template v-else-if="!errorMessage">
              应用索引为空 · 试试「重新索引应用」
            </template>
          </div>
        </div>
      </div>

      <footer ref="footerEl" class="footer" data-tauri-drag-region="deep">
        <div class="keys">
          <span v-if="inAppGrid">
            <kbd>←</kbd><kbd>→</kbd><kbd>↑</kbd><kbd>↓</kbd>选择应用
          </span>
          <span v-else><kbd>↑</kbd><kbd>↓</kbd>选择</span>
          <span><kbd>↩</kbd>{{ orderedItems[selected]?.kind === "file" ? "打开目录" : "打开" }}</span>
          <span><kbd>⌘/</kbd>范围</span>
          <span><kbd>⌘,</kbd>设置</span>
          <span><kbd>⎋</kbd>{{ query ? "清空" : "关闭" }}</span>
        </div>
        <span class="count">{{ statusSummary }}</span>
      </footer>
    </template>

    <SettingsView
      v-else-if="view === 'settings'"
      @close="returnToSearch"
      @open-store="switchView('store')"
    />

    <PluginStore
      v-else-if="view === 'store'"
      @close="returnToSearch"
      @open-plugin="openPluginFromStore"
    />

    <PluginHost
      v-else-if="pluginView"
      :key="pluginView.id"
      :plugin="pluginView"
      :initial-query="pluginView.initialQuery"
      :match-type="pluginView.matchType"
      :theme="resolvedTheme"
      @close="returnToSearch"
      @resize="onPluginResize"
    />
  </div>
</template>
