export function resolvedLocale(value: string): string | undefined {
  return value === "system" ? undefined : value;
}
export function formatNumber(value: number, locale = "system"): string {
  try {
    return new Intl.NumberFormat(resolvedLocale(locale)).format(value);
  } catch {
    return new Intl.NumberFormat("en").format(value);
  }
}
export function formatDate(
  seconds: number,
  locale = "system",
  mode = "absolute",
  now = Date.now(),
): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "Date unavailable";
  const date = new Date(seconds * 1000);
  if (Number.isNaN(date.getTime())) return "Date unavailable";
  try {
    if (mode === "relative") {
      const delta = (date.getTime() - now) / 1000;
      for (const [unit, size] of [
        ["year", 31536000],
        ["month", 2592000],
        ["day", 86400],
        ["hour", 3600],
        ["minute", 60],
        ["second", 1],
      ] as const)
        if (Math.abs(delta) >= size || unit === "second")
          return new Intl.RelativeTimeFormat(resolvedLocale(locale), {
            numeric: "auto",
          }).format(Math.round(delta / size), unit);
    }
    return new Intl.DateTimeFormat(resolvedLocale(locale), {
      dateStyle: "medium",
      timeStyle: "short",
    }).format(date);
  } catch {
    return new Intl.DateTimeFormat("en", {
      dateStyle: "medium",
      timeStyle: "short",
    }).format(date);
  }
}
export function initials(name: string): string {
  const cleaned = name.trim();
  if (!cleaned) return "?";
  const words = cleaned.split(/[\s/_-]+/u).filter(Boolean);
  return words.length > 1
    ? `${Array.from(words[0])[0]}${Array.from(words.at(-1)!)[0]}`.toLocaleUpperCase()
    : Array.from(cleaned).slice(0, 2).join("").toLocaleUpperCase();
}
