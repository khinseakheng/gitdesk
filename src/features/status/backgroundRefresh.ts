/** Native events are primary; focus and a slow visible-only timer recover missed events. */
export function startBackgroundRefresh(
  refresh: () => void,
  windowEvents: Pick<Window, "addEventListener" | "removeEventListener">,
  visibility: Pick<
    Document,
    "hidden" | "addEventListener" | "removeEventListener"
  >,
  schedule: typeof setInterval = setInterval,
  cancel: typeof clearInterval = clearInterval,
): () => void {
  const onFocus = () => {
    if (!visibility.hidden) refresh();
  };
  windowEvents.addEventListener("focus", onFocus);
  visibility.addEventListener("visibilitychange", onFocus);
  const timer = schedule(onFocus, 30000);
  return () => {
    cancel(timer);
    windowEvents.removeEventListener("focus", onFocus);
    visibility.removeEventListener("visibilitychange", onFocus);
  };
}
