// Only one resize may be in flight. Coalesce intermediate search measurements
// so an older height can never be applied after the destination view's height.
export function createPanelResizer(apply: (height: number) => Promise<void>) {
  let requested = 0;
  let applied: number | undefined;
  let resizing = false;

  return async function resize(height: number) {
    requested = height;
    if (resizing || requested === applied) return;

    resizing = true;
    try {
      while (requested !== applied) {
        const target = requested;
        try {
          await apply(target);
          applied = target;
        } catch {
          // Retry on the next measurement, or continue to a newer view now.
          applied = undefined;
          if (target === requested) return;
        }
      }
    } finally {
      resizing = false;
    }
  };
}
