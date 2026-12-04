# ADR 0002: Read-only inspection and object-only clone until trusted checkout

Date: 2026-12-01. Status: accepted temporary boundary; B01 remains blocked.

Opening a repository only discovers paths and reads status. GitDesk overrides fsmonitor, hooks path, submodule recursion, inherited Git environment and optional index locks. Status ignores submodules. Error strings do not expose raw Git stderr, repository content, authenticated URLs or subprocess arguments. File paths stay raw bytes in the core; IPC currently provides only generation-bound opaque handles and lossy display labels. Non-UTF8 repository roots are explicitly refused by SQLite registration rather than silently aliased.

Trust records explicit consent but does not enable arbitrary execution. Future writer operations must consult backend trust and share per-common-directory serialization before they are exposed. The current host has no general writer IPC or frontend command runner. The trust flag is not a claim of a completed sandbox/security audit.

Clone validates transport and refuses HTTP, ext transport, leading option arguments and HTTPS userinfo. Git runs without a shell. HTTPS verification is forced on; SSH uses strict known-host checking with no interactive password capture. System Git configuration and credential helpers still require a broader audit and real network tests; A03 is not verified.

Clone atomically reserves a new directory and runs --no-checkout --no-local. This downloads data without running working-tree filters from unreviewed configuration. The interface explicitly says no checkout. Completion is reported as objects cloned, never as a ready worktree. A cancelled/failed clone can leave an incomplete destination, which GitDesk never deletes automatically. Existing destinations are always refused. Completing trusted checkout is a required B01 follow-up, with preview and appropriate per-repo lock, not a silently removed requirement.

Polling is the initial refresh fallback. It is not a filesystem watcher/cache implementation. Auto-fetch, hooks, checkout, filters and terminal execution are not exposed in this slice. Their authorization and process behavior must be validated as implemented.
