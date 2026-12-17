import { computed, nextTick, onScopeDispose, watch, type Ref } from "vue";
import { GRID_COLS } from "../types";
import type { useLauncherSearch } from "./search";

export function useResultNavigation(
  search: ReturnType<typeof useLauncherSearch>,
  inputEl: Ref<HTMLInputElement | null>,
  resultsEl: Ref<HTMLDivElement | null>,
) {
  const { query, appItems, orderedItems, selected, select, loading } = search;
  const lowerItemCount = computed(() => orderedItems.value.length - appItems.value.length);
  let hoverTimer: ReturnType<typeof setTimeout> | undefined;
  let lastMouseX = -1;
  let lastMouseY = -1;

  watch([orderedItems, loading], () => {
    clearItemHover();
    if (!loading.value) {
      void nextTick(() => {
        if (selected.value === 0 && resultsEl.value) resultsEl.value.scrollTop = 0;
        else scrollSelectedIntoView();
      });
    }
  });
  onScopeDispose(clearItemHover);

  function onItemHover(index: number, event: MouseEvent) {
    if (event.clientX === lastMouseX && event.clientY === lastMouseY) return;
    lastMouseX = event.clientX;
    lastMouseY = event.clientY;

    window.clearTimeout(hoverTimer);
    if (selected.value === index) return;
    hoverTimer = window.setTimeout(() => {
      select(index);
    }, 60);
  }

  function clearItemHover() {
    window.clearTimeout(hoverTimer);
  }

  function scrollSelectedIntoView() {
    const container = resultsEl.value;
    const active = container?.querySelector<HTMLElement>(
      `#result-${selected.value}`,
    );
    if (!container || !active) return;

    const containerRect = container.getBoundingClientRect();
    const activeRect = active.getBoundingClientRect();
    const padding = 8;

    if (activeRect.top < containerRect.top + padding) {
      container.scrollTop -= containerRect.top + padding - activeRect.top;
    } else if (activeRect.bottom > containerRect.bottom - padding) {
      container.scrollTop += activeRect.bottom - (containerRect.bottom - padding);
    }
  }

  function selectIndex(nextIndex: number) {
    window.clearTimeout(hoverTimer);
    select(nextIndex);
    void nextTick(scrollSelectedIntoView);
  }

  function handleNavigationKey(event: KeyboardEvent): boolean {
    if (loading.value) return false;
    const appsLen = appItems.value.length;
    const rowsLen = lowerItemCount.value;
    const totalLen = appsLen + rowsLen;
    if (totalLen === 0) return false;

    const idx = selected.value;

    // 2D Grid navigation when selection is in the top App Icon Grid
    if (appsLen > 0 && idx < appsLen) {
      const input = inputEl.value;
      const atInputEnd =
        !input ||
        (input.selectionStart === query.value.length &&
          input.selectionEnd === query.value.length);

      if (event.key === "ArrowRight" && (!query.value || atInputEnd)) {
        event.preventDefault();
        if (idx + 1 < appsLen) {
          selectIndex(idx + 1);
        } else if (rowsLen > 0) {
          selectIndex(appsLen);
        }
        return true;
      }

      if (event.key === "ArrowLeft" && (!query.value || idx > 0)) {
        if (idx > 0) {
          event.preventDefault();
          selectIndex(idx - 1);
          return true;
        }
        return false;
      }

      if (event.key === "ArrowDown") {
        event.preventDefault();
        const currentRow = Math.floor(idx / GRID_COLS);
        const lastGridRow = Math.floor((appsLen - 1) / GRID_COLS);

        if (currentRow < lastGridRow) {
          selectIndex(Math.min(idx + GRID_COLS, appsLen - 1));
        } else if (rowsLen > 0) {
          selectIndex(appsLen);
        } else {
          selectIndex(idx % GRID_COLS);
        }
        return true;
      }

      if (event.key === "ArrowUp") {
        event.preventDefault();
        if (idx >= GRID_COLS) {
          selectIndex(idx - GRID_COLS);
        } else if (rowsLen > 0) {
          selectIndex(totalLen - 1);
        } else if (appsLen > GRID_COLS) {
          const lastRowStart =
            Math.floor((appsLen - 1) / GRID_COLS) * GRID_COLS;
          selectIndex(Math.min(lastRowStart + (idx % GRID_COLS), appsLen - 1));
        }
        return true;
      }

      return false;
    }

    // 1D Row navigation when selection is in the lower File / Item list
    if (rowsLen > 0) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        if (idx + 1 < totalLen) {
          selectIndex(idx + 1);
        } else {
          selectIndex(0);
        }
        return true;
      }

      if (event.key === "ArrowUp") {
        event.preventDefault();
        if (idx > appsLen) {
          selectIndex(idx - 1);
        } else if (appsLen > 0) {
          const lastRowStart =
            Math.floor((appsLen - 1) / GRID_COLS) * GRID_COLS;
          selectIndex(lastRowStart);
        } else {
          selectIndex(totalLen - 1);
        }
        return true;
      }
    }

    return false;
  }

  return { onItemHover, clearItemHover, handleNavigationKey, lowerItemCount };
}
