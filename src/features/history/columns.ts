export const optionalColumns = ["refs", "author", "date", "sha"] as const;
export type Column = (typeof optionalColumns)[number];
export type Visibility = "auto" | "show" | "hide";
export type ColumnVisibility = Record<Column, Visibility>;

export function readColumnVisibility(raw: string | null): ColumnVisibility {
  let value: unknown;
  try {
    value = JSON.parse(raw ?? "null");
  } catch {
    value = null;
  }
  const saved =
    value && typeof value === "object"
      ? (value as Partial<Record<Column, unknown>>)
      : {};
  const result: ColumnVisibility = {
    refs: "auto",
    author: "auto",
    date: "auto",
    sha: "auto",
  };
  for (const column of optionalColumns) {
    const mode = saved[column];
    if (mode === "show" || mode === "hide") result[column] = mode;
  }
  return result;
}

export const resizableColumns = [...optionalColumns, "message"] as const;
export type WidthColumn = (typeof resizableColumns)[number];

export const defaultColumnWidths: Record<WidthColumn, number> = {
  refs: 124,
  author: 86,
  date: 132,
  sha: 78,
  message: 128,
};

export function minimumColumnWidth(column: WidthColumn) {
  return column === "message" ? 128 : 64;
}

export const maximumColumnWidth = 420;

export function readColumnWidths(raw: string | null) {
  const result = { ...defaultColumnWidths };
  try {
    const saved: unknown = JSON.parse(raw ?? "null");
    if (!saved || typeof saved !== "object") return result;
    for (const column of resizableColumns) {
      const value = (saved as Record<string, unknown>)[column];
      if (typeof value === "number" && Number.isFinite(value)) {
        result[column] = Math.max(
          minimumColumnWidth(column),
          Math.min(maximumColumnWidth, Math.round(value)),
        );
      }
    }
  } catch {
    // Invalid preferences fall back to the default widths.
  }
  return result;
}

export const defaultColumnOrder = [
  "refs",
  "graph",
  "message",
  "author",
  "date",
  "sha",
] as const;
export type HistoryColumn = (typeof defaultColumnOrder)[number];

export function readColumnOrder(raw: string | null): HistoryColumn[] {
  const columns = new Set<HistoryColumn>();
  try {
    const saved: unknown = JSON.parse(raw ?? "null");
    if (Array.isArray(saved)) {
      for (const column of saved) {
        if (defaultColumnOrder.some((known) => known === column))
          columns.add(column);
      }
    }
  } catch {
    // Use the default order if the saved value cannot be read.
  }
  for (const column of defaultColumnOrder) columns.add(column);
  return [...columns];
}
