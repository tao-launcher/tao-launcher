<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { fetchAppCatalog, fetchAppIcons } from "../lib/ipc";
import { loadMissingIcons } from "../lib/appIcons";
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
  save: [next: string[], toast: string, previous: string[]];
  error: [message: string];
}>();

const catalog = ref<AppCatalogItem[]>([]);
const loading = ref(true);
const confirmClear = ref(false);
const hoveredId = ref<string | null>(null);
const blockedScrollable = ref(false);
const searchInputEl = ref<HTMLInputElement | null>(null);
const blockedDockEl = ref<HTMLDivElement | null>(null);
let confirmTimer: ReturnType<typeof setTimeout> | undefined;
let unmounted = false;

const blockedEntries = computed(() => resolveBlockedEntries(props.blacklist, catalog.value));
const blockedSet = computed(() => new Set(props.blacklist));
const availableApps = computed(() =>
  filterCatalogApps(catalog.value, blockedSet.value, props.searchQuery),
);
const hoveredEntry = computed(() =>
  hoveredId.value
    ? blockedEntries.value.find((entry) => entry.id === hoveredId.value) ?? null
    : null,
);

function resetConfirm() {
  confirmClear.value = false;
  clearTimeout(confirmTimer);
}

function updateScrollable() {
  const el = blockedDockEl.value;
  blockedScrollable.value = Boolean(el && el.scrollHeight > el.clientHeight + 2);
}

function onAdd(app: AppCatalogItem) {
  if (props.saving) return;
  resetConfirm();
  const next = addToBlacklist(props.blacklist, app.id);
  if (next === props.blacklist) return;
  emit("save", next, `已屏蔽「${app.name}」`, [...props.blacklist]);
}

function onRemove(id: string, name: string) {
  if (props.saving) return;
  resetConfirm();
  if (hoveredId.value === id) hoveredId.value = null;
  emit("save", removeFromBlacklist(props.blacklist, id), `已恢复「${name}」`, [...props.blacklist]);
}

function onClearAll() {
  if (props.saving) return;
  if (!confirmClear.value) {
    confirmClear.value = true;
    clearTimeout(confirmTimer);
    confirmTimer = setTimeout(() => { confirmClear.value = false; }, 3_500);
    return;
  }
  resetConfirm();
  hoveredId.value = null;
  emit("save", [], "已清空应用黑名单", [...props.blacklist]);
}

function onClearFilter() {
  emit("update:searchQuery", "");
  searchInputEl.value?.focus();
}

watch(
  () => props.blacklist.length,
  () => {
    void nextTick(updateScrollable);
  },
);

onMounted(async () => {
  void nextTick(updateScrollable);
  let items: AppCatalogItem[] | null = null;
  try {
    items = await fetchAppCatalog();
    if (!unmounted) catalog.value = items;
  } catch (error) {
    if (!unmounted) emit("error", String(error));
  } finally {
    if (!unmounted) {
      loading.value = false;
      void nextTick(updateScrollable);
    }
  }
  if (!items || unmounted) return;
  const blocked = blockedSet.value;
  const missing = [
    ...items.filter((app) => !app.icon && blocked.has(app.id)),
    ...items.filter((app) => !app.icon && !blocked.has(app.id)),
  ].map((app) => `app:${app.id}`);
  if (missing.length > 0) {
    void loadMissingIcons(
      missing,
      fetchAppIcons,
      (icons) => {
        if (Object.keys(icons).length === 0) return;
        catalog.value = catalog.value.map((app) => {
          const icon = icons[`app:${app.id}`];
          return icon && !app.icon ? { ...app, icon } : app;
        });
      },
      () => unmounted,
    );
  }
});

onUnmounted(() => {
  unmounted = true;
  clearTimeout(confirmTimer);
});
</script>

