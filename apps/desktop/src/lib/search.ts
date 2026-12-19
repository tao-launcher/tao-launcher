import { computed, onScopeDispose, ref, shallowRef, watch } from "vue";
import {
  hasCommandPrefix,
  KIND_LABELS,
  stripCommandPrefix,
  type Scope,
  type SearchResult,
} from "../types.ts";

const MAX_ROW_ITEMS = 30;
const DEBOUNCE_MS = 30;

export function pluginLaunchInput(item: SearchResult, query: string) {
  const matchType = item.matchType ?? null;
  return {
    pluginId: item.id.replace(/^plugin:/, ""),
    initialQuery: matchType ? stripCommandPrefix(query).trim() : "",
    matchType,
  };
}

export function groupResults(results: SearchResult[], selectedId?: string) {
  const apps: SearchResult[] = [];
  const rows: SearchResult[] = [];
  for (const item of results) {
    (item.kind === "app" ? apps : rows).push(item);
  }

  // Scores choose the best 30 rows across sources. Section order determines
  // display and keyboard order, with the app grid always first.
  const groups = {
    plugin: [] as SearchResult[],
    file: [] as SearchResult[],
    other: [] as SearchResult[],
  };
  rows.sort((a, b) => b.score - a.score);
  // A late batch must not evict the row the user is about to open.
  const selectedIndex = selectedId ? rows.findIndex((item) => item.id === selectedId) : -1;
  if (selectedIndex >= MAX_ROW_ITEMS) rows[MAX_ROW_ITEMS - 1] = rows[selectedIndex];
  for (const item of rows.slice(0, MAX_ROW_ITEMS)) {
    const key = item.kind === "plugin" || item.kind === "file" ? item.kind : "other";
    groups[key].push(item);
  }

  const ordered = [...apps];
  const sections = [];
  for (const [key, items] of Object.entries(groups)) {
    if (!items.length) continue;
    const kind = items[0].kind;
    const title = key === "plugin" && items.every((item) => item.matchType)
      ? "推荐插件"
      : items.every((item) => item.kind === kind) ? KIND_LABELS[kind] : "功能与记录";
    sections.push({ key, title, items, offset: ordered.length });
    ordered.push(...items);
  }
  return { apps, sections, ordered };
}

interface SearchSources {
  local: (query: string, scope: Scope) => Promise<SearchResult[]>;
  files: (query: string) => Promise<SearchResult[]>;
}

