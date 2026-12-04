# Conflict implementation scope

The complete E01–E04 contract remains in docs/TASKS.md and docs/PARITY.md. This page tracks the user-prioritized conflict work without reducing that backlog.

| Capability | Current implementation | Acceptance still needed |
| --- | --- | --- |
| Detect active operation and reopen | Merge/cherry-pick/revert/rebase/am/sequencer markers in snapshot generation and banner | Native UI/platform evidence, malformed/multi-operation cases |
| Inspect base/ours/theirs | Opaque file-handle stage IDs/modes and bounded object content | Native UI, more byte-name/SHA-256 content fixtures |
| Binary/large/symlink/gitlink reads | Explicit binary/large/pointer fallback; literal symlink blob text | Native mode-specific UI and real submodule workflows |
| Mark saved resolutions | Exact-byte saved-text/binary/link/deletion review/consent and guarded index publication; chosen gitlink pointer; no working-file write | Unix native UI, restart/crash, other-platform file adapter |
| Three-way editable result/per-hunk choices/navigation | Pending E02; Monaco dependency is absent and registry lookup fails EAI_AGAIN | Implementation, genuine persistence/consumer settings and native acceptance |
| Deletion/binary/symlink/gitlink/rename resolution | Saved deletion/binary/symlink staging, chosen gitlink pointer and actual rename/rename path-by-path fixture | Working-result editing/renaming, mixed gitlink type conflicts, large files, native/platform acceptance |
| Reopen resolved conflict | Pending E03 | Saved stage/recovery source ownership, explicit confirmation, restart handling |
| External merge tool | Pending E03/J13 | Executable/structured argument configuration, explicit trust/launch, reconcile result, real installed-tool acceptance |
| Continue/abort/skip | Pending E04 | Operation-specific reviewed state, complete staged/index preview, unresolved gating, prevent repo exec/editor/hook surprises, diagnostics, recovery tests |
| Visual/manual/platform verification | Blocked here by Chromium socket restrictions; Linux native graphical and other OS environments unavailable | Real screenshots and workflow matrix; no row fully verified |

Complete conflict support is not claimed. Do not expose draft-only controls as resolution, silently stage files on view, assume ours/theirs means the same thing during rebase, execute repository tools or automatically remove Git locks.

Remaining implementation order after saved-file staging: explicit working-result save and whole-file/per-hunk editor with original content guards, reopen/external tools, then reviewed operation continuation/abort/skip and end-to-end/platform evidence. Inspect actual native Git state at every boundary. Keep operation/ref mutations in native Git and preserve unrelated index/worktree changes.
