# GitDesk

An independent, local-first visual Git desktop client built with Tauri, Rust, React and TypeScript. Browse commit history, inspect diffs, stage changes and manage branches from one workspace. Native Git runs repository operations; SQLite stores application settings and activity.

**GitDesk is under active development.** Features have different implementation and acceptance states; complete GitKraken parity and production readiness are not claimed. The full 93-task roadmap is tracked in [TASKS](docs/TASKS.md) and [PARITY](docs/PARITY.md).

## Current capabilities

- Open and initialize local repositories, browse for folders, and keep recent repositories, favorites and tabs. Clone downloads objects without checking out files.
- Explore a commit graph with branch and remote labels, author initials, search and configurable columns. Select commits to inspect metadata and changed files.
- Review unified or split diffs, stage and unstage files, and apply supported hunk or selected-line changes, including text additions and deletions.
- Compose reviewed commits and amendments; create, switch, rename and delete local branches, and configure upstream tracking.
- Manage remotes, fetch, pull with fast-forward-only behavior, push branches and manage supported local and remote tag operations.
- Inspect active Git operations and conflict stages. Review and stage saved text, binary, symlink and deletion resolutions, or select a submodule conflict pointer on supported Unix systems.
- Customize appearance, scale and graph presentation, and inspect persistent Activity records and recovery warnings.

These are implemented capabilities, not a claim that every platform and edge case is verified. See [PROGRESS](docs/PROGRESS.md) for validation evidence and [conflict support](docs/CONFLICTS.md) for its remaining scope. Conflict reopening code is present, but its latest acceptance work is still in progress.

## Run locally

Install these prerequisites:

- Node.js 22 and npm.
- Rust/Cargo with `rustfmt` and Clippy.
- Native Git 2.31 or newer.
- The [Tauri 2 prerequisites for your platform](https://v2.tauri.app/start/prerequisites/), including Apple Command Line Tools for macOS desktop development, WebKitGTK 4.1 development packages on Linux, or the Windows C++ build tools and WebView2 runtime on Windows.

On macOS with Homebrew, run `xcode-select --install` if the Command Line Tools are missing, then install Node.js and Rust:

```sh
brew install node@22 rust
export PATH="$(brew --prefix node@22)/bin:$PATH"
```

Then install the locked frontend dependencies and launch the desktop app:

```sh
npm ci
npm run desktop
```

The desktop command starts the Vite development server automatically. Both frontend and Rust lockfiles are checked in; keep them when installing or building.

For a browser-only interface preview:

```sh
npm run dev
```

Open the URL printed by Vite, normally `http://127.0.0.1:1420`. **Browser preview cannot access local repositories or run Git operations.** Use desktop mode to test repository workflows.

The desktop scripts find Cargo on `PATH`, with a fallback to `$CARGO_HOME/bin` or `~/.cargo/bin`. For direct Cargo commands and the native check scripts, ensure Cargo is on `PATH`:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
```

## Build a desktop package

Build on the target operating system after installing its Tauri prerequisites:

```sh
npm run desktop:build
```

Bundles are written under `src-tauri/target/release/bundle/` in a standard native build.

For a Windows `.exe` installer, run the provided helper in Windows PowerShell from the project directory:

```powershell
.\scripts\build-windows.ps1
```

The helper installs locked npm dependencies and builds an NSIS installer in `src-tauri\target\release\bundle\nsis\`. A Linux/WSL build produces a Linux application; use a Windows build environment for this installer workflow. Full Windows/WSL integration remains on the roadmap.

Installer builds still require signing and platform acceptance before they can be treated as production releases.

## Checks

Run the main source, native and UI checks:

```sh
npm run check
npm run check:core
npm run check:desktop
npm run test:ui
```

`check` runs formatting, linting, TypeScript checks and a production frontend build. `check:core` runs Rust formatting, Clippy, tests and a build using cached dependencies in offline mode. `check:desktop` checks the Tauri host and requires native platform libraries. A first build may need network access to populate dependency caches.

The browser suite finds Chrome or Chromium in macOS Applications folders, on `PATH` or in a Linux Playwright Chromium cache. Override the executable when needed:

```sh
GITDESK_CHROMIUM=/path/to/chromium npm run test:ui
```

Chromium must be permitted to start and use its required sockets. Restricted environments can block it before assertions run; browser checks also do not replace native desktop acceptance.

Additional focused checks are available:

```sh
npm run test:storage
npm run test:operations
npm run test:session
npm run test:preferences
npm run check:registry
npm run test:activity
npm run test:layout
npm run test:refs
npm run test:status
npm run test:commits
npm run test:tags
```

Storage checks require Python 3 linked against SQLite 3.38 or newer. On macOS, use a recent Homebrew Python or equivalent if the system Python has an older SQLite. Native repository tests use disposable repositories.

## Privacy and repository trust

GitDesk requires no application account, analytics service, external AI or repository upload. Remote operations contact the Git server you select and require its permissions and authentication.

Repositories are treated as untrusted. Repository hooks, filters and tools are restricted; trust does not enable arbitrary repository code. Supported remote flows can use explicitly permitted system credential helpers or one-attempt HTTPS credentials. GitDesk does not offer persistent password/token storage or complete OS keychain management.

Mutations use typed native commands and reviewed targets. Existing Git locks are not automatically removed, and Activity recovery warnings require inspecting repository state before retrying. Universal undo is not promised.

## Project structure and roadmap

| Path              | Purpose                                                        |
| ----------------- | -------------------------------------------------------------- |
| `src/app/`        | Desktop shell and application coordination                     |
| `src/features/`   | Graph, diffs, staging, branches, remotes and preferences       |
| `src/shared/`     | Typed IPC, settings, layout, themes and localization           |
| `src-tauri/core/` | Native Git runner, parsers and repository operations           |
| `src-tauri/src/`  | Tauri commands, application state and SQLite storage           |
| `tests/`          | Frontend behavior, storage and browser checks                  |
| `docs/`           | Roadmap, implementation evidence, architecture and screenshots |

The integrated terminal, built-in three-way conflict editor, operation continue/abort/skip controls and broader provider integrations are unfinished. Other workflows and platform coverage remain tracked in the full backlog.

- [Implementation contract](GitKraken-Codex-Implementation-v2.md) — current requirements; v1 is preserved for history.
- [Task checklist](docs/TASKS.md) and [parity ledger](docs/PARITY.md) — complete scope and acceptance gaps.
- [Progress](docs/PROGRESS.md) — recorded checks, blockers and next work.
- [Architecture decisions](docs/ADR/) — implementation choices and safety boundaries.
- [Contribution instructions](AGENTS.md) — sequential implementation and verification requirements.

When editing canonical settings or palette JSON, run `python3 scripts/generate-preferences.py`, followed by the registry and preference checks. Generated files are checked in.

GitDesk uses its own identity and assets. GitKraken documentation is a public workflow reference; this is an independent project.
