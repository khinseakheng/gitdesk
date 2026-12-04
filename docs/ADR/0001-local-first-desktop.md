# ADR 0001: Local-first desktop with an independently testable Git core

Date: 2026-12-01. Status: accepted architecture; desktop dependency validation pending.

Use the contract's Tauri 2, Rust, React/TypeScript/Vite foundation. GitDesk is the original product identity. Native Git CLI owns mutations; there is no server, account, analytics or AI requirement. No remote site is allowed to invoke privileged commands. Frontend IPC names explicit repository operations and opaque IDs rather than executable/argument inputs.

The dependency-free `src-tauri/core` crate is separate from the Tauri host. It can be compiled and tested against native Git in a restricted/offline environment. It is a production dependency of the desktop host, not a second Git implementation. The host adds SQLite and a serialized connection, registered path lookup and async command boundaries.

Only dependencies used in this foundation are introduced. Tailwind, Radix, Zustand, Query, Monaco, xterm and other contract defaults remain candidates as their slices begin. Using native dialog and CSS primitives in the initial shell avoids pretending those integrations are installed. Reconsider through another ADR when richer workflows need them.

Frontend packages are pinned to exact registry tarballs with integrity in package-lock.json, using available offline cache. Cargo core has a lockfile. The desktop Cargo dependency set and lockfile cannot yet be validated because registry access is denied and rusqlite is uncached. Generate and retain the desktop lockfile before treating A01 as verified.

SQLite owns repository registry and future settings/journal data. Git remains the repository source of truth. Tokens must use an OS credential store; that integration is not implemented. Settings/layout currently persist in webview localStorage and are not yet per-workspace.
