<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { fetchAppCatalog } from "../lib/ipc";
import {
  addToBlacklist,
  filterCatalogApps,
  removeFromBlacklist,
  resolveBlockedEntries,
} from "../lib/appBlacklist";
import type { AppCatalogItem } from "../types";

const props = defineProps<{
  blacklist: string[];
  saving: boolean;
  searchQuery: string;
}>();

const emit = defineEmits<{
  "update:searchQuery": [value: string];
  save: [next: string[], toast: string];
  error: [message: string];
}>();

const catalog = ref<AppCatalogItem[]>([]);
const loading = ref(true);
const confirmClear = ref(false);
const searchInputEl = ref<HTMLInputElement | null>(null);
let confirmTimer: ReturnType<typeof setTimeout> | undefined;
let unmounted = false;

const blockedEntries = computed(() => resolveBlockedEntries(props.blacklist, catalog.value));
const blockedSet = computed(() => new Set(props.blacklist));
const availableApps = computed(() =>
  filterCatalogApps(catalog.value, blockedSet.value, props.searchQuery),
);

function resetConfirm() {
  confirmClear.value = false;
  clearTimeout(confirmTimer);
}

function onAdd(app: AppCatalogItem) {
  resetConfirm();
  const next = addToBlacklist(props.blacklist, app.id);
  if (next === props.blacklist) return;
  emit("save", next, `已将「${app.name}」加入黑名单`);
}

function onRemove(id: string, name: string) {
  resetConfirm();
  emit("save", removeFromBlacklist(props.blacklist, id), `已移除「${name}」`);
}

function onClearAll() {
  if (!confirmClear.value) {
    confirmClear.value = true;
    clearTimeout(confirmTimer);
    confirmTimer = setTimeout(() => { confirmClear.value = false; }, 3_500);
    return;
  }
  resetConfirm();
  emit("save", [], "已清空应用黑名单");
}

function onClearFilter() {
  emit("update:searchQuery", "");
  searchInputEl.value?.focus();
}

onMounted(async () => {
  try {
    const items = await fetchAppCatalog();
    if (!unmounted) catalog.value = items;
  } catch (error) {
    if (!unmounted) emit("error", String(error));
  } finally {
    if (!unmounted) loading.value = false;
  }
});

onUnmounted(() => {
  unmounted = true;
  clearTimeout(confirmTimer);
});
</script>

<template>
  <div class="settings-group">
    <div class="settings-group-head">
      <h3 class="settings-group-title">
        已屏蔽应用
        <span class="blacklist-count-pill">{{ blacklist.length }}</span>
      </h3>
      <button
        v-if="blacklist.length >= 2"
        class="store-btn blacklist-clear-btn"
        :class="{ 'store-btn-danger': confirmClear }"
        type="button"
        :disabled="saving"
        @click="onClearAll"
      >
        {{ confirmClear ? "再次点击确认清空" : "清空全部" }}
      </button>
    </div>

    <div class="blacklist-hint">
      加入黑名单的应用不会出现在主面板空闲宫格和关键词搜索结果中；移除后立即恢复，并保留原有热度统计。
    </div>

    <div v-if="blockedEntries.length > 0" class="blacklist-list">
      <div v-for="entry in blockedEntries" :key="entry.id" class="blacklist-row">
        <img v-if="entry.icon" class="blacklist-icon" :src="entry.icon" alt="" aria-hidden="true" />
        <span v-else class="blacklist-icon-fallback" :class="{ 'is-missing': !entry.installed }" aria-hidden="true">
          <svg class="stroke-icon"><use href="#i-app" /></svg>
        </span>

        <div class="blacklist-info">
          <div class="blacklist-name-line">
            <span class="blacklist-name">{{ entry.name }}</span>
            <span v-if="!entry.installed && !loading" class="settings-pill is-warn">未安装</span>
          </div>
          <div class="blacklist-sub">
            <span>{{ entry.id }}</span>
            <template v-if="entry.path">
              <span class="blacklist-sep">·</span>
              <span class="blacklist-path">{{ entry.path }}</span>
            </template>
          </div>
        </div>

        <button
          class="store-btn"
          type="button"
          :disabled="saving"
          @click="onRemove(entry.id, entry.name)"
        >
          移除
        </button>
      </div>
    </div>
    <div v-else class="blacklist-empty">暂无屏蔽的应用，可从下方列表添加</div>
  </div>

  <div class="settings-group">
    <div class="settings-group-head">
      <h3 class="settings-group-title">
        添加应用
        <span class="blacklist-count-pill">{{ availableApps.length }}</span>
      </h3>
    </div>

    <div class="blacklist-toolbar">
      <div class="store-search-wrap">
        <svg class="stroke-icon store-search-icon" aria-hidden="true">
          <use href="#i-search" />
        </svg>
        <input
          id="blacklist-search-input"
          ref="searchInputEl"
          class="store-search-input"
          type="text"
          :value="searchQuery"
          placeholder="按应用名、Bundle ID 或路径筛选…"
          autocomplete="off"
          spellcheck="false"
          @input="emit('update:searchQuery', ($event.target as HTMLInputElement).value)"
        />
        <button
          v-if="searchQuery"
          class="blacklist-input-clear"
          type="button"
          aria-label="清空筛选"
          @click="onClearFilter"
        >
          ×
        </button>
      </div>
    </div>

    <div v-if="loading" class="blacklist-empty">正在加载已索引应用…</div>
    <div v-else-if="availableApps.length > 0" class="blacklist-list is-scrollable">
      <div v-for="app in availableApps" :key="app.id" class="blacklist-row">
        <img v-if="app.icon" class="blacklist-icon" :src="app.icon" alt="" aria-hidden="true" />
        <span v-else class="blacklist-icon-fallback" aria-hidden="true">
          <svg class="stroke-icon"><use href="#i-app" /></svg>
        </span>

        <div class="blacklist-info">
          <div class="blacklist-name-line">
            <span class="blacklist-name">{{ app.name }}</span>
          </div>
          <div class="blacklist-sub">
            <span>{{ app.id }}</span>
            <span class="blacklist-sep">·</span>
            <span class="blacklist-path">{{ app.path }}</span>
          </div>
        </div>

        <button
          class="store-btn"
          type="button"
          :disabled="saving"
          @click="onAdd(app)"
        >
          加入黑名单
        </button>
      </div>
    </div>
    <div v-else class="blacklist-empty">没有匹配的未屏蔽应用</div>
  </div>
</template>
