<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import {
  fetchPluginStore,
  fetchPluginStoreConfig,
  installStorePlugin,
  updateSettings,
  uninstallStorePlugin,
} from "../lib/ipc";
import { useToast } from "../lib/toast";
import { useStoreCatalog } from "../lib/storeCatalog";
import type { StorePluginItem } from "../types";

type StatusTab = "all" | "installed" | "updates";

const PERMISSION_LABELS: Record<string, string> = {
  storage: "本地存储",
  clipboard: "读写剪贴板",
  "clipboard.read": "读取剪贴板",
  "clipboard.write": "写入剪贴板",
  openExternal: "打开外链",
  network: "访问网络",
};

const emit = defineEmits<{
  close: [];
  "open-plugin": [pluginId: string];
}>();

const searchInputEl = ref<HTMLInputElement | null>(null);
const { toastMessage, showToast } = useToast();
const {
  items, registryUrl, defaultRegistryUrl, updatedAt, fromCache, loading,
  refreshing, savingSource, errorMessage, sourceInput, showSourceEditor,
  loadCatalog, saveRegistrySource,
} = useStoreCatalog(
  fetchPluginStore,
  async (registryUrl) => (await updateSettings({ registryUrl })).registryUrl,
  showToast,
);

const filterQuery = ref("");
const activeTab = ref<StatusTab>("all");
const activeCategory = ref("全部");
const busyActions = ref<Record<string, string>>({});
const busy = computed(() => Object.keys(busyActions.value).length > 0);
const failedIcons = ref<Record<string, boolean>>({});
let unmounted = false;

const categories = computed(() => {
  const unique = new Set<string>();
  for (const item of items.value) {
    if (item.category) unique.add(item.category);
  }
  return ["全部", ...Array.from(unique)];
});

watch(items, () => {
  failedIcons.value = {};
  if (!categories.value.includes(activeCategory.value)) activeCategory.value = "全部";
});

const installedCount = computed(() => items.value.filter((item) => item.installedVersion !== null).length);

const updateCount = computed(
  () => items.value.filter((item) => item.status === "update_available").length,
);

const filteredItems = computed(() => {
  const q = filterQuery.value.trim().toLowerCase();
  return items.value.filter((item) => {
    if (activeTab.value === "installed" && item.installedVersion === null) return false;
    if (activeTab.value === "updates" && item.status !== "update_available") {
      return false;
    }
    if (
      activeCategory.value !== "全部" &&
      item.category !== activeCategory.value
    ) {
      return false;
    }
    if (!q) return true;

    const haystacks = [
      item.name,
      item.id,
      item.description,
      item.category,
      item.author,
      ...item.keywords,
    ];
    return haystacks.some((text) => text.toLowerCase().includes(q));
  });
});

const updatedLabel = computed(() => {
  if (!updatedAt.value) return "";
  const date = new Date(updatedAt.value);
  if (Number.isNaN(date.getTime())) return updatedAt.value;
  return date.toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
});

function formatSize(bytes: number): string {
  if (!bytes || bytes <= 0) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function permissionLabel(cap: string, item: StorePluginItem): string {
  if (cap === "network" && item.networkAllow.length > 0) {
    return `网络 (${item.networkAllow.join(", ")})`;
  }
  return PERMISSION_LABELS[cap] ?? cap;
}

async function loadConfig() {
  try {
    const config = await fetchPluginStoreConfig();
    if (unmounted || registryUrl.value) return;
    registryUrl.value = config.registryUrl;
    defaultRegistryUrl.value = config.defaultRegistryUrl;
    if (!showSourceEditor.value) {
      sourceInput.value = config.registryUrl;
    }
  } catch {
    // Non-fatal; catalog response also populates config when reachable.
  }
}

async function changeInstallation(item: StorePluginItem, uninstall = false) {
  if (busyActions.value[item.id] || savingSource.value || refreshing.value) return;
  const action = uninstall ? "卸载" : item.status === "update_available" ? "更新" : "安装";
  busyActions.value[item.id] = action + "中…";
  errorMessage.value = "";
  try {
    if (uninstall) {
      await uninstallStorePlugin(item.id);
    } else {
      await installStorePlugin(item, registryUrl.value);
    }
    if (unmounted) return;
    await loadCatalog();
    showToast("已" + action + "「" + item.name + "」");
  } catch (error) {
    if (!unmounted) errorMessage.value = String(error);
  } finally {
    delete busyActions.value[item.id];
  }
}

function toggleSourceEditor() {
  showSourceEditor.value = !showSourceEditor.value;
  if (showSourceEditor.value) {
    sourceInput.value = registryUrl.value;
  }
}

function onKeydown(event: KeyboardEvent) {
  if (event.isComposing) return;
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    if (showSourceEditor.value) {
      showSourceEditor.value = false;
      nextTick(() => searchInputEl.value?.focus());
    } else if (filterQuery.value) {
      filterQuery.value = "";
      nextTick(() => searchInputEl.value?.focus());
    } else {
      emit("close");
    }
  }
}

