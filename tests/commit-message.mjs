import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";
const { outputText } = ts.transpileModule(
  await readFile("src/features/commits/message.ts", "utf8"),
  {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.ESNext,
    },
  },
);
const { splitCommitTemplate } = await import(
  `data:text/javascript,${encodeURIComponent(outputText)}`
);
assert.deepEqual(splitCommitTemplate("Summary\r\n\r\nBody\r\nMore\r\n"), {
  summary: "Summary",
  body: "Body\nMore",
});
assert.deepEqual(splitCommitTemplate("Title\nDescription"), {
  summary: "Title",
  body: "Description",
});
assert.deepEqual(splitCommitTemplate("\n"), { summary: "", body: "" });
assert.throws(() => splitCommitTemplate("x".repeat(201)));
assert.throws(() => splitCommitTemplate("ស".repeat(67)));
assert.throws(() => splitCommitTemplate("Title\n" + "x".repeat(16001)));
assert.deepEqual(splitCommitTemplate("Title\n" + "x".repeat(16000)), {
  summary: "Title",
  body: "x".repeat(16000),
});
console.log(
  "PASS: commit template field splitting, CRLF, empty values and UTF-8 byte limits.",
);
