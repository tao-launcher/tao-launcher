export type ResultKind = "app" | "command" | "file" | "clipboard" | "plugin";
export type IconName = "app" | "command" | "file" | "clip" | "plugin";
export type Scope =
  | "all"
  | "apps"
  | "commands"
  | "files"
  | "clipboard"
  | "plugins";

export interface SearchResult {
  id: string;
  kind: ResultKind;
  title: string;
  subtitle: string;
  hint: string;
  icon: string | null;
  score: number;
  matchType?: string | null;
}

export interface PluginSessionInfo {
  id: string;
  name: string;
  entryUrl: string;
  iconUrl: string | null;
  requestedHeight: number;
}

export type StorePluginStatus =
  | "not_installed"
  | "installed"
  | "update_available"
  | "incompatible";

export interface PluginRelease {
  id: string;
  version: string;
  sha256: string | null;
  apiVersion: number;
  minHostVersion: string | null;
  permissions: string[];
  networkAllow: string[];
}

export interface StorePluginItem extends PluginRelease {
  name: string;
  installedVersion: string | null;
  status: StorePluginStatus;
  compatible: boolean;
  incompatibleReason: string | null;
  isUserInstalled: boolean;
  isBuiltin: boolean;
  description: string;
  author: string;
  category: string;
  keywords: string[];
  permissionReasons: Record<string, string>;
  iconUrl: string | null;
  sizeBytes: number;
}

export interface StoreConfig {
  registryUrl: string;
  defaultRegistryUrl: string;
}

export interface StoreCatalogResponse extends StoreConfig {
  updatedAt: string | null;
  fromCache: boolean;
  warning: string | null;
  items: StorePluginItem[];
}

export type ThemeMode = "system" | "dark" | "light";
export type AppIconMode = "theme" | "dark" | "light";

export interface BootstrapInfo {
  appCount: number;
  theme: ThemeMode;
}

export interface AppCatalogItem {
  id: string;
  name: string;
  path: string;
  bundleId: string | null;
  icon: string | null;
}

export interface AppSettings {
  launcherHotkey: string;
  clipboardHotkey: string;
  theme: ThemeMode;
  appIcon: AppIconMode;
  idleAppRows: number;
  hideOnBlur: boolean;
  smartPluginInference: boolean;
  clipboardEnabled: boolean;
  clipboardRetentionDays: number;
  clipboardMaxItems: number;
  appBlacklist: string[];
}

export interface SettingsPatch extends Partial<AppSettings> {
  launchAtLogin?: boolean;
  registryUrl?: string;
}

export interface SettingsSnapshot {
  settings: AppSettings;
  launchAtLogin: boolean;
  registryUrl: string;
  defaultRegistryUrl: string;
  accessibilityGranted: boolean;
  launcherHotkeyError: string | null;
  clipboardHotkeyError: string | null;
  appCount: number;
  pluginCount: number;
  clipboardCount: number;
  version: string;
}

export interface HighlightSegment {
  text: string;
  matched: boolean;
}

export const GRID_COLS = 8;

export const KIND_LABELS: Record<ResultKind, string> = {
  app: "应用",
  command: "命令",
  file: "文件",
  clipboard: "剪贴板",
  plugin: "插件",
};

export const KIND_ICONS: Record<ResultKind, IconName> = {
  app: "app",
  command: "command",
  file: "file",
  clipboard: "clip",
  plugin: "plugin",
};

export const SCOPE_LABELS: Record<Scope, string> = {
  all: "全部",
  apps: "应用",
  commands: "命令",
  files: "文件",
  clipboard: "剪贴板",
  plugins: "插件",
};

export const SCOPE_ORDER: readonly Scope[] = [
  "all",
  "apps",
  "commands",
  "files",
  "clipboard",
  "plugins",
];

const COMMAND_PREFIX_RE = /^\s*[>＞]\s*/;

export function hasCommandPrefix(query: string): boolean {
  return COMMAND_PREFIX_RE.test(query);
}

export function stripCommandPrefix(query: string): string {
  return query.replace(COMMAND_PREFIX_RE, "");
}

export function getFileExtension(item: SearchResult): string {
  if (item.kind !== "file") return "";

  const dot = item.title.lastIndexOf(".");
  if (dot <= 0 || dot === item.title.length - 1) return "";

  const extension = item.title.slice(dot + 1).toLowerCase();
  return /^[a-z0-9]{1,5}$/.test(extension) ? extension : "";
}

export function splitHighlight(
  text: string,
  rawQuery: string,
): HighlightSegment[] {
  const query = stripCommandPrefix(rawQuery).trim();
  if (!query || !text) {
    return [{ text, matched: false }];
  }

  const foldedQuery = query.toLowerCase();
  // Whole-string casing handles contextual mappings such as Greek final sigma.
  const foldedText = text.toLowerCase();
  const index = foldedText.indexOf(foldedQuery);
  if (index === -1) {
    return [{ text, matched: false }];
  }

  let start = index;
  let end = index + foldedQuery.length;
  // Only build offsets for length-changing mappings such as İ -> i̇.
  if (foldedText.length !== text.length) {
    let original = 0;
    let folded = 0;
    for (const char of text) {
      const next = folded + char.toLowerCase().length;
      if (folded <= index && index < next) start = original;
      original += char.length;
      if (next >= end) {
        end = original;
        break;
      }
      folded = next;
    }
  }

  const parts: HighlightSegment[] = [];
  if (start > 0) {
    parts.push({ text: text.slice(0, start), matched: false });
  }
  parts.push({ text: text.slice(start, end), matched: true });
  if (end < text.length) {
    parts.push({ text: text.slice(end), matched: false });
  }
  return parts;
}
