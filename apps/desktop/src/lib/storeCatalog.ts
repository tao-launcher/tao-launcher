import { onScopeDispose, ref } from "vue";
import type { StoreCatalogResponse, StorePluginItem } from "../types.ts";

export function useStoreCatalog(
  fetchCatalog: (force: boolean) => Promise<StoreCatalogResponse>,
  saveSource: (url: string) => Promise<string>,
  showToast: (message: string) => void,
) {
  const items = ref<StorePluginItem[]>([]);
  const registryUrl = ref("");
  const defaultRegistryUrl = ref("");
  const updatedAt = ref<string | null>(null);
  const fromCache = ref(false);
  const loading = ref(true);
  const refreshing = ref(false);
  const savingSource = ref(false);
  const errorMessage = ref("");
  const sourceInput = ref("");
  const showSourceEditor = ref(false);
  let generation = 0;
  let disposed = false;

  async function loadCatalog(force = false) {
    const current = ++generation;
    refreshing.value = force;
    loading.value = !items.value.length;
    errorMessage.value = "";
    try {
      const res = await fetchCatalog(force);
      if (disposed || current !== generation) return;
      items.value = res.items;
      registryUrl.value = res.registryUrl;
      defaultRegistryUrl.value = res.defaultRegistryUrl;
      if (!showSourceEditor.value) sourceInput.value = res.registryUrl;
      updatedAt.value = res.updatedAt;
      fromCache.value = res.fromCache;
      errorMessage.value = res.warning ?? "";
      if (force && !res.warning) showToast(`已刷新仓库，共 ${res.items.length} 个插件`);
    } catch (error) {
      if (!disposed && current === generation) errorMessage.value = String(error);
    } finally {
      if (!disposed && current === generation) {
        loading.value = false;
        refreshing.value = false;
      }
    }
  }

  async function saveRegistrySource(reset = false) {
    if (savingSource.value) return;
    savingSource.value = true;
    try {
      const url = await saveSource(reset ? "" : sourceInput.value.trim());
      if (disposed) return;
      // An old card must never issue an install against the new registry.
      items.value = [];
      updatedAt.value = null;
      fromCache.value = false;
      registryUrl.value = sourceInput.value = url;
      showSourceEditor.value = false;
      await loadCatalog(true);
    } catch (error) {
      if (!disposed) errorMessage.value = String(error);
    } finally {
      if (!disposed) savingSource.value = false;
    }
  }

  onScopeDispose(() => { disposed = true; });
  return {
    items, registryUrl, defaultRegistryUrl, updatedAt, fromCache, loading,
    refreshing, savingSource, errorMessage, sourceInput, showSourceEditor,
    loadCatalog, saveRegistrySource,
  };
}
