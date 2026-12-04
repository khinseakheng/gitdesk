export function graphAvatar(author: string) {
  const name = author.replace(/\s*<[^>]*>\s*$/, "").trim();
  const parts = name.split(/\s+/).filter(Boolean);
  const initials =
    (parts.length > 1
      ? parts
          .slice(0, 2)
          .map((part) => Array.from(part)[0]?.toLocaleUpperCase() ?? "")
          .join("")
      : Array.from(parts[0] ?? "")
          .slice(0, 2)
          .join("")
          .toLocaleUpperCase()) || "?";
  let hash = 2166136261;
  for (const character of name || author) {
    hash ^= character.codePointAt(0) ?? 0;
    hash = Math.imul(hash, 16777619);
  }
  return { initials, hue: (hash >>> 0) % 360 };
}
