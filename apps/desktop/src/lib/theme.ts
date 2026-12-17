import { computed, onScopeDispose, ref, watch } from "vue";
import type { ThemeMode } from "../types";

export function useTheme(
  onSystemAppearanceChange?: (systemDark: boolean) => void,
) {
  const themePreference = ref<ThemeMode>("system");
  const media = window.matchMedia("(prefers-color-scheme: light)");
  const systemLight = ref(media.matches);
  const onChange = (event: MediaQueryListEvent) => {
    systemLight.value = event.matches;
    onSystemAppearanceChange?.(!event.matches);
  };
  media.addEventListener("change", onChange);
  onScopeDispose(() => media.removeEventListener("change", onChange));

  const resolvedTheme = computed(() => themePreference.value === "system"
    ? (systemLight.value ? "light" : "dark")
    : themePreference.value);
  watch(resolvedTheme, (theme) => {
    document.documentElement.dataset.theme = theme;
  }, { immediate: true });
  return { themePreference, resolvedTheme };
}