onMounted(() => {
  window.addEventListener("keydown", onKeydown, true);
  nextTick(() => searchInputEl.value?.focus());
  void loadConfig();
  void loadCatalog(false);
});

onUnmounted(() => {
  unmounted = true;
  window.removeEventListener("keydown", onKeydown, true);
});
</script>

<template>
  <section class="store-view">
    <header class="plugin-header" data-tauri-drag-region="deep">
      <button
        class="plugin-back"
        type="button"
        aria-label="返回搜索"
        @click="emit('close')"
      >
        <svg class="stroke-icon" aria-hidden="true">
          <use href="#i-back" />
        </svg>
      </button>
      <span class="plugin-name">插件商店</span>
      <span v-if="items.length > 0" class="store-count-badge">
        {{ items.length }}
      </span>

      <div class="store-header-actions">
        <button
          class="store-tool-btn"
          type="button"
          :disabled="loading || refreshing || busy || savingSource"
          @click="loadCatalog(true)"
        >
          {{ refreshing ? "刷新中…" : "刷新" }}
        </button>
        <button
          class="store-tool-btn"
          :class="{ 'is-active': showSourceEditor }"
          type="button"
          @click="toggleSourceEditor"
        >
          仓库源
        </button>
        <kbd>⎋</kbd>
      </div>
    </header>

    <div v-if="showSourceEditor" class="store-source-bar">
      <input
        v-model="sourceInput"
        class="store-source-input"
        type="url"
        placeholder="https://github.com/owner/repo 或 https://.../registry.json"
        spellcheck="false"
        @keydown.enter.prevent="!busy && saveRegistrySource(false)"
      />
      <button
        class="store-btn store-btn-primary"
        type="button"
        :disabled="savingSource || busy"
        @click="saveRegistrySource(false)"
      >
        保存并刷新
      </button>
      <button
        v-if="registryUrl !== defaultRegistryUrl"
        class="store-btn"
        type="button"
        :disabled="savingSource || busy"
        @click="saveRegistrySource(true)"
      >
        恢复默认
      </button>
    </div>

    <div class="store-controls">
      <div class="store-search-wrap">
        <svg class="store-search-icon stroke-icon" aria-hidden="true">
          <use href="#i-search" />
        </svg>
        <input
          ref="searchInputEl"
          v-model="filterQuery"
          class="store-search-input"
          type="text"
          placeholder="搜索插件名称、关键词或描述…"
          autocomplete="off"
          spellcheck="false"
        />
        <button
          v-if="filterQuery"
          class="clear-btn"
          type="button"
          aria-label="清空筛选"
          @click="filterQuery = ''"
        >
          ×
        </button>
      </div>

      <div class="store-tabs" role="tablist" aria-label="插件状态筛选">
        <button
          class="store-tab"
          :class="{ 'is-active': activeTab === 'all' }"
          type="button"
          role="tab"
          :aria-selected="activeTab === 'all'"
          @click="activeTab = 'all'"
        >
          全部
        </button>
        <button
          class="store-tab"
          :class="{ 'is-active': activeTab === 'installed' }"
          type="button"
          role="tab"
          :aria-selected="activeTab === 'installed'"
          @click="activeTab = 'installed'"
        >
          已安装
        </button>
        <button
          class="store-tab"
          :class="{ 'is-active': activeTab === 'updates' }"
          type="button"
          role="tab"
          :aria-selected="activeTab === 'updates'"
          @click="activeTab = 'updates'"
        >
          可更新
          <span v-if="updateCount > 0" class="store-dot">
            {{ updateCount }}
          </span>
        </button>
      </div>
    </div>

    <div v-if="categories.length > 2" class="store-categories">
      <button
        v-for="cat in categories"
        :key="cat"
        class="store-cat-pill"
        :class="{ 'is-active': activeCategory === cat }"
        type="button"
        @click="activeCategory = cat"
      >
        {{ cat }}
      </button>
    </div>

    <div v-if="errorMessage" class="error-banner store-error-banner" role="alert">
      <span class="store-error-text">{{ errorMessage }}</span>
      <button
        :disabled="busy || savingSource"
        class="store-error-retry"
        type="button"
        @click="loadCatalog(true)"
      >
        重试
      </button>
    </div>

    <div class="store-stage">
      <div class="store-list">
        <div v-if="loading" class="empty">正在拉取远端插件仓库…</div>
        <div v-else-if="filteredItems.length === 0" class="empty">
          <template v-if="items.length === 0 && !errorMessage">
            当前插件仓库为空
          </template>
          <template v-else-if="activeTab === 'updates'">
            所有已安装插件均为最新版本
          </template>
          <template v-else>没有找到匹配的插件</template>
        </div>

        <article
          v-for="item in filteredItems"
          v-else
          :key="item.id"
          class="store-card"
        >
          <img
            v-if="item.iconUrl && !failedIcons[item.id]"
            class="store-icon"
            :src="item.iconUrl"
            alt=""
            referrerpolicy="no-referrer"
            aria-hidden="true"
            @error="failedIcons[item.id] = true"
          />
          <span v-else class="store-icon-fallback" aria-hidden="true">
            <svg class="stroke-icon">
              <use href="#i-plugin" />
            </svg>
          </span>

          <div class="store-card-main">
            <div class="store-card-head">
              <span class="store-card-name">{{ item.name }}</span>
              <span
                v-if="
                  item.status === 'update_available' && item.installedVersion
                "
                class="store-ver-pill is-update"
              >
                v{{ item.installedVersion }} → v{{ item.version }}
              </span>
              <span v-else class="store-ver-pill">v{{ item.installedVersion ?? item.version }}</span>
              <span v-if="!item.compatible && item.installedVersion" class="store-meta-tag"
                :title="item.incompatibleReason ?? undefined">新版不兼容</span>
              <span class="store-meta-tag">{{ item.category }}</span>
              <span v-if="item.sizeBytes > 0" class="store-meta-tag">
                {{ formatSize(item.sizeBytes) }}
              </span>
              <span
                v-if="item.isBuiltin && !item.isUserInstalled"
                class="store-meta-tag"
              >
                内置
              </span>
            </div>

            <p v-if="item.description" class="store-card-desc">
              {{ item.description }}
            </p>

            <div v-if="item.permissions.length > 0" class="store-perms">
              <span
                v-for="cap in item.permissions"
                :key="cap"
                class="store-perm-chip"
                :title="item.permissionReasons[cap] || undefined"
              >
                {{ permissionLabel(cap, item) }}
              </span>
            </div>
          </div>

          <div class="store-card-actions">
            <button
              v-if="busyActions[item.id]"
              class="store-btn"
              type="button"
              disabled
            >
              {{ busyActions[item.id] }}
            </button>

            <template v-else>
              <button
                v-if="!item.compatible && !item.installedVersion"
                class="store-btn"
                type="button"
                disabled
                :title="item.incompatibleReason || '版本不兼容'"
              >
                不兼容
              </button>
              <button
                v-else-if="item.status === 'not_installed' || item.status === 'update_available'"
                class="store-btn store-btn-primary"
                type="button"
                :disabled="savingSource || refreshing"
                @click="changeInstallation(item)"
              >
                {{ item.installedVersion ? "更新" : "安装" }}
              </button>
              <button
                v-if="item.installedVersion"
                class="store-btn"
                :class="{ 'store-btn-primary': item.status === 'installed' }"
                type="button"
                @click="emit('open-plugin', item.id)"
              >
                打开
              </button>
              <button
                v-if="item.isUserInstalled"
                class="store-btn store-btn-danger"
                type="button"
                :disabled="savingSource || refreshing"
                @click="changeInstallation(item, true)"
              >
                卸载
              </button>
            </template>
          </div>
        </article>
      </div>

      <Transition name="toast-fade">
        <div v-if="toastMessage" class="plugin-toast" role="status">
          {{ toastMessage }}
        </div>
      </Transition>
    </div>

    <footer class="footer" data-tauri-drag-region="deep">
      <span class="store-footer-meta">
        <template v-if="updatedLabel">
          索引更新：{{ updatedLabel }}{{ fromCache ? "（已缓存）" : "" }}
        </template>
        <template v-else>Tao Launcher 远端插件仓库</template>
      </span>
      <span class="count">
        共 {{ items.length }} 插件 · 已安装 {{ installedCount }} 个
      </span>
    </footer>
  </section>
</template>
