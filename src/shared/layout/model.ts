import schema from "./schema.json";
export interface Bounds {
  x: number;
  y: number;
  width: number;
  height: number;
}
export interface Layout {
  sidebarWidth: number;
  inspectorWidth: number;
  window: Bounds | null;
  maximized: boolean;
}
export interface LayoutSnapshot {
  schemaVersion: number;
  revision: number;
  profileId: string;
  workspaceId: string;
  windowId: string;
  data: Layout;
}
export const defaultLayout: Layout = { ...schema.defaults };
export function validateLayout(value: unknown): asserts value is Layout {
  if (!value || typeof value !== "object" || Array.isArray(value))
    throw new Error("Invalid layout data.");
  const layout = value as Layout;
  if (
    Object.keys(layout).some(
      (key) =>
        !["sidebarWidth", "inspectorWidth", "window", "maximized"].includes(
          key,
        ),
    ) ||
    !Number.isInteger(layout.sidebarWidth) ||
    layout.sidebarWidth < schema.limits.sidebarMin ||
    layout.sidebarWidth > schema.limits.sidebarMax ||
    !Number.isInteger(layout.inspectorWidth) ||
    layout.inspectorWidth < schema.limits.inspectorMin ||
    layout.inspectorWidth > schema.limits.inspectorMax ||
    typeof layout.maximized !== "boolean"
  )
    throw new Error("Layout values are outside supported bounds.");
  if (layout.window !== null) {
    const window = layout.window;
    if (
      !window ||
      typeof window !== "object" ||
      Object.keys(window).sort().join(",") !== "height,width,x,y" ||
      ![window.x, window.y, window.width, window.height].every(
        Number.isSafeInteger,
      ) ||
      Math.abs(window.x) > schema.limits.coordinateMax ||
      Math.abs(window.y) > schema.limits.coordinateMax ||
      window.width < 1 ||
      window.height < 1 ||
      window.width > schema.limits.windowMax ||
      window.height > schema.limits.windowMax
    )
      throw new Error("Invalid saved window bounds.");
  }
}
export interface WorkArea extends Bounds {
  scaleFactor: number;
}
export function visibleBounds(
  saved: Bounds,
  monitors: WorkArea[],
): Bounds | null {
  const areas = monitors.filter(
    (area) =>
      [area.x, area.y, area.width, area.height, area.scaleFactor].every(
        Number.isFinite,
      ) &&
      area.width > 0 &&
      area.height > 0 &&
      area.scaleFactor > 0,
  );
  if (!areas.length) return null;
  const overlap = (area: Bounds) =>
    Math.max(
      0,
      Math.min(saved.x + saved.width, area.x + area.width) -
        Math.max(saved.x, area.x),
    ) *
    Math.max(
      0,
      Math.min(saved.y + saved.height, area.y + area.height) -
        Math.max(saved.y, area.y),
    );
  const area = areas.reduce((best, area) =>
    overlap(area) > overlap(best) ? area : best,
  );
  const width = Math.round(
      Math.min(
        area.width,
        Math.max(schema.limits.windowMinWidth * area.scaleFactor, saved.width),
      ),
    ),
    height = Math.round(
      Math.min(
        area.height,
        Math.max(
          schema.limits.windowMinHeight * area.scaleFactor,
          saved.height,
        ),
      ),
    );
  return {
    x: Math.round(
      Math.max(area.x, Math.min(saved.x, area.x + area.width - width)),
    ),
    y: Math.round(
      Math.max(area.y, Math.min(saved.y, area.y + area.height - height)),
    ),
    width,
    height,
  };
}
export function initialPanels(): { left: number; right: number } {
  try {
    const value = JSON.parse(localStorage.getItem("gitdesk.layout") ?? "null");
    const layout = {
      ...defaultLayout,
      sidebarWidth: value?.left ?? defaultLayout.sidebarWidth,
      inspectorWidth: value?.right ?? defaultLayout.inspectorWidth,
    };
    validateLayout(layout);
    return { left: layout.sidebarWidth, right: layout.inspectorWidth };
  } catch {
    return {
      left: defaultLayout.sidebarWidth,
      right: defaultLayout.inspectorWidth,
    };
  }
}
