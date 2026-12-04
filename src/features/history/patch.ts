export interface PatchLine {
  kind: "add" | "remove" | "context" | "meta";
  text: string;
  oldLine?: number;
  newLine?: number;
  hunkIndex?: number;
  changeIndex?: number;
}

export function patchLines(patch: string): PatchLine[] {
  let oldLine = 0;
  let newLine = 0;
  let oldRemaining = 0;
  let newRemaining = 0;
  return patch
    .replace(/\n$/, "")
    .split("\n")
    .map((text) => {
      const hunk = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(text);
      if (hunk) {
        oldLine = Number(hunk[1]);
        newLine = Number(hunk[3]);
        oldRemaining = Number(hunk[2] ?? 1);
        newRemaining = Number(hunk[4] ?? 1);
        return { kind: "meta", text };
      }
      if (text.startsWith("+") && newRemaining > 0) {
        newRemaining--;
        return { kind: "add", text: text.slice(1), newLine: newLine++ };
      }
      if (text.startsWith("-") && oldRemaining > 0) {
        oldRemaining--;
        return { kind: "remove", text: text.slice(1), oldLine: oldLine++ };
      }
      if (text.startsWith(" ") && oldRemaining > 0 && newRemaining > 0) {
        oldRemaining--;
        newRemaining--;
        return {
          kind: "context",
          text: text.slice(1),
          oldLine: oldLine++,
          newLine: newLine++,
        };
      }
      return { kind: "meta", text };
    });
}

/** Changed-line ordinals match native +/- order and restart at each hunk. */
export function selectablePatchLines(lines: PatchLine[]): PatchLine[] {
  let hunkIndex = -1;
  let changeIndex = 0;
  return lines.map((line) => {
    if (
      line.kind === "meta" &&
      /^@@ -\d+(?:,\d+)? \+\d+(?:,\d+)? @@/.test(line.text)
    ) {
      hunkIndex++;
      changeIndex = 0;
      return { ...line, hunkIndex };
    }
    if (hunkIndex >= 0 && (line.kind === "add" || line.kind === "remove")) {
      return { ...line, hunkIndex, changeIndex: changeIndex++ };
    }
    return line;
  });
}

export function splitPatch(lines: PatchLine[]) {
  const rows: { left?: PatchLine; right?: PatchLine; meta?: PatchLine }[] = [];
  for (let index = 0; index < lines.length;) {
    const line = lines[index++];
    if (line.kind === "meta") rows.push({ meta: line });
    else if (line.kind === "context") rows.push({ left: line, right: line });
    else {
      const removed = line.kind === "remove" ? [line] : [];
      const added = line.kind === "add" ? [line] : [];
      while (lines[index]?.kind === "remove" || lines[index]?.kind === "add") {
        const changed = lines[index++];
        (changed.kind === "remove" ? removed : added).push(changed);
      }
      for (let i = 0; i < Math.max(removed.length, added.length); i++) {
        rows.push({ left: removed[i], right: added[i] });
      }
    }
  }
  return rows;
}
