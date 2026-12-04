import { invoke } from "@tauri-apps/api/core";
export type RepoId = string & { readonly __repo: unique symbol };
export interface RepoInfo {
  id: RepoId;
  worktreeId: string;
  path: string;
  name: string;
  trusted: boolean;
  favorite: boolean;
  missing: boolean;
  opened: boolean;
}
export interface TagDetails {
  repoId: RepoId;
  referenceHandle: string;
  name: string;
  oid: string;
  objectType: string;
  targetOid: string;
  targetType: string;
  annotation: {
    name: string;
    objectOid: string;
    objectType: string;
    tagger: {
      identity: string;
      timestamp: number | null;
      timezone: string | null;
    } | null;
    message: string;
    lossy: boolean;
    signaturePresent: boolean;
  } | null;
}
export interface RepoSession {
  repositories: RepoInfo[];
  activeRepoId: RepoId | null;
  version: number;
}
export type BranchTracking = {
  repoId: RepoId;
  version: number;
  entries: {
    id: string;
    ahead: number | null;
    behind: number | null;
    gone: boolean;
  }[];
};
export type PullPreview = {
  sourceId: string;
  reviewId: string | null;
  branch: string;
  upstream: string;
  head: string;
  target: string;
  ahead: number;
  behind: number;
  dirty: boolean;
  filtersDisabled: boolean;
};
export type RemoteInfo = {
  handle: string;
  name: string;
  url: string;
  editable: boolean;
};
export type RemoteInventory = { revision: string; entries: RemoteInfo[] };
export type PublicationDestination = {
  sourceId: string;
  revision: string;
  handle: string;
  branch: string;
  setUpstream: boolean;
};
export type RemoteChange =
  | { kind: "add"; name: string; url: string }
  | { kind: "edit"; handle: string; url: string }
  | { kind: "remove"; handle: string; confirmed: boolean };