export function useLauncherSearch(sources: SearchSources) {
  const query = ref("");
  const scope = ref<Scope>("all");
  const composing = ref(false);
  const groups = shallowRef(groupResults([]));
  const selected = ref(0);
  const loading = ref(true);
  const filesPending = ref(false);
  const errorMessage = ref("");
  const appItems = computed(() => groups.value.apps);
  const sections = computed(() => groups.value.sections);
  const orderedItems = computed(() => groups.value.ordered);
  const displayScope = computed<Scope>(() =>
    hasCommandPrefix(query.value) ? "commands" : scope.value,
  );
  let generation = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let pendingEnter: (() => void) | undefined;
  let moved = false;
  let active = false;

  function cancelSearch() {
    active = false;
    generation++;
    clearTimeout(timer);
    timer = undefined;
    pendingEnter = undefined;
    filesPending.value = false;
    loading.value = false;
    // A settings change can clear history while this view is hidden. Never
    // render cached clipboard text on the way back, even for a single frame.
    if (orderedItems.value.some((item) => item.kind === "clipboard")) {
      publish(orderedItems.value.filter((item) => item.kind !== "clipboard"));
    }
  }

  function select(index: number) {
    if (loading.value || index < 0 || index >= orderedItems.value.length) return;
    pendingEnter = undefined;
    selected.value = index;
    moved = true;
  }

  function flushEnter() {
    if (!pendingEnter || loading.value || composing.value) return;
    // Enter pressed before any results arrived should use the final first row.
    if (
      filesPending.value &&
      !appItems.value.length &&
      sections.value[0]?.key !== "plugin"
    ) return;
    const action = pendingEnter;
    pendingEnter = undefined;
    if (orderedItems.value.length > 0) action();
  }

  function requestEnter(action: () => void) {
    if (composing.value) return;
    // Once a result is visible, Enter always acts on that selection.
    if (!loading.value && orderedItems.value.length) {
      pendingEnter = undefined;
      action();
      return;
    }
    pendingEnter = action;
    if (timer !== undefined) {
      clearTimeout(timer);
      void fetchResults();
    } else {
      flushEnter();
    }
  }

  function publish(results: SearchResult[]) {
    const selectedId = moved ? orderedItems.value[selected.value]?.id : undefined;
    groups.value = groupResults(results, selectedId);
    const index = selectedId ? orderedItems.value.findIndex((item) => item.id === selectedId) : -1;
    selected.value = Math.max(index, 0);
    moved = index >= 0;
    if (selectedId && !moved) pendingEnter = undefined;
  }

  async function fetchResults(refresh = false) {
    timer = undefined;
    const current = ++generation;
    const input = query.value;
    const source = scope.value;
    const isCurrent = () =>
      generation === current && query.value === input && scope.value === source;
    const includeFiles = (displayScope.value === "all" || displayScope.value === "files")
      && /^.{2}/us.test(input.trim());
    // During refresh keep the visible selection actionable until both sources
    // are ready. An intermediate local-only list would drop a selected file.
    const keepVisible = refresh && !loading.value && orderedItems.value.length > 0;
    let local: SearchResult[];
    try {
      local = source === "files" && displayScope.value === "files"
        ? [] : await sources.local(input, source);
    } catch (error) {
      if (!isCurrent()) return;
      errorMessage.value = String(error);
      groups.value = groupResults([]);
      filesPending.value = false;
      loading.value = false;
      pendingEnter = undefined;
      return;
    }
    if (!isCurrent()) return;
    filesPending.value = includeFiles;
    if (!keepVisible || !includeFiles) publish(local);
    loading.value = false;
    flushEnter();
    if (!includeFiles || !isCurrent()) return;

    try {
      const files = await sources.files(input);
      if (!isCurrent()) return;
      if (files.length || keepVisible) publish([...local, ...files]);
    } catch (error) {
      if (!isCurrent()) return;
      if (keepVisible) publish(local);
      if (!local.length) errorMessage.value = String(error);
    } finally {
      if (isCurrent()) {
        filesPending.value = false;
        flushEnter();
      }
    }
  }

  function refreshSearch() {
    if (!active || composing.value || timer !== undefined) return;
    errorMessage.value = "";
    return fetchResults(true);
  }

  function onClipboardCleared() {
    // Settings may have closed while the clear command was still in flight.
    if (active && (displayScope.value === "clipboard" || displayScope.value === "all")) {
      return runSearch();
    }
  }

  function runSearch(debounce = false) {
    cancelSearch();
    active = true;
    errorMessage.value = "";
    selected.value = 0;
    moved = false;
    loading.value = true;
    if (composing.value) return;
    if (debounce) {
      timer = setTimeout(fetchResults, DEBOUNCE_MS);
    } else {
      return fetchResults();
    }
  }

  watch([query, scope], ([input, next], [, previous]) => {
    void runSearch(next === previous && input !== "");
  });

  function showClipboard() {
    // Changing either ref already schedules one search through the watcher.
    if (scope.value === "clipboard" && !query.value) {
      void runSearch();
    } else {
      scope.value = "clipboard";
      query.value = "";
    }
  }

  function onCompositionStart() {
    composing.value = true;
    cancelSearch();
  }

  function onCompositionEnd() {
    composing.value = false;
    void runSearch(true);
  }

  onScopeDispose(cancelSearch);
  return {
    query, scope, displayScope, composing, loading, filesPending, errorMessage,
    appItems, sections, orderedItems, selected, select, runSearch, cancelSearch,
    refreshSearch, showClipboard, onClipboardCleared, requestEnter, onCompositionStart, onCompositionEnd,
  };
}
