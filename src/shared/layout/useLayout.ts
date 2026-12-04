import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  availableMonitors,
  getCurrentWindow,
  PhysicalPosition,
  PhysicalSize,
} from "@tauri-apps/api/window";
import { isDesktop, errorMessage } from "../ipc";
import {
  defaultLayout,
  validateLayout,
  visibleBounds,
  type Layout,
  type LayoutSnapshot,
} from "./model";
const context = {
  profileId: "default",
  workspaceId: "personal",
  windowId: "main",
};
export function useLayout(
  panels: { left: number; right: number },
  setPanels: (value: { left: number; right: number }) => void,
) {
  const [ready, setReady] = useState(false);
  const [error, setError] = useState("");
  const current = useRef<LayoutSnapshot>({
    schemaVersion: 1,
    revision: 0,
    ...context,
    data: { ...defaultLayout },
  });
  const pending = useRef<Promise<void>>(Promise.resolve());
  const panelsRef = useRef(panels);
  panelsRef.current = panels;
  const loadedPanels = useRef(false);
  const save = (patch: Partial<Layout>) => {
    const action = async () => {
      try {
        const data = { ...current.current.data, ...patch };
        validateLayout(data);
        let result: LayoutSnapshot;
        if (isDesktop)
          result = await invoke("layout_set", {
            ...context,
            expectedRevision: current.current.revision,
            data,
          });
        else {
          const stored = localStorage.getItem("gitdesk.workspace-layout.v1");
          if (
            stored &&
            JSON.parse(stored).revision !== current.current.revision
          )
            throw new Error(
              "Layout changed in another browser window. Reload to retry.",
            );
          result = {
            ...current.current,
            data,
            revision: current.current.revision + 1,
          };
          localStorage.setItem(
            "gitdesk.workspace-layout.v1",
            JSON.stringify(result),
          );
        }
        current.current = result;
        setError("");
      } catch (e) {
        setError(errorMessage(e));
      }
    };
    pending.current = pending.current.then(action, action);
  };
  const saveRef = useRef(save);
  saveRef.current = save;
  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const stops: (() => void)[] = [];
    async function start() {
      try {
        let result: LayoutSnapshot;
        if (isDesktop) result = await invoke("layout_get", context);
        else {
          const raw = localStorage.getItem("gitdesk.workspace-layout.v1");
          result = raw
            ? JSON.parse(raw)
            : {
                ...current.current,
                data: {
                  ...defaultLayout,
                  sidebarWidth: panelsRef.current.left,
                  inspectorWidth: panelsRef.current.right,
                },
              };
        }
        if (
          result.schemaVersion !== 1 ||
          result.profileId !== context.profileId ||
          result.workspaceId !== context.workspaceId ||
          result.windowId !== context.windowId ||
          !Number.isSafeInteger(result.revision) ||
          result.revision < 0
        )
          throw new Error("Saved layout context or version is invalid.");
        validateLayout(result.data);
        // Migrate legacy panel widths once, without replacing a native saved layout.
        if (result.revision === 0) {
          result = {
            ...result,
            data: {
              ...result.data,
              sidebarWidth: panelsRef.current.left,
              inspectorWidth: panelsRef.current.right,
            },
          };
          validateLayout(result.data);
        }
        if (!live) return;
        current.current = result;
        setPanels({
          left: result.data.sidebarWidth,
          right: result.data.inspectorWidth,
        });
        loadedPanels.current = true;
        if (isDesktop) {
          const window = getCurrentWindow();
          if (result.data.window) {
            const monitors = await availableMonitors();
            const bounds = visibleBounds(
              result.data.window,
              monitors.map((monitor) => ({
                ...monitor.workArea.position,
                ...monitor.workArea.size,
                scaleFactor: monitor.scaleFactor,
              })),
            );
            if (bounds) {
              await window.setSize(
                new PhysicalSize(bounds.width, bounds.height),
              );
              await window.setPosition(
                new PhysicalPosition(bounds.x, bounds.y),
              );
            }
          }
          if (result.data.maximized) await window.maximize();
          const capture = () => {
            clearTimeout(timer);
            timer = setTimeout(() => {
              void (async () => {
                try {
                  const maximized = await window.isMaximized();
                  let bounds = current.current.data.window;
                  if (!maximized) {
                    const { x, y } = await window.outerPosition();
                    const { width, height } = await window.innerSize();
                    bounds = { x, y, width, height };
                  }
                  if (live) saveRef.current({ window: bounds, maximized });
                } catch (e) {
                  if (live) setError(errorMessage(e));
                }
              })();
            }, 250);
          };
          for (const subscribe of [
            window.onMoved.bind(window),
            window.onResized.bind(window),
          ]) {
            const stop = await subscribe(capture);
            if (live) stops.push(stop);
            else stop();
          }
        }
      } catch (e) {
        if (live) setError(errorMessage(e));
      } finally {
        if (live) setReady(true);
      }
    }
    void start();
    return () => {
      live = false;
      clearTimeout(timer);
      stops.forEach((stop) => stop());
    };
  }, []);
  useEffect(() => {
    if (!ready || !loadedPanels.current) return;
    const timer = setTimeout(
      () =>
        saveRef.current({
          sidebarWidth: panels.left,
          inspectorWidth: panels.right,
        }),
      200,
    );
    return () => clearTimeout(timer);
  }, [ready, panels.left, panels.right]);
  return { error, ready };
}
