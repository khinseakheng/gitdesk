import { spawn } from "node:child_process";
import { readFile, writeFile } from "node:fs/promises";
import { resolve, join, delimiter } from "node:path";
import { tmpdir, homedir } from "node:os";
import { mkdtemp, rm } from "node:fs/promises";
import { existsSync, readdirSync, accessSync, constants } from "node:fs";
function installedBrowser() {
  if (process.env.GITDESK_CHROMIUM) return process.env.GITDESK_CHROMIUM;
  const executable = (path) => {
    try {
      accessSync(path, constants.X_OK);
      return true;
    } catch {
      return false;
    }
  };
  for (const name of [
    "chromium",
    "chromium-browser",
    "google-chrome",
    "google-chrome-stable",
  ]) {
    for (const directory of (process.env.PATH ?? "")
      .split(delimiter)
      .filter(Boolean)) {
      const path = join(directory, name);
      if (executable(path)) return path;
    }
  }
  if (process.platform === "darwin") {
    for (const directory of [
      "/Applications",
      join(homedir(), "Applications"),
    ]) {
      for (const name of ["Google Chrome", "Chromium"]) {
        const path = join(directory, `${name}.app`, "Contents", "MacOS", name);
        if (executable(path)) return path;
      }
    }
  }
  const cache = join(homedir(), ".cache", "ms-playwright");
  let entries = [];
  if (existsSync(cache))
    entries = readdirSync(cache)
      .filter((name) => name.startsWith("chromium-"))
      .sort((a, b) => b.localeCompare(a, undefined, { numeric: true }));
  for (const entry of entries) {
    for (const layout of ["chrome-linux64", "chrome-linux"]) {
      const path = join(cache, entry, layout, "chrome");
      if (executable(path)) return path;
    }
  }
  return "chromium";
}
export async function browser() {
  const binary = installedBrowser();
  const profile = await mkdtemp(join(tmpdir(), "gitdesk-browser-"));
  if (process.env.GITDESK_CHROMIUM && !existsSync(binary))
    throw new Error("GITDESK_CHROMIUM does not point to an installed browser.");
  const child = spawn(
    binary,
    [
      "--headless",
      "--no-sandbox",
      "--disable-crash-reporter",
      "--disable-crashpad",
      "--disable-gpu",
      "--disable-dev-shm-usage",
      "--no-first-run",
      "--disable-background-networking",
      "--no-default-browser-check",
      "--remote-debugging-pipe",
      `--user-data-dir=${profile}`,
    ],
    { stdio: ["ignore", "ignore", "pipe", "pipe", "pipe"] },
  );
  let next = 0;
  let buffer = "";
  let stderr = "";
  const pending = new Map();
  for (const stream of [child.stdio[3], child.stdio[4]])
    stream.on("error", (error) => {
      for (const job of pending.values())
        job.reject(new Error(`${error.message}: ${stderr.slice(-2000)}`));
    });
  child.stderr.on("data", (data) => {
    stderr += data.toString();
  });
  child.on("error", (error) => {
    for (const job of pending.values()) job.reject(error);
  });
  child.on("exit", () => {
    void rm(profile, { recursive: true, force: true });
    for (const job of pending.values())
      job.reject(new Error(`Chromium exited: ${stderr.slice(-1500)}`));
  });
  child.stdio[4].on("data", (data) => {
    buffer += data.toString();
    let index;
    while ((index = buffer.indexOf("\0")) !== -1) {
      const raw = buffer.slice(0, index);
      buffer = buffer.slice(index + 1);
      if (!raw) continue;
      const event = JSON.parse(raw);
      const job = pending.get(event.id);
      if (job) {
        pending.delete(event.id);
        if (event.error) job.reject(new Error(event.error.message));
        else job.resolve(event.result);
      }
    }
  });
  function send(method, params = {}, sessionId) {
    return new Promise((resolve, reject) => {
      const id = ++next;
      const timeout = setTimeout(() => {
        pending.delete(id);
        reject(new Error(`CDP timeout: ${method}. ${stderr.slice(-1000)}`));
      }, 15000);
      pending.set(id, {
        resolve: (result) => {
          clearTimeout(timeout);
          resolve(result);
        },
        reject: (error) => {
          clearTimeout(timeout);
          reject(error);
        },
      });
      child.stdio[3].write(
        JSON.stringify({
          id,
          method,
          params,
          ...(sessionId ? { sessionId } : {}),
        }) + "\0",
      );
    });
  }
  try {
    const { targetId } = await send("Target.createTarget", {
      url: "about:blank",
    });
    const { sessionId } = await send("Target.attachToTarget", {
      targetId,
      flatten: true,
    });
    const command = (method, params = {}) => send(method, params, sessionId);
    await command("Page.enable");
    await command("Runtime.enable");
    return { command, close: () => child.kill() };
  } catch (e) {
    child.kill();
    throw e;
  }
}
export async function inlineBuild() {
  const html = await readFile("dist/index.html", "utf8");
  const moduleTag = [
    ...html.matchAll(/<script[^>]+src="[^"]+"[^>]*><\/script>/g),
  ]
    .map((match) => match[0])
    .find((tag) => tag.includes('type="module"'));
  if (!moduleTag)
    throw new Error(
      "Production module script is missing. Run npm run build first.",
    );
  const script = moduleTag.match(/src="([^"]+)"/)[1];
  const css = html.match(/<link[^>]+href="([^"]+)"[^>]*>/)[1];
  const bootstrap = await readFile("dist/theme-init.js", "utf8");
  const result = html
    .replace(moduleTag, '<script type="module"></script>')
    .replace(
      /<script src="\/theme-init.js"><\/script>/,
      () => `<script>${bootstrap}</script>`,
    )
    .replace(/<link[^>]+href="[^"]+"[^>]*>/, "");
  const js = await readFile(`dist${script}`, "utf8");
  const style = await readFile(`dist${css}`, "utf8");
  const directory = await mkdtemp(join(tmpdir(), "gitdesk-preview-"));
  const file = join(directory, "index.html");
  await writeFile(
    file,
    result.replace(
      '<script type="module"></script>',
      () =>
        `<style>${style}</style><script type="module">${js.replaceAll("</script", "<\\/script")}</script>`,
    ),
  );
  return `file://${resolve(file)}`;
}
