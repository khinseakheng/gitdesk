import { spawn } from "node:child_process";
import { accessSync, constants } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join } from "node:path";
import { createRequire } from "node:module";

// Preserve configured toolchains and fall back to rustup's bin directory.
const env = { ...process.env };
const pathKey =
  Object.keys(env).find((key) => key.toLowerCase() === "path") ?? "PATH";
const cargoName = process.platform === "win32" ? "cargo.exe" : "cargo";
const hasCargo = (directory) => {
  try {
    accessSync(join(directory, cargoName), constants.X_OK);
    return true;
  } catch {
    return false;
  }
};
if (!(env[pathKey] || "").split(delimiter).some(hasCargo)) {
  const cargoBin = join(env.CARGO_HOME || join(homedir(), ".cargo"), "bin");
  if (!hasCargo(cargoBin)) {
    console.error("Cargo was not found. Install Rust: https://rustup.rs");
    process.exit(1);
  }
  env[pathKey] = [cargoBin, env[pathKey]].filter(Boolean).join(delimiter);
}

const require = createRequire(import.meta.url);
const child = spawn(
  process.execPath,
  [require.resolve("@tauri-apps/cli/tauri.js"), ...process.argv.slice(2)],
  { env, stdio: "inherit" },
);
for (const signal of ["SIGINT", "SIGTERM"]) {
  process.on(signal, () => child.kill(signal));
}
child.on("error", (error) => {
  console.error(error.message);
  process.exitCode = 1;
});
child.on("exit", (code) => {
  process.exitCode = code ?? 1;
});
