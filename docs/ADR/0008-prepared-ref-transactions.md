# 0008 — Revalidate ref shape while Git holds prepared locks

Date: 2026-12-04. Status: implemented for explicit update-ref call sites; native graphical/platform acceptance pending.

An expected old object ID and update-ref --no-deref do not alone prove that a selected direct ref is still direct. Temporary-repository race fixtures demonstrated same-OID symbolic substitutions being accepted by older tag, prune, tracking and commit publication paths. A missing destination can also be a dangling symbolic ref that ordinary ref inventory omits.

All explicit update-ref mutations now use a private native helper. The runner starts a NUL-delimited transaction, waits for Git's prepare acknowledgement, rechecks the captured repository snapshot and workflow-specific immediate ref states, and only then sends commit. Failure sends abort; Git owns locking and writes. Local validation disallows implicit transport. No frontend executable/argument/stdin API is introduced.

Immediate raw checks distinguish Missing, Direct(object ID) and Symbolic(target bytes), including dangling refs. Optional workflow validation rechecks commit plans, identity and staged tree or tag operation state. Commit/amend publication includes recovery-ref creation or exact direct-ref verification in the same transaction, so a refusal cannot leave a newly created recovery ref from that attempt. Existing direct recovery refs remain unchanged.

Git 2.43 rejects an explicit HEAD verification alongside publication to its referent as duplicate updates. Preparing publication to the current branch already locks HEAD. The implementation relies on that lock and revalidates the immediate symbolic HEAD target before commit. A regression attempts symbolic-ref HEAD during validation and verifies exclusion by the prepared lock.

Remote publication/deletion and local reconciliation cannot be one atomic transaction. If the server succeeds but local tracking state changes, preserve the competing ref and report that reconciliation needs review. Do not automatically retry, roll back the server or overwrite an external writer.

Fifteen new audit fixtures pass, including positive commit/amend and actual SHA-256 coverage; the complete core suite has 212 tests. Initial failing fixtures and corrected intermediate failures are recorded in docs/PROGRESS.md. Fixture directories use exclusive unique allocation to avoid collisions between concurrent test processes. All writes occur in disposable repositories.

This decision covers existing explicit update-ref transactions only. Remaining porcelain writers need separate review. Snapshot/plan validation does not lock all arbitrary external index/worktree writes after its final read, and unreferenced commit/tag objects may remain after refusal. No automatic cleanup or rollback is added. Native screenshots and Windows/macOS runtime acceptance remain pending.

References: [Git update-ref protocol](https://git-scm.com/docs/git-update-ref), [GitKraken tag workflows](https://help.gitkraken.com/gitkraken-desktop/tags/).
