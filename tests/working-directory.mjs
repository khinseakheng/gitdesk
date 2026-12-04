import assert from "node:assert/strict";
import { build } from "esbuild";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
// Render real components without invoking desktop IPC or opening a repository.
globalThis.window = {};
try {
  const compiled = await build({
    entryPoints: ["src/features/status/WorkingDirectory.tsx"],
    bundle: true,
    platform: "node",
    packages: "external",
    format: "esm",
    external: [
      "react",
      "react-dom",
      "react/*",
      "react-dom/*",
      "@tauri-apps/api/*",
    ],
    write: false,
  });
  const source = compiled.outputFiles[0].text.replace(
    /from "([^"\n]+)"/g,
    (_, name) => `from ${JSON.stringify(import.meta.resolve(name))}`,
  );
  const { WorkingDirectory } = await import(
    `data:text/javascript,${encodeURIComponent(source)}`
  );
  const base = {
    repo: { id: "1", name: "repo", trusted: true, missing: false },
    active: null,
    changed: async () => {},
    openDiff: () => {},
  };
  const snapshot = {
    repoId: "1",
    version: 1,
    branch: "feature/test",
    bare: false,
    filtersDisabled: false,
    files: [],
  };
  function render(value, repo = base.repo) {
    return renderToStaticMarkup(
      createElement(WorkingDirectory, { ...base, repo, snapshot: value }),
    );
  }
  for (let n = 0; n < 10; n++) {
    const html = render({ ...snapshot, version: n + 1 });
    assert.equal((html.match(/class="working-files"/g) ?? []).length, 1);
    assert.equal((html.match(/class="commit-composer"/g) ?? []).length, 1);
    assert.equal((html.match(/class="file-group"/g) ?? []).length, 0);
    assert.ok(html.includes("Working directory clean"));
    assert.ok(html.includes("You can draft a message now."));
    assert.equal((html.match(/>Stage all<\/button>/g) ?? []).length, 0);
    assert.equal((html.match(/>Unstage all<\/button>/g) ?? []).length, 0);
    assert.ok(!html.includes("staging-actions"));
  }
  const file = {
    handle: "2:0",
    pathId: "66696c65",
    displayPath: "src/<script>.tsx",
    index: "M",
    worktree: "M",
    conflicted: false,
  };
  const mixed = render({ ...snapshot, files: [file] });
  assert.equal((mixed.match(/class="file-row"/g) ?? []).length, 2);
  assert.ok(mixed.includes("&lt;script&gt;.tsx"));
  assert.ok(!mixed.includes("<script>"));
  const untracked = render({
    ...snapshot,
    files: [{ ...file, index: "?", worktree: "?" }],
  });
  assert.equal((untracked.match(/class="file-row"/g) ?? []).length, 1);
  assert.ok(untracked.includes('title="Untracked"'));
  const conflict = render({
    ...snapshot,
    files: [{ ...file, conflicted: true }],
  });
  assert.equal((conflict.match(/class="file-group"/g) ?? []).length, 3);
  assert.ok(conflict.includes("Resolve conflicts before committing."));
  const bare = render({ ...snapshot, bare: true });
  assert.ok(bare.includes("Bare repository"));
  assert.ok(!bare.includes("Working directory clean"));
  assert.ok(!bare.includes('class="commit-composer"'));
  assert.ok(!render(null).includes('class="working-files"'));
  assert.ok(
    !render(null, { ...base.repo, id: "2", name: "other" }).includes(
      "feature/test",
    ),
  );
  console.log(
    "PASS: working panel composition, repeated snapshot renders, mixed status, untracked/conflict groups, escaped filenames and repository loading state. DOM reconciliation and visual checks remain separate.",
  );
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
} finally {
  delete globalThis.window;
}
