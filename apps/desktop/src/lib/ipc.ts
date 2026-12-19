import { invoke } from "@tauri-apps/api/core";
import {
  listen,
  type Event as TauriEvent,
  type UnlistenFn,
} from "@tauri-apps/api/event";
import type {
  AppCatalogItem,
  BootstrapInfo,
  PluginRelease,
  PluginSessionInfo,
  Scope,
  SearchResult,
  SettingsPatch,
  SettingsSnapshot,
  StoreCatalogResponse,
  StoreConfig,
} from "../types";

export function fetchBootstrap(): Promise<BootstrapInfo> {
  return invoke<BootstrapInfo>("bootstrap");
}

export function fetchAppCatalog(): Promise<AppCatalogItem[]> {
  return invoke<AppCatalogItem[]>("app_catalog");
}

export function fetchAppIcons(ids: string[]): Promise<Record<string, string>> {
  return invoke("app_icons", { ids });
}

export function searchItems(
  query: string,
  scope: Scope,
): Promise<SearchResult[]> {
  return invoke<SearchResult[]>("search", { query, scope });
}

export function searchFiles(query: string): Promise<SearchResult[]> {
  return invoke<SearchResult[]>("search_files", { query });
}

export function executeItem(itemId: string): Promise<void> {
  return invoke("execute", { itemId });
}

export function pasteClipboardItem(itemId: string): Promise<void> {
  return invoke("clipboard_paste", { itemId });
}

export function hideLauncherPanel(): Promise<void> {
  return invoke("hide_panel");
}

export function setPanelHeight(height: number): Promise<void> {
  return invoke("set_panel_height", { height });
}

export function openPluginSession(id: string): Promise<PluginSessionInfo> {
  return invoke<PluginSessionInfo>("plugin_open", { id });
}

export function closePluginSession(pluginId?: string): Promise<void> {
  return invoke("plugin_close", { pluginId: pluginId ?? null });
}

export function callPluginBridge(
  pluginId: string,
  method: string,
  params: Record<string, unknown> = {},
): Promise<unknown> {
  return invoke("plugin_bridge", { pluginId, method, params });
}

export function fetchPluginStoreConfig(): Promise<StoreConfig> {
  return invoke<StoreConfig>("plugin_store_config");
}

export function fetchPluginStore(
  forceRefresh = false,
): Promise<StoreCatalogResponse> {
  return invoke<StoreCatalogResponse>("plugin_store_list", { forceRefresh });
}

export function installStorePlugin(
  release: PluginRelease,
  registryUrl: string,
): Promise<void> {
  const { id, version, sha256, apiVersion, minHostVersion, permissions, networkAllow } = release;
  return invoke("plugin_store_install", {
    expected: { id, version, sha256, apiVersion, minHostVersion, permissions, networkAllow },
    registryUrl,
  });
}

export function uninstallStorePlugin(
  pluginId: string,
  clearData = false,
): Promise<void> {
  return invoke("plugin_store_uninstall", { pluginId, clearData });
}

export function fetchSettings(): Promise<SettingsSnapshot> {
  return invoke<SettingsSnapshot>("settings_get");
}

export function updateSettings(patch: SettingsPatch): Promise<SettingsSnapshot> {
  return invoke<SettingsSnapshot>("settings_update", { patch });
}

export function syncSystemAppIcon(systemDark: boolean): Promise<void> {
  return invoke("settings_sync_app_icon", { systemDark });
}

export function openAccessibilitySettings(): Promise<void> {
  return invoke("settings_open_accessibility");
}

export function clearClipboardHistory(): Promise<SettingsSnapshot> {
  return invoke<SettingsSnapshot>("settings_clear_clipboard");
}

export function resetAppUsageStats(): Promise<SettingsSnapshot> {
  return invoke<SettingsSnapshot>("settings_reset_usage");
}

export function createEventRegistry() {
  let disposed = false;
  const unlisteners: UnlistenFn[] = [];

  return {
    on<T = unknown>(
      eventName: string,
      handler: (event: TauriEvent<T>) => void,
    ) {
      void listen<T>(eventName, handler)
        .then((unlisten) => {
          if (disposed) {
            unlisten();
          } else {
            unlisteners.push(unlisten);
          }
        })
        .catch(() => {
          // Event registration failure should not break the launcher UI.
        });
    },
    dispose() {
      disposed = true;
      for (const unlisten of unlisteners) {
        unlisten();
      }
      unlisteners.length = 0;
    },
  };
}
