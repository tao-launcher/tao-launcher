import type { AppCatalogItem } from "../types.ts";

export interface BlockedAppEntry {
  id: string;
  name: string;
  path: string | null;
  icon: string | null;
  installed: boolean;
}

export function addToBlacklist(list: string[], id: string): string[] {
  const trimmed = id.trim();
  if (!trimmed || list.includes(trimmed)) return list;
  return [...list, trimmed].sort();
}

export function removeFromBlacklist(list: string[], id: string): string[] {
  return list.filter((item) => item !== id);
}

export function filterCatalogApps(
  apps: AppCatalogItem[],
  blocked: ReadonlySet<string>,
  rawQuery: string,
): AppCatalogItem[] {
  const query = rawQuery.trim().toLowerCase();
  return apps.filter((app) => {
    if (blocked.has(app.id)) return false;
    if (!query) return true;
    return (
      app.name.toLowerCase().includes(query) ||
      app.id.toLowerCase().includes(query) ||
      app.path.toLowerCase().includes(query)
    );
  });
}

export function resolveBlockedEntries(
  blacklist: string[],
  apps: AppCatalogItem[],
): BlockedAppEntry[] {
  const byId = new Map(apps.map((app) => [app.id, app]));
  return blacklist.map((id) => {
    const app = byId.get(id);
    if (!app) {
      return { id, name: id, path: null, icon: null, installed: false };
    }
    return { id, name: app.name, path: app.path, icon: app.icon, installed: true };
  });
}