<template>
  <!-- Top: Compact Icon Dock (capped at 2 rows so it never squeezes the picker) -->
  <section class="settings-group blacklist-group-blocked" aria-label="已屏蔽应用">
    <div class="settings-group-head">
      <h3 class="settings-group-title">
        已屏蔽应用
        <span class="blacklist-count-pill">{{ blacklist.length }}</span>
        <span class="blacklist-title-hint">· 点击图标恢复</span>
      </h3>
      <button
        v-if="blacklist.length >= 2"
        class="blacklist-mini-btn"
        :class="{ 'is-danger': confirmClear }"
        type="button"
        :disabled="saving"
        @click="onClearAll"
      >
        {{ confirmClear ? "再次点击确认" : "清空全部" }}
      </button>
    </div>

    <div
      ref="blockedDockEl"
      class="blacklist-dock"
      :class="{ 'is-empty': blockedEntries.length === 0 }"
    >
      <template v-if="blockedEntries.length > 0">
        <button
          v-for="entry in blockedEntries"
          :key="entry.id"
          class="blacklist-icon-btn"
          type="button"
          :disabled="saving"
          :title="!entry.installed && !loading ? `${entry.id}（未安装）` : `${entry.name} (${entry.id})`"
          :aria-label="`移除 ${entry.name}`"
          @mouseenter="hoveredId = entry.id"
          @focus="hoveredId = entry.id"
          @mouseleave="hoveredId = null"
          @blur="hoveredId = null"
          @click="onRemove(entry.id, entry.name)"
        >
          <img v-if="entry.icon" class="blacklist-squircle" :src="entry.icon" alt="" aria-hidden="true" />
          <span
            v-else
            class="blacklist-squircle is-fallback"
            :class="{ 'is-missing': !entry.installed && !loading }"
            aria-hidden="true"
          >
            <svg class="stroke-icon"><use href="#i-app" /></svg>
          </span>
          <span v-if="!entry.installed && !loading" class="blacklist-missing-dot" aria-hidden="true" />
          <span class="blacklist-remove-badge" aria-hidden="true">×</span>
        </button>
      </template>
      <span v-else class="blacklist-empty-inline">暂无屏蔽的应用，点击下方任意图标即可添加</span>
    </div>

    <div class="blacklist-caption">
      <div v-if="hoveredEntry" class="blacklist-caption-main">
        <strong>{{ hoveredEntry.name }}</strong>
        <span v-if="!hoveredEntry.installed && !loading" class="settings-pill is-warn">未安装</span>
        <span class="blacklist-caption-id">
          {{ !hoveredEntry.installed && !loading ? "· 重装后仍会屏蔽" : hoveredEntry.id }}
        </span>
      </div>
      <div v-else class="blacklist-caption-main">
        悬停图标查看应用名与 Bundle ID，点击即可移出黑名单
      </div>
      <span class="blacklist-caption-tail">
        {{ hoveredEntry ? "点击移除" : blockedScrollable ? "滚动查看全部" : "" }}
      </span>
    </div>
  </section>

  <!-- Bottom: Spacious Click-to-Block App Icon Grid -->
  <section class="settings-group blacklist-group-picker" aria-label="添加应用">
    <div class="settings-group-head">
      <h3 class="settings-group-title">
        添加应用
        <span class="blacklist-count-pill">{{ availableApps.length }}</span>
        <span class="blacklist-title-hint">· 点击图标加入黑名单</span>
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
    <div v-else-if="availableApps.length > 0" class="blacklist-grid-wrap">
      <div class="blacklist-grid">
        <button
          v-for="app in availableApps"
          :key="app.id"
          class="blacklist-tile"
          type="button"
          :disabled="saving"
          :title="`${app.name} · ${app.id}\n点击加入黑名单`"
          @click="onAdd(app)"
        >
          <img v-if="app.icon" class="blacklist-squircle is-picker" :src="app.icon" alt="" aria-hidden="true" />
          <span v-else class="blacklist-squircle is-picker is-fallback" aria-hidden="true">
            <svg class="stroke-icon"><use href="#i-app" /></svg>
          </span>
          <span class="blacklist-block-badge" aria-hidden="true">
            <svg class="stroke-icon" viewBox="0 0 24 24">
              <circle cx="12" cy="12" r="8" />
              <path d="M6.3 6.3l11.4 11.4" />
            </svg>
          </span>
          <span class="blacklist-tile-label">{{ app.name }}</span>
        </button>
      </div>
    </div>
    <div v-else class="blacklist-empty">没有匹配的未屏蔽应用</div>
  </section>
</template>
