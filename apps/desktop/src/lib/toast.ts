import { onScopeDispose, ref } from "vue";

export function useToast(defaultDuration = 2_000) {
  const toastMessage = ref("");
  let timer: ReturnType<typeof setTimeout> | undefined;
  let disposed = false;

  function showToast(message: string, duration?: unknown) {
    if (disposed || !message.trim()) return;
    const ms = typeof duration === "number" && Number.isFinite(duration)
      ? Math.min(Math.max(duration, 600), 6_000)
      : defaultDuration;
    clearTimeout(timer);
    toastMessage.value = message.trim();
    timer = setTimeout(() => { toastMessage.value = ""; }, ms);
  }

  onScopeDispose(() => {
    disposed = true;
    clearTimeout(timer);
  });
  return { toastMessage, showToast };
}
