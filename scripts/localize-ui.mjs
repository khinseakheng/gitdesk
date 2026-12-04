// Migrate only display text; never translate identifiers, commands, user paths or enum comparisons.
import ts from "typescript";
import { readFile, writeFile, readdir, mkdir } from "node:fs/promises";
import { dirname, relative, resolve } from "node:path";
const catalog = new Set();
async function files(path) {
  const result = [];
  for (const item of await readdir(path, { withFileTypes: true })) {
    const full = `${path}/${item.name}`;
    if (item.isDirectory()) result.push(...(await files(full)));
    else if (/\.tsx$/.test(item.name)) result.push(full);
  }
  return result;
}
function textContent(text) {
  const lines = text.split(/\r\n|\n|\r/);
  let last = 0;
  lines.forEach((line, index) => {
    if (/[^ \t]/.test(line)) last = index;
  });
  return lines
    .map((line, index) => {
      let value = line.replace(/\t/g, " ");
      if (index !== 0) value = value.replace(/^ +/, "");
      if (index !== lines.length - 1) value = value.replace(/ +$/, "");
      return value ? value + (index !== last ? " " : "") : "";
    })
    .join("");
}
for (const path of await files("src")) {
  const source = ts.createSourceFile(
    path,
    await readFile(path, "utf8"),
    ts.ScriptTarget.Latest,
    true,
    ts.ScriptKind.TSX,
  );
  let used = false,
    labelUsed = false;
  const result = ts.transform(source, [
    (context) => {
      const f = context.factory;
      const call = (text) => {
        catalog.add(text);
        used = true;
        return f.createCallExpression(f.createIdentifier("t"), undefined, [
          f.createStringLiteral(text),
        ]);
      };
      const display = (expression) => {
        if (
          ts.isCallExpression(expression) &&
          ts.isIdentifier(expression.expression) &&
          expression.expression.text === "t" &&
          expression.arguments.length &&
          ts.isStringLiteral(expression.arguments[0])
        ) {
          catalog.add(expression.arguments[0].text);
          used = true;
          return expression;
        }
        if (ts.isStringLiteral(expression)) return call(expression.text);
        if (ts.isConditionalExpression(expression))
          return f.updateConditionalExpression(
            expression,
            expression.condition,
            expression.questionToken,
            display(expression.whenTrue),
            expression.colonToken,
            display(expression.whenFalse),
          );
        if (
          ts.isBinaryExpression(expression) &&
          [
            ts.SyntaxKind.QuestionQuestionToken,
            ts.SyntaxKind.BarBarToken,
          ].includes(expression.operatorToken.kind)
        )
          return f.updateBinaryExpression(
            expression,
            expression.left,
            expression.operatorToken,
            display(expression.right),
          );
        if (
          ts.isPropertyAccessExpression(expression) &&
          /^(d|definition|current|c|command|palette)\.(label|description|name|dependency)$/.test(
            expression.getText(source),
          )
        ) {
          labelUsed = true;
          return f.createCallExpression(
            f.createIdentifier("translateLabel"),
            undefined,
            [expression],
          );
        }
        return expression;
      };
      const visit = (node) => {
        if (
          ts.isCallExpression(node) &&
          ts.isIdentifier(node.expression) &&
          node.expression.text === "t" &&
          node.arguments.length &&
          ts.isStringLiteral(node.arguments[0])
        ) {
          catalog.add(node.arguments[0].text);
          return node;
        }
        if (ts.isJsxText(node)) {
          const value = textContent(node.text);
          return value.trim()
            ? f.createJsxExpression(undefined, call(value))
            : node;
        }
        if (
          ts.isJsxAttribute(node) &&
          ["aria-label", "title", "placeholder", "alt"].includes(
            node.name.getText(source),
          ) &&
          node.initializer
        ) {
          if (ts.isStringLiteral(node.initializer))
            return f.updateJsxAttribute(
              node,
              node.name,
              f.createJsxExpression(undefined, call(node.initializer.text)),
            );
          if (
            ts.isJsxExpression(node.initializer) &&
            node.initializer.expression
          )
            return f.updateJsxAttribute(
              node,
              node.name,
              f.updateJsxExpression(
                node.initializer,
                display(node.initializer.expression),
              ),
            );
        }
        if (ts.isJsxAttribute(node)) {
          const strip = (child) => {
            if (
              ts.isCallExpression(child) &&
              ts.isIdentifier(child.expression) &&
              ["t", "translateLabel"].includes(child.expression.text) &&
              child.arguments.length === 1
            )
              return child.arguments[0];
            return ts.visitEachChild(child, strip, context);
          };
          return ts.visitEachChild(node, strip, context);
        }
        if (ts.isJsxExpression(node) && node.expression)
          return f.updateJsxExpression(
            node,
            ts.visitEachChild(display(node.expression), visit, context),
          );
        return ts.visitEachChild(node, visit, context);
      };
      return (root) => ts.visitNode(root, visit);
    },
  ]);
  let output = ts
    .createPrinter({ newLine: ts.NewLineKind.LineFeed })
    .printFile(result.transformed[0]);
  if (
    (used || labelUsed) &&
    !source.statements.some(
      (node) =>
        ts.isImportDeclaration(node) &&
        node.moduleSpecifier.text.endsWith("/locale/messages"),
    )
  ) {
    let pathTo = relative(
      dirname(resolve(path)),
      resolve("src/shared/locale/messages"),
    ).replaceAll("\\", "/");
    if (!pathTo.startsWith(".")) pathTo = `./${pathTo}`;
    output =
      `import { ${[used ? "t" : "", labelUsed ? "translateLabel" : ""].filter(Boolean).join(", ")} } from ${JSON.stringify(pathTo)};\n` +
      output;
  }
  if (used || labelUsed) await writeFile(path, output);
  result.dispose();
}
const registry = JSON.parse(
  await readFile("src/features/preferences/registry/settings.json", "utf8"),
);
for (const setting of registry.settings) {
  catalog.add(setting.label);
  catalog.add(setting.description);
}
for (const path of [
  "src/features/preferences/registry/categories.ts",
  "src/shared/commands/registry.ts",
]) {
  const source = ts.createSourceFile(
    path,
    await readFile(path, "utf8"),
    ts.ScriptTarget.Latest,
    true,
  );
  const collect = (node) => {
    if (
      ts.isPropertyAssignment(node) &&
      ["name", "label", "description", "dependency"].includes(
        node.name.getText(source),
      ) &&
      ts.isStringLiteral(node.initializer)
    )
      catalog.add(node.initializer.text);
    ts.forEachChild(node, collect);
  };
  collect(source);
}
await mkdir("src/shared/locale/locales", { recursive: true });
await writeFile(
  "src/shared/locale/locales/en.json",
  JSON.stringify(
    Object.fromEntries([...catalog].sort().map((text) => [text, text])),
    null,
    2,
  ) + "\n",
);
console.log(
  `Localized ${catalog.size} English display strings. Identifiers and user content were not translated.`,
);
