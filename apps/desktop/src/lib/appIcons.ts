import { computed, shallowRef, watch, type Ref } from "vue";
import type { SearchResult } from "../types.ts";

// Keep the main thread available between AppKit drawing batches. The native
// index owns the cache and returns existing PNGs inline on subsequent searches.
const BATCH_SIZE = 4;

export async function loadMissingIcons(
  ids: string[],
  fetchIcons: (ids: string[]) => Promise<Record<string, string>>,
  onBatch: (icons: Record<string, string>) => void,
  isObsolete: () => boolean = () => false,
): Promise<void> {
  for (let start = 0; start < ids.length; start += BATCH_SIZE) {
    if (isObsolete()) return;
    const batch = ids.slice(start, start + BATCH_SIZE);
    try {
      const icons = await fetchIcons(batch);
      if (isObsolete()) return;
      onBatch(icons);
    } catch {
      // The fallback icon remains usable if AppKit can't supply a bitmap.
      if (isObsolete()) return;
    }
  }
}

export function useAppIcons(
  apps: Readonly<Ref<SearchResult[]>>,
  fetchIcons: (ids: string[]) => Promise<Record<string, string>>,
) {
  const tiles = shallowRef<SearchResult[]>([]);
  // Spotlight can republish the same app objects with new file results.
  // Keep the current icons and the in-flight batch in that case.
  const visible = computed<SearchResult[]>((previous) => {
    const rows = apps.value;
    return previous && previous.length === rows.length && rows.every((row, i) => row === previous[i])
      ? previous : rows;
  });
  watch(visible, async (rows, _, onCleanup) => {
    tiles.value = rows;
    const missing = rows.filter((row) => !row.icon).map((row) => row.id);
    let obsolete = false;
    onCleanup(() => { obsolete = true; });
    await loadMissingIcons(
      missing,
      fetchIcons,
      (icons) => {
        tiles.value = tiles.value.map((row) =>
          icons[row.id] ? { ...row, icon: icons[row.id] } : row,
        );
      },
      () => obsolete,
    );
  }, { immediate: true });
  return tiles;
}
