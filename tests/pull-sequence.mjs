import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";
const { outputText } = ts.transpileModule(
  await readFile("src/features/remotes/pullSequence.ts", "utf8"),
  {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.ESNext,
    },
  },
);
const { PullSequence } = await import(
  `data:text/javascript,${encodeURIComponent(outputText)}`
);
const sequence = new PullSequence();
sequence.begin("fetch", "native-source", { id: "repo" });
sequence.retry("unrelated", "wrong");
assert.equal(sequence.forOperation("wrong"), null);
sequence.retry("fetch", "signed-in-fetch");
assert.equal(sequence.forOperation("fetch"), null);
assert.equal(
  sequence.forOperation("signed-in-fetch").sourceId,
  "native-source",
);
sequence.clear("fetch");
assert.equal(sequence.forOperation("signed-in-fetch").repo.id, "repo");
sequence.retry("signed-in-fetch", "second-sign-in");
sequence.clear("second-sign-in");
assert.equal(
  sequence.forOperation("second-sign-in"),
  null,
  "cancel sign-in stops continuation",
);
sequence.retry("second-sign-in", "late-retry");
assert.equal(sequence.forOperation("late-retry"), null);
sequence.select(1);
sequence.begin("a", "source-a", { id: "repo-a" });
sequence.select(2);
sequence.select(3);
assert.equal(
  sequence.forOperation("a"),
  null,
  "away/back must invalidate Pull",
);
sequence.begin("b", "source-b", { id: "repo-b" });
sequence.clear("a");
assert.equal(sequence.forOperation("b").sourceId, "source-b");
sequence.clear("b");
assert.equal(
  sequence.forOperation("b"),
  null,
  "Cancel prevents even a racing successful fetch from continuing",
);
sequence.retry("a", "late-auth");
assert.equal(sequence.forOperation("late-auth"), null);
console.log(
  "Pull sign-in, cancellation and selection continuation checks passed",
);