export type RefKind = "local" | "remote" | "tag" | "stash";
export interface Reference {
  id: string;
  handle: string;
  name: string;
  displayName: string;
  kind: RefKind;
  oid: string | null;
  objectType: string;
  targetOid: string | null;
  symbolicTarget: string | null;
  current: boolean;
  checkedOut: boolean;
  lossyName: boolean;
  upstream: string | null;
}
export interface RefSnapshot {
  repoId: RepoId;
  worktreeId: string;
  version: number;
  references: Reference[];
  refsError: { kind: string; message: string } | null;
}
export interface CommitHistory {
  commits: {
    oid: string;
    parents: string[];
    author: string;
    authoredAt: number;
    committer: string;
    committedAt: number;
    message: string;
  }[];
  truncated: boolean;
  nextOid: string | null;
  viewLimit: number;
}
export interface ChangedPath {
  status: string;
  displayPath: string;
}
export interface RepoSnapshot {
  repoId: RepoId;
  worktreeId: string;
  version: number;
  branch: string;
  head: string | null;
  files: {
    handle: string;
    pathId: string;
    displayPath: string;
    index: string;
    worktree: string;
    conflicted: boolean;
  }[];
  bare: boolean;
  filtersDisabled: boolean;
  operations: string[];
  references: Reference[];
  refsError: { kind: string; message: string } | null;
}
export interface GitInstallation {
  version: string;
  executable: string;
  supported: boolean;
  minimumVersion: string;
  sha256: boolean | null;
}
export interface Operation {
  authentication: { host: string } | null;
  id: string;
  version: number;
  repoId: RepoId | null;
  worktreeId: string | null;
  progress: {
    phase: string;
    percent: number;
    completed: number;
    total: number;
  } | null;
  state: "running" | "completed" | "failed" | "cancelled";
  message: string;
  repo: RepoInfo | null;
}
export interface ActivityEntry {
  id: string;
  repoId: RepoId | null;
  worktreeId: string | null;
  kind: string;
  state: string;
  preHead: string | null;
  postHead: string | null;
  startedAt: number;
  finishedAt: number | null;
  errorKind: string | null;
}
export interface RepoChanged {
  repoId: RepoId;
  worktreeId: string;
  version: number;
  available: boolean;
}
export const isDesktop = "__TAURI_INTERNALS__" in window;
export function errorMessage(error: unknown): string {
  if (
    typeof error === "object" &&
    error !== null &&
    "message" in error &&
    typeof error.message === "string"
  )
    return error.message;
  return "The operation could not finish. Check your repository and retry.";
}
function native<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  if (!isDesktop)
    return Promise.reject(
      new Error(
        "Open GitDesk in the desktop app to access local repositories. Browser preview cannot access Git.",
      ),
    );
  return invoke<T>(command, args);
}
export interface CoAuthor {
  name: string;
  email: string;
}
export interface CommitTemplate {
  text: string;
  scope: string;
}
export interface CommitReview {
  id: string;
  amend: boolean;
  parents: string[];
  authorDate: string | null;
  branch: string;
  tree: string;
  parent: string | null;
  author: string;
  committer: string;
  message: string;
  files: string[];
}
export const api = {
  pickGitExecutable: () => native<string | null>("git_pick_executable"),
  pickRepositoryFolder: () => native<string | null>("repo_pick_folder"),
  activity: (repoId: RepoId | null) =>
    native<ActivityEntry[]>("activity_list", { repoId }),
  reviewActivity: (operationId: string) =>
    native<void>("activity_review", { operationId }),
  activityDestination: (operationId: string) =>
    native<string>("activity_destination", { operationId }),
  diagnostics: () => native<string>("diagnostics_export"),
  installation: () => native<GitInstallation>("git_capabilities"),
  session: () => native<RepoSession>("repo_session"),
  select: (repoId: RepoId | null) =>
    native<RepoSession>("repo_select", { repoId }),
  open: (path: string) => native<RepoInfo>("repo_open", { path }),
  init: (path: string, branch: string, readme: boolean, gitignore: boolean) =>
    native<RepoInfo>("repo_init", { path, branch, readme, gitignore }),
  clone: (source: string, path: string) =>
    native<Operation>("repo_clone", { source, path }),
  prepareLines: (
    repoId: RepoId,
    handle: string,
    staged: boolean,
    hunkIndex: number,
    selectedLines: number[],
  ) =>
    native<{ id: string; patch: string; rename_from?: string | null }>(
      "lines_prepare",
      {
        repoId,
        handle,
        staged,
        hunkIndex,
        selectedLines,
      },
    ),
  prepareHunk: (
    repoId: RepoId,
    handle: string,
    staged: boolean,
    hunkIndex: number,
  ) =>
    native<{ id: string; patch: string; rename_from?: string | null }>(
      "hunk_prepare",
      {
        repoId,
        handle,
        staged,
        hunkIndex,
      },
    ),
  applyHunk: (repoId: RepoId, reviewId: string) =>
    native<void>("hunk_apply", { repoId, reviewId }),
  cancelHunk: (repoId: RepoId, reviewId: string) =>
    native<void>("hunk_cancel", { repoId, reviewId }),
  deleteLocalTag: (
    repoId: RepoId,
    referenceHandle: string,
    confirmed: boolean,
  ) => native<void>("tag_delete_local", { repoId, referenceHandle, confirmed }),
  tagIdentity: (repoId: RepoId) => native<string>("tag_identity", { repoId }),
  createAnnotatedTag: (
    repoId: RepoId,
    version: number,
    name: string,
    oid: string,
    message: string,
    identity: string,
  ) =>
    native<void>("tag_create_annotated", {
      repoId,
      version,
      name,
      oid,
      message,
      identity,
    }),
  createLightweightTag: (
    repoId: RepoId,
    version: number,
    name: string,
    oid: string,
  ) => native<void>("tag_create_lightweight", { repoId, version, name, oid }),
  annotateLightweightTag: (
    repoId: RepoId,
    referenceHandle: string,
    message: string,
    identity: string,
    confirmed: boolean,
  ) =>
    native<void>("tag_annotate_lightweight", {
      repoId,
      referenceHandle,
      message,
      identity,
      confirmed,
    }),
  tagMoveTargetPreview: (
    repoId: RepoId,
    referenceHandle: string,
    commitOid: string,
  ) =>
    native<[string, string, string]>("tag_move_target_preview", {
      repoId,
      referenceHandle,
      commitOid,
    }),
  moveLightweightTag: (
    repoId: RepoId,
    referenceHandle: string,
    commitOid: string,
    confirmed: boolean,
  ) =>
    native<void>("tag_move_lightweight", {
      repoId,
      referenceHandle,
      commitOid,
      confirmed,
    }),
  tagDetails: (repoId: RepoId, referenceHandle: string) =>
    native<TagDetails>("tag_details", { repoId, referenceHandle }),
  tagTargetPreview: (repoId: RepoId, referenceHandle: string) =>
    native<{ name: string; tagOid: string; commitOid: string }>(
      "tag_target_preview",
      { repoId, referenceHandle },
    ),
  createBranchFromTag: (
    repoId: RepoId,
    referenceHandle: string,
    commitOid: string,
    name: string,
    switchBranch: boolean,
  ) =>
    native<void>("tag_branch_create", {
      repoId,
      referenceHandle,
      commitOid,
      name,
      switch: switchBranch,
    }),
  checkoutTag: (
    repoId: RepoId,
    referenceHandle: string,
    commitOid: string,
    confirmed: boolean,
  ) =>
    native<void>("tag_checkout", {
      repoId,
      referenceHandle,
      commitOid,
      confirmed,
    }),
  createBranch: (
    repoId: RepoId,
    version: number,
    name: string,
    startOid: string,
    switchBranch: boolean,
  ) =>
    native<void>("branch_create", {
      repoId,
      version,
      name,
      startOid,
      switch: switchBranch,
    }),
  deleteBranch: (repoId: RepoId, handle: string, confirmed: boolean) =>
    native<void>("branch_delete", { repoId, handle, confirmed }),
  renameBranch: (repoId: RepoId, handle: string, name: string) =>
    native<void>("branch_rename", { repoId, handle, name }),
  signInFetch: (operationId: string, username: string, password: string) =>
    native<Operation>("remote_fetch_sign_in", {
      operationId,
      username,
      password,
    }),
  cancelFetchSignIn: (operationId: string) =>
    native<void>("remote_fetch_cancel_sign_in", { operationId }),
  previewPrune: (
    repoId: RepoId,
    revision: string,
    handle: string,
    allowSystemHelpers: boolean,
  ) =>
    native<{
      reviewId: string;
      remote: string;
      candidates: { id: string; name: string; oid: string }[];
    }>("remote_prune_preview", {
      repoId,
      revision,
      handle,
      allowSystemHelpers,
    }),
  cancelPrune: (repoId: RepoId, reviewId: string) =>
    native<void>("remote_prune_cancel", { repoId, reviewId }),
  cancelPull: (repoId: RepoId, reviewId: string) =>
    native<void>("remote_pull_cancel", { repoId, reviewId }),
  applyPull: (repoId: RepoId, reviewId: string, confirmed: boolean) =>
    native<void>("remote_pull_apply", { repoId, reviewId, confirmed }),
  pushContext: (repoId: RepoId) =>
    native<{ needsPublication: boolean; branch: string; sourceId: string }>(
      "remote_push_context",
      { repoId },
    ),
  reviewPush: (
    repoId: RepoId,
    allowSystemHelpers: boolean,
    publication: PublicationDestination | null = null,
    referenceHandle: string | null = null,
  ) =>
    native<{
      reviewId: string;
      createsBranch: boolean;
      setsUpstream: boolean;
      localBranch: string;
      remote: string;
      destination: string;
      source: string;
      expectedRemote: string;
      url: string;
    }>("remote_push_review", {
      repoId,
      allowSystemHelpers,
      publication,
      referenceHandle,
    }),
  remoteDeletePreview: (
    repoId: RepoId,
    referenceHandle: string,
    allowSystemHelpers: boolean,
  ) =>
    native<{
      reviewId: string;
      remote: string;
      destination: string;
      url: string;
      oid: string;
    }>("remote_delete_preview", {
      repoId,
      referenceHandle,
      allowSystemHelpers,
    }),
  cancelRemoteDelete: (repoId: RepoId, reviewId: string) =>
    native<void>("remote_delete_cancel", { repoId, reviewId }),
  applyRemoteDelete: (repoId: RepoId, reviewId: string, confirmed: boolean) =>
    native<void>("remote_delete_apply", { repoId, reviewId, confirmed }),
  tagPushPreview: (
    repoId: RepoId,
    referenceHandle: string,
    revision: string,
    remoteHandle: string,
    allowSystemHelpers: boolean,
  ) =>
    native<{
      reviewId: string;
      remote: string;
      url: string;
      destination: string;
      oid: string;
      objectType: string;
      alreadyPublished: boolean;
    }>("tag_push_preview", {
      repoId,
      referenceHandle,
      revision,
      remoteHandle,
      allowSystemHelpers,
    }),
  cancelTagPush: (repoId: RepoId, reviewId: string) =>
    native<void>("tag_push_cancel", { repoId, reviewId }),
  applyTagPush: (repoId: RepoId, reviewId: string, confirmed: boolean) =>
    native<void>("tag_push_apply", { repoId, reviewId, confirmed }),
  remoteTags: (
    repoId: RepoId,
    revision: string,
    remoteHandle: string,
    allowSystemHelpers: boolean,
  ) =>
    native<{
      inventoryId: string;
      remote: string;
      url: string;
      entries: {
        handle: string;
        name: string;
        oid: string;
        localOid: string | null;
      }[];
    }>("remote_tags_list", {
      repoId,
      revision,
      remoteHandle,
      allowSystemHelpers,
    }),
  cancelRemoteTags: (repoId: RepoId, inventoryId: string) =>
    native<void>("remote_tags_cancel", { repoId, inventoryId }),
  remoteTagInventoryPreview: (
    repoId: RepoId,
    inventoryId: string,
    tagHandle: string,
  ) =>
    native<{
      reviewId: string;
      remote: string;
      url: string;
      destination: string;
      oid: string;
      localOid: string | null;
    }>("remote_tag_inventory_preview", { repoId, inventoryId, tagHandle }),
  remoteTagDeletePreview: (
    repoId: RepoId,
    referenceHandle: string,
    revision: string,
    remoteHandle: string,
    allowSystemHelpers: boolean,
  ) =>
    native<{
      reviewId: string;
      remote: string;
      url: string;
      destination: string;
      oid: string;
      localOid: string | null;
    }>("remote_tag_delete_preview", {
      repoId,
      referenceHandle,
      revision,
      remoteHandle,
      allowSystemHelpers,
    }),
  cancelRemoteTagDelete: (repoId: RepoId, reviewId: string) =>
    native<void>("remote_tag_delete_cancel", { repoId, reviewId }),
  applyRemoteTagDelete: (
    repoId: RepoId,
    reviewId: string,
    confirmed: boolean,
  ) => native<void>("remote_tag_delete_apply", { repoId, reviewId, confirmed }),
  cancelPush: (repoId: RepoId, reviewId: string) =>
    native<void>("remote_push_cancel", { repoId, reviewId }),
  applyPush: (repoId: RepoId, reviewId: string, confirmed: boolean) =>
    native<void>("remote_push_apply", { repoId, reviewId, confirmed }),
  pushPreview: (repoId: RepoId) =>
    native<PullPreview>("remote_push_preview", { repoId }),
  fetchForPull: (repoId: RepoId, allowSystemHelpers: boolean) =>
    native<{ operation: Operation; sourceId: string }>("remote_pull_fetch", {
      repoId,
      allowSystemHelpers,
    }),
  pullPreview: (repoId: RepoId) =>
    native<PullPreview>("remote_pull_preview", { repoId }),
  applyPrune: (repoId: RepoId, reviewId: string, confirmed: boolean) =>
    native<number>("remote_prune_apply", { repoId, reviewId, confirmed }),
  branchTracking: (repoId: RepoId, version: number) =>
    native<BranchTracking>("branch_tracking", { repoId, version }),
  fetchRemote: (
    repoId: RepoId,
    revision: string,
    handle: string,
    allowSystemHelpers: boolean,
  ) =>
    native<Operation>("remote_fetch", {
      repoId,
      revision,
      handle,
      allowSystemHelpers,
    }),
  remotes: (repoId: RepoId) =>
    native<RemoteInventory>("remotes_list", { repoId }),
  changeRemote: (repoId: RepoId, revision: string, change: RemoteChange) =>
    native<void>("remote_change", { repoId, revision, change }),
  checkoutCommit: (
    repoId: RepoId,
    version: number,
    oid: string,
    confirmed: boolean,
  ) => native<void>("commit_checkout", { repoId, version, oid, confirmed }),
  switchBranch: (repoId: RepoId, handle: string) =>
    native<void>("branch_switch", { repoId, handle }),
  setBranchUpstream: (repoId: RepoId, handle: string, remoteHandle: string) =>
    native<void>("branch_set_upstream", { repoId, handle, remoteHandle }),
  unsetBranchUpstream: (repoId: RepoId, handle: string) =>
    native<void>("branch_unset_upstream", { repoId, handle }),
  references: (repoId: RepoId) => native<RefSnapshot>("refs_list", { repoId }),
  commitTemplate: (repoId: RepoId) =>
    native<CommitTemplate | null>("commit_template", { repoId }),
  amendSource: (repoId: RepoId, expectedHead: string) =>
    native<{ oid: string; message: string }>("commit_amend_source", {
      repoId,
      expectedHead,
    }),
  prepareCommit: (
    repoId: RepoId,
    version: number,
    summary: string,
    body: string,
    coauthors: CoAuthor[] = [],
    amendHead: string | null = null,
  ) =>
    native<CommitReview>("commit_prepare", {
      repoId,
      version,
      summary,
      body,
      coauthors,
      amendHead,
    }),
  createCommit: (repoId: RepoId, reviewId: string, amendConfirmed = false) =>
    native<string>("commit_create", { repoId, reviewId, amendConfirmed }),
  cancelCommitReview: (repoId: RepoId, reviewId: string) =>
    native<void>("commit_cancel_review", { repoId, reviewId }),
  changeIndex: (repoId: RepoId, handles: string[], stage: boolean) =>
    native<void>("index_change", { repoId, handles, stage }),
  workingFileDiff: (
    repoId: RepoId,
    handle: string,
    staged: boolean,
    ignoreWhitespace = false,
  ) =>
    native<string>("working_file_diff", {
      repoId,
      handle,
      staged,
      ignoreWhitespace,
    }),
  commitFileDiff: (
    repoId: RepoId,
    target: string,
    base: string | null,
    fileIndex: number,
    ignoreWhitespace = false,
  ) =>
    native<string>("commit_file_diff", {
      repoId,
      target,
      base,
      fileIndex,
      ignoreWhitespace,
    }),
  changedPaths: (repoId: RepoId, target: string, base: string | null) =>
    native<ChangedPath[]>("commit_changed_paths", { repoId, target, base }),
  history: (repoId: RepoId, offset = 0, expectedOid: string | null = null) =>
    native<CommitHistory>("graph_page", { repoId, offset, expectedOid }),
  conflictReopenList: (repoId: RepoId) =>
    native<{ handle: string; path: string }[]>("conflict_reopen_list", {
      repoId,
    }),
  prepareConflictReopen: (repoId: RepoId, handle: string) =>
    native<{
      id: string;
      path: string;
      current: [string, string] | null;
      stages: [number, string, string][];
      recoveryRef: string | null;
    }>("conflict_reopen_prepare", { repoId, handle }),
  applyConflictReopen: (repoId: RepoId, reviewId: string, confirmed: boolean) =>
    native<void>("conflict_reopen_apply", { repoId, reviewId, confirmed }),
  cancelConflictReopen: (repoId: RepoId, reviewId: string) =>
    native<void>("conflict_reopen_cancel", { repoId, reviewId }),
  prepareResolution: (
    repoId: RepoId,
    handle: string,
    gitlinkStage: number | null = null,
  ) =>
    native<{
      id: string;
      path: string;
      text: string;
      oid: string;
      mode: string;
      kind: string;
      bytes: number;
    }>("conflict_resolution_prepare", { repoId, handle, gitlinkStage }),
  applyResolution: (repoId: RepoId, reviewId: string, confirmed: boolean) =>
    native<void>("conflict_resolution_apply", { repoId, reviewId, confirmed }),
  cancelResolution: (repoId: RepoId, reviewId: string) =>
    native<void>("conflict_resolution_cancel", { repoId, reviewId }),
  conflictStageContent: (
    repoId: RepoId,
    handle: string,
    stage: number,
    oid: string,
  ) =>
    native<[string, number | null, string | null]>("conflict_stage_content", {
      repoId,
      handle,
      stage,
      oid,
    }),
  conflictStages: (repoId: RepoId, handle: string) =>
    native<[number, string, string][]>("conflict_stage_metadata", {
      repoId,
      handle,
    }),
  snapshot: (repoId: RepoId) =>
    native<RepoSnapshot>("repo_snapshot", { repoId }),
  close: (repoId: RepoId) => native<RepoSession>("repo_close", { repoId }),
  favorite: (repoId: RepoId, favorite: boolean) =>
    native<void>("repo_favorite", { repoId, favorite }),
  trust: (repoId: RepoId, trusted: boolean) =>
    native<void>("repo_trust", { repoId, trusted }),
  operation: (operationId: string) =>
    native<Operation>("operation_status", { operationId }),
  cancel: (operationId: string) =>
    native<void>("operation_cancel", { operationId }),
};
