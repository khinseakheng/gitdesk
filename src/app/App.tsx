import { TagMovePanel } from "../features/branches/TagMove";
import { TagAnnotatePanel } from "../features/branches/TagAnnotate";
import { TagDetailsPanel } from "../features/tags/TagDetails";
import { RemoteTagsPanel } from "../features/remotes/RemoteTags";
import { TagDeletePanel } from "../features/branches/TagDelete";
import { TagCreatePanel } from "../features/branches/TagCreate";
import { RemoteTagDeletePanel } from "../features/remotes/RemoteTagDelete";
import { TagPushPanel } from "../features/remotes/TagPush";
import { RemoteDeletePanel } from "../features/remotes/RemoteDelete";
import { PullSequence } from "../features/remotes/pullSequence";
import { SyncInspection } from "../features/remotes/inspection";
import { PullOptions } from "../features/remotes/PullOptions";
import { PushPreviewPanel } from "../features/remotes/PushPreview";
import { PullPreviewPanel } from "../features/remotes/PullPreview";
import { AuthenticationDialog } from "../features/remotes/AuthenticationDialog";
import { RemoteDialog } from "../features/remotes/RemoteDialog";
import { startBackgroundRefresh } from "../features/status/backgroundRefresh";
import {
  acceptSnapshot,
  refreshSnapshotAfterMutation,
} from "../features/status/snapshotRefresh";
import {
  BranchDialog,
  type BranchTarget,
} from "../features/branches/BranchDialog";
import { workingFileState } from "../features/history/viewState";
import { WorkingDirectory } from "../features/status/WorkingDirectory";
import { allRefs, type RefVisibility } from "../features/refs/visibility";
import { History as CommitHistoryView } from "../features/history/History";
import { RefSidebar } from "../features/refs/RefSidebar";
import { initialPanels } from "../shared/layout/model";
import { useLayout } from "../shared/layout/useLayout";
import { t } from "../shared/locale/messages";
import { initials, formatNumber } from "../shared/locale/format";
import { Activity } from "../features/activity/Activity";
import { createPortal } from "react-dom";
import { Preferences } from "../features/preferences/pages/Preferences";
import {
  preferences,
  usePreferences,
  usePreferencesLifecycle,
} from "../features/preferences/hooks/store";
import { useTheme } from "../shared/theme/provider/useTheme";
import { CommandPalette } from "../shared/commands/Palette";
import type { CommandId } from "../shared/commands/registry";
import {
  emptySession,
  activeRepository,
  acceptSession,
  SessionActions,
} from "../shared/session";
import { listen } from "@tauri-apps/api/event";
import { acceptOperation } from "../shared/operations";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
  type CSSProperties,
} from "react";
import {
  ArrowDown,
  ArrowUp,
  ArrowUpRight,
  Check,
  ChevronDown,
  ChevronRight,
  CircleDot,
  Folder,
  FolderGit2,
  GitBranch,
  GitFork,
  HardDrive,
  History,
  LoaderCircle,
  LockKeyhole,
  Monitor,
  Plus,
  RefreshCw,
  Search,
  Settings2,
  ShieldCheck,
  Star,
  X,
} from "lucide-react";
import {
  api,
  errorMessage,
  isDesktop,
  type Operation,
  type RepoInfo,
  type RepoSnapshot,
  type RepoChanged,
} from "../shared/ipc";
type Mode = "open" | "clone" | "init";
function persist(key: string, value: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    /* Layout remains usable without persistence. */
  }
}
function Modal({
  title,
  children,
  close,
}: {
  title: string;
  children: ReactNode;
  close: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);
  return createPortal(
    <dialog
      ref={ref}
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      aria-labelledby="dialog-title"
    >
      <div className="dialog-title">
        <h2 id="dialog-title">{title}</h2>
        <button
          className="icon-button"
          onClick={close}
          aria-label={t("Close dialog")}
        >
          <X size={18} />
        </button>
      </div>
      {children}
    </dialog>,
    document.body,
  );
}
function Resize({
  side,
  change,
  value,
}: {
  side: "left" | "right";
  change: (v: number) => void;
  value: number;
}) {
  return (
    <div
      role="separator"
      aria-label={`Resize ${side} panel`}
      aria-orientation="vertical"
      aria-valuenow={value}
      aria-valuemin={side === "left" ? 190 : 260}
      aria-valuemax={side === "left" ? 340 : 460}
      tabIndex={0}
      className={`resize resize-${side}`}
      onKeyDown={(e) => {
        if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
          e.preventDefault();
          change(
            value +
              (e.key === "ArrowRight" ? 10 : -10) * (side === "left" ? 1 : -1),
          );
        }
      }}
      onPointerDown={(e) => {
        const start = e.clientX;
        e.currentTarget.setPointerCapture(e.pointerId);
        const target = e.currentTarget;
        const scale =
          target.getBoundingClientRect().width / target.offsetWidth || 1;
        const move = (event: PointerEvent) =>
          change(
            Math.round(
              value +
                ((event.clientX - start) / scale) * (side === "left" ? 1 : -1),
            ),
          );
        const up = () => {
          target.removeEventListener("pointermove", move);
          target.removeEventListener("pointerup", up);
          target.removeEventListener("pointercancel", up);
        };
        target.addEventListener("pointermove", move);
        target.addEventListener("pointerup", up);
        target.addEventListener("pointercancel", up);
      }}
    />
  );
}
export function App() {
  const [refVisibility, setRefVisibility] = useState<
    Record<string, RefVisibility>
  >({});
  function updateRefVisibility(
    repoId: string,
    update: (current: RefVisibility) => RefVisibility,
  ) {
    setRefVisibility((current) => ({
      ...current,
      [repoId]: update(current[repoId] ?? allRefs),
    }));
  }
  const [workingDiff, setWorkingDiff] = useState<{
    repoId: string;
    handle: string;
    pathId: string;
    staged: boolean;
    untracked: boolean;
    path: string;
    source: HTMLButtonElement;
  } | null>(null);
  const [workingInspectorOpen, setWorkingInspectorOpen] = useState(false);
  const [workingDirectoryRequest, setWorkingDirectoryRequest] = useState(0);
  const [remoteMode, setRemoteMode] = useState<"add" | "manage" | "fetch">(
    "manage",
  );
  const [authenticationOperation, setAuthenticationOperation] =
    useState<Operation | null>(null);
  const [pullApplying, setPullApplying] = useState(false);
  const [pushInspecting, setPushInspecting] = useState(false);
  const [remoteDelete, setRemoteDelete] = useState<{
    repo: RepoInfo;
    handle: string;
  } | null>(null);
  const [tagPush, setTagPush] = useState<{
    repo: RepoInfo;
    handle: string;
  } | null>(null);
  const [remoteTagsRepo, setRemoteTagsRepo] = useState<RepoInfo | null>(null);
  const [remoteTagDelete, setRemoteTagDelete] = useState<{
    repo: RepoInfo;
    handle: string;
  } | null>(null);
  const [tagCreate, setTagCreate] = useState<{
    repo: RepoInfo;
    version: number;
    oid: string;
  } | null>(null);
  const [tagInspection, setTagInspection] = useState<{
    repo: RepoInfo;
    reference: RepoSnapshot["references"][number];
  } | null>(null);
  const [tagAnnotation, setTagAnnotation] = useState<{
    move?: boolean;
    repo: RepoInfo;
    reference: RepoSnapshot["references"][number];
  } | null>(null);
  const [tagAnnotating, setTagAnnotating] = useState(false);
  const [tagDelete, setTagDelete] = useState<{
    repo: RepoInfo;
    reference: RepoSnapshot["references"][number];
  } | null>(null);
  const [tagDeleting, setTagDeleting] = useState(false);
  const [tagCreating, setTagCreating] = useState(false);
  const [remoteTagApplying, setRemoteTagApplying] = useState(false);
  const [tagApplying, setTagApplying] = useState(false);
  const [deleteApplying, setDeleteApplying] = useState(false);
  const [pushApplying, setPushApplying] = useState(false);
  const [pushPublicationBranch, setPushPublicationBranch] = useState<
    { branch: string; sourceId: string } | undefined
  >(undefined);
  const [selectedPushHandle, setSelectedPushHandle] = useState<string | null>(
    null,
  );
  const [pushRepo, setPushRepo] = useState<RepoInfo | null>(null);
  const [pullInspecting, setPullInspecting] = useState(false);
  const pendingPull = useRef(new PullSequence<RepoInfo>()).current;
  const [pullSource, setPullSource] = useState("");
  const [pullRepo, setPullRepo] = useState<RepoInfo | null>(null);
  const [remoteRepo, setRemoteRepo] = useState<RepoInfo | null>(null);
  const [branchDialog, setBranchDialog] = useState<{
    repo: RepoInfo;
    target: BranchTarget;
  } | null>(null);
  const [hasSelectedCommit, setHasSelectedCommit] = useState(false);
  const [commitInspector, setCommitInspector] = useState<HTMLDivElement | null>(
    null,
  );
  const [refJump, setRefJump] = useState<{
    repoId: string;
    oid: string;
  } | null>(null);
  const [session, setSession] = useState(emptySession);
  const repos = session.repositories;
  const selected = activeRepository(session);
  const [sessionLoading, setSessionLoading] = useState(isDesktop);
  const sessionActions = useRef(new SessionActions());
  const [snapshot, setSnapshot] = useState<RepoSnapshot | null>(null);
  const activeWorkingDiff =
    workingDiff &&
    snapshot &&
    workingDiff.repoId === selected?.id &&
    snapshot.repoId === selected?.id
      ? { ...workingDiff, ...workingFileState(workingDiff, snapshot) }
      : null;
  function closeWorkingDiff() {
    setWorkingDiff(null);
    if (activeWorkingDiff) {
      const button = activeWorkingDiff.source;
      requestAnimationFrame(() => {
        if (button.isConnected) button.focus({ preventScroll: true });
      });
    }
  }

  const [mode, setMode] = useState<Mode | null>(null);
  const [settings, setSettings] = useState(false);
  const [activity, setActivity] = useState(false);
  const snapshotRequests = useRef(new Set<string>());
  const [trust, setTrust] = useState(false);
  usePreferencesLifecycle();
  useTheme();
  const preferenceState = usePreferences();
  const runtimeSignature = JSON.stringify(
    [
      "git.executable",
      "network.mode",
      "network.proxy",
      "network.bypass",
      "network.caFile",
    ].map(
      (key) =>
        preferenceState.data.settings[
          key as keyof typeof preferenceState.data.settings
        ].value,
    ),
  );
  const [commandPalette, setCommandPalette] = useState(false);
  const [widths, setWidths] = useState(initialPanels);
  const layout = useLayout(widths, setWidths);
  const showSidebar =
    preferenceState.data.settings["appearance.sidebar"].value === "show";
  const count = (value: number) =>
    formatNumber(
      value,
      String(preferenceState.data.settings["appearance.dateLocale"].value),
    );
  const [filter, setFilter] = useState("");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [operation, setOperation] = useState<Operation | null>(null);
  const [gitVersion, setGitVersion] = useState("");
  const [gitReady, setGitReady] = useState(!isDesktop);
  const finishedOperation = useRef<string | null>(null);
  const request = useRef(0);
  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  const syncInspection = useRef(new SyncInspection()).current;
  syncInspection.select(session.version);
  pendingPull.select(session.version);
  useEffect(() => {
    setPullInspecting(false);
    setPushInspecting(false);
    setNotice("");
  }, [session.version]);
  useEffect(() => persist("gitdesk.layout", widths), [widths]);
  const reload = useCallback(async () => {
    if (!isDesktop) return;
    try {
      const result = await api.session();
      setSession((current) => acceptSession(current, result));
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setSessionLoading(false);
    }
  }, []);
  const refresh = useCallback(async (repo: RepoInfo, foreground = false) => {
    if (snapshotRequests.current.has(repo.id)) return;
    snapshotRequests.current.add(repo.id);
    const generation = ++request.current;
    if (foreground) setLoading(true);
    try {
      const result = await api.snapshot(repo.id);
      if (generation === request.current && selectedRef.current?.id === repo.id)
        setSnapshot((old) =>
          acceptSnapshot(old, result, selectedRef.current?.id ?? null),
        );
    } catch (e) {
      if (generation === request.current && selectedRef.current?.id === repo.id)
        setError(errorMessage(e));
    } finally {
      snapshotRequests.current.delete(repo.id);
      if (generation === request.current) setLoading(false);
    }
  }, []);
  function openTagBranch(
    repo: RepoInfo,
    reference: RepoSnapshot["references"][number],
    kind: "create-from-tag" | "detach-tag",
  ) {
    if (
      running ||
      pushApplying ||
      pullApplying ||
      remoteTagApplying ||
      deleteApplying ||
      tagApplying ||
      tagAnnotating ||
      tagCreating ||
      tagDeleting
    )
      return;
    setBranchDialog({ repo, target: { kind, reference } });
  }
  function reviewTagAnnotation(
    repo: RepoInfo,
    reference: RepoSnapshot["references"][number],
    move = false,
  ) {
    if (
      running ||
      pushApplying ||
      pullApplying ||
      remoteTagApplying ||
      deleteApplying ||
      tagApplying ||
      tagCreating ||
      tagDeleting ||
      tagAnnotating ||
      pullInspecting ||
      pushInspecting
    )
      return;
    setTagAnnotation({ repo, reference, move });
  }
  function reviewLocalTagDelete(
    repo: RepoInfo,
    reference: RepoSnapshot["references"][number],
  ) {
    if (
      running ||
      pushApplying ||
      pullApplying ||
      deleteApplying ||
      remoteTagApplying ||
      tagApplying ||
      tagAnnotating ||
      tagCreating ||
      tagDeleting
    )
      return;
    setTagDelete({ repo, reference });
  }
  function createTagAtCommit(
    repo: RepoInfo,
    source: RepoSnapshot,
    oid: string,
  ) {
    if (
      running ||
      pushApplying ||
      pullApplying ||
      deleteApplying ||
      remoteTagApplying ||
      tagApplying ||
      tagAnnotating ||
      tagCreating ||
      tagDeleting ||
      source.repoId !== repo.id
    )
      return;
    setTagCreate({ repo, version: source.version, oid });
  }
  function reviewTagPush(repo: RepoInfo, reference: { handle: string }) {
    if (
      running ||
      remoteTagApplying ||
      tagApplying ||
      tagAnnotating ||
      tagCreating ||
      tagDeleting ||
      pushApplying ||
      pullApplying ||
      deleteApplying ||
      pullInspecting ||
      pushInspecting
    )
      return;
    setTagPush({ repo, handle: reference.handle });
  }
  function reviewRemoteTagDelete(
    repo: RepoInfo,
    reference: { handle: string },
  ) {
    if (
      running ||
      remoteTagApplying ||
      tagApplying ||
      tagAnnotating ||
      tagCreating ||
      tagDeleting ||
      pushApplying ||
      pullApplying ||
      deleteApplying ||
      pullInspecting ||
      pushInspecting
    )
      return;
    setRemoteTagDelete({ repo, handle: reference.handle });
  }
  function reviewRemoteDelete(repo: RepoInfo, reference: { handle: string }) {
    if (
      running ||
      pushApplying ||
      pullApplying ||
      deleteApplying ||
      remoteTagApplying ||
      tagApplying ||
      tagAnnotating ||
      tagCreating ||
      tagDeleting ||
      pullInspecting ||
      pushInspecting
    )
      return;
    setRemoteDelete({ repo, handle: reference.handle });
  }
  function reviewBranchPush(repo: RepoInfo, reference: { handle: string }) {
    if (
      running ||
      pushApplying ||
      pullApplying ||
      deleteApplying ||
      remoteTagApplying ||
      tagApplying ||
      tagAnnotating ||
      tagCreating ||
      tagDeleting ||
      pullInspecting ||
      pushInspecting
    )
      return;
    setSelectedPushHandle(reference.handle);
    setPushPublicationBranch(undefined);
    setPushRepo(repo);
  }
  async function startPush(repo: RepoInfo) {
    setSelectedPushHandle(null);
    const token = syncInspection.begin();
    if (token === null) return;
    setPushInspecting(true);
    setError("");
    setNotice(t("Checking outgoing commits…"));
    try {
      const context = await api.pushContext(repo.id);
      if (!syncInspection.current(token) || selectedRef.current?.id !== repo.id)
        return;
      setPushPublicationBranch(
        context.needsPublication
          ? { branch: context.branch, sourceId: context.sourceId }
          : undefined,
      );
      if (context.needsPublication) {
        setNotice("");
        setPushRepo(repo);
        return;
      }
      const preview = await api.pushPreview(repo.id);
      if (!syncInspection.current(token) || selectedRef.current?.id !== repo.id)
        return;
      if (preview.ahead > 0 && preview.behind === 0) {
        setNotice("");
        setPushRepo(repo);
      } else {
        setNotice(
          preview.behind > 0
            ? t(
                "Upstream changes are missing locally. Fetch and reconcile before pushing.",
              )
            : t("Nothing to push compared with the last fetched upstream."),
        );
      }
    } catch (failure) {
      if (syncInspection.current(token)) {
        setNotice("");
        setError(errorMessage(failure));
      }
    } finally {
      if (syncInspection.finish(token)) setPushInspecting(false);
    }
  }
  async function startPull(repo: RepoInfo) {
    const token = syncInspection.begin();
    if (token === null) return;
    setPullInspecting(true);
    setError("");
    setNotice(t("Fetching upstream before Pull…"));
    try {
      const result = await api.fetchForPull(repo.id, false);
      if (
        syncInspection.current(token) &&
        selectedRef.current?.id === repo.id
      ) {
        pendingPull.begin(result.operation.id, result.sourceId, repo);
      }
      setOperation((current) =>
        current?.state === "running" && current.id !== result.operation.id
          ? current
          : result.operation,
      );
    } catch (failure) {
      if (syncInspection.current(token)) {
        setNotice("");
        setError(errorMessage(failure));
      }
    } finally {
      if (syncInspection.finish(token)) setPullInspecting(false);
    }
  }
  async function reviewFetchedPull(repo: RepoInfo, expectedSourceId: string) {
    const token = syncInspection.begin();
    if (token === null) return;
    setPullInspecting(true);
    setError("");
    setNotice(t("Checking fetched upstream…"));
    try {
      const preview = await api.pullPreview(repo.id);
      if (preview.reviewId) await api.cancelPull(repo.id, preview.reviewId);
      if (!syncInspection.current(token) || selectedRef.current?.id !== repo.id)
        return;
      if (preview.sourceId !== expectedSourceId) {
        setNotice(
          t(
            "Branch or remote changed during fetch. Pull stopped; start again to review the new context.",
          ),
        );
        return;
      }
      if (preview.reviewId) {
        setNotice("");
        setPullSource(expectedSourceId);
        setPullRepo(repo);
      } else {
        setNotice(
          preview.ahead && preview.behind
            ? t(
                "Branches have diverged. Fast-forward only cannot update this branch.",
              )
            : preview.behind
              ? t(
                  "Local changes or content filters prevent this update. Review your working directory first.",
                )
              : preview.ahead
                ? t("Fetch completed. Your branch is ahead; nothing to pull.")
                : t("Fetch completed. Already up to date."),
        );
      }
    } catch (failure) {
      if (syncInspection.current(token)) {
        setNotice("");
        setError(errorMessage(failure));
      }
    } finally {
      if (syncInspection.finish(token)) setPullInspecting(false);
    }
  }
  const refreshAfterMutation = useCallback(async (repo: RepoInfo) => {
    await refreshSnapshotAfterMutation(
      () => api.snapshot(repo.id),
      () => selectedRef.current?.id ?? null,
      setSnapshot,
    );
  }, []);
  useEffect(() => {
    void reload();
    if (isDesktop)
      void api
        .installation()
        .then((installation) => {
          setGitVersion(installation.version);
          setGitReady(installation.supported);
          if (!installation.supported)
            setError(
              `GitDesk requires Git ${installation.minimumVersion} or newer. Update system Git, then restart GitDesk.`,
            );
        })
        .catch((e) => setError(errorMessage(e)));
  }, [reload, runtimeSignature]);
  useEffect(() => {
    if (!isDesktop) return;
    let live = true;
    const stops: (() => void)[] = [];
    void listen<RepoChanged>("repo_changed", ({ payload }) => {
      if (!live) return;
      if (!payload.available) {
        void reload();
        return;
      }
      const current = selectedRef.current;
      if (current?.id === payload.repoId) void refresh(current);
    })
      .then((stop) => {
        if (live) stops.push(stop);
        else stop();
      })
      .catch((e) => setError(errorMessage(e)));
    void listen<string>("monitor_warning", ({ payload }) => {
      if (live) setError(payload);
    })
      .then((stop) => {
        if (live) stops.push(stop);
        else stop();
      })
      .catch((e) => setError(errorMessage(e)));
    return () => {
      live = false;
      stops.forEach((stop) => stop());
    };
  }, [reload, refresh]);
  useEffect(() => {
    request.current++;
    setSnapshot(null);
    setError("");
    if (!selected || selected.missing) {
      setLoading(false);
      return;
    }
    void refresh(selected, true);
    const stop = startBackgroundRefresh(
      () => void refresh(selected),
      window,
      document,
    );
    return () => {
      stop();
      request.current++;
    };
  }, [selected, refresh]);
  useEffect(() => {
    const listener = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || e.altKey) return;
      if (e.key === "o") {
        e.preventDefault();
        setMode("open");
      } else if (e.key === "p") {
        e.preventDefault();
        setCommandPalette(true);
      } else if (e.key === ",") {
        e.preventDefault();
        setSettings(true);
      }
    };
    window.addEventListener("keydown", listener);
    let live = true;
    let stop: (() => void) | undefined;
    if (isDesktop)
      void listen("open_preferences", () => setSettings(true))
        .then((unlisten) => {
          if (live) stop = unlisten;
          else unlisten();
        })
        .catch((e) => setError(errorMessage(e)));
    return () => {
      live = false;
      window.removeEventListener("keydown", listener);
      stop?.();
    };
  }, []);
  function executeCommand(id: CommandId) {
    setCommandPalette(false);
    if (id === "preferences.open") setSettings(true);
    else if (id === "repository.open") setMode("open");
    else {
      const mode =
        preferences.getSnapshot().data.settings["appearance.mode"].value;
      const next =
        mode === "dark" ? "light" : mode === "light" ? "system" : "dark";
      void preferences
        .change([{ key: "appearance.mode", value: next }])
        .catch((e) => setError(errorMessage(e)));
    }
  }
  const operationId = operation?.id;
  const operationState = operation?.state;
  useEffect(() => {
    if (!isDesktop || !operationId || operationState !== "running") return;
    let live = true;
    let polling = false;
    const unlisteners: (() => void)[] = [];
    const accept = (incoming: Operation) => {
      if (live) setOperation((current) => acceptOperation(current, incoming));
    };
    for (const event of ["operation_progress", "operation_completed"]) {
      void listen<Operation>(event, ({ payload }) => accept(payload))
        .then((unlisten) => {
          if (live) unlisteners.push(unlisten);
          else unlisten();
        })
        .catch((e) => {
          if (live) setError(errorMessage(e));
        });
    }
    const poll = async () => {
      if (polling) return;
      polling = true;
      try {
        accept(await api.operation(operationId));
      } catch (e) {
        if (live) setError(errorMessage(e));
      } finally {
        polling = false;
      }
    };
    void poll();
    const timer = setInterval(() => void poll(), 500);
    return () => {
      live = false;
      clearInterval(timer);
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [operationId, operationState]);
  const choose = useCallback((repo: RepoInfo | null) => {
    setNotice("");
    if (!isDesktop) return;
    void sessionActions.current
      .run(async () => {
        if (repo?.missing) {
          setError(
            `Repository path is unavailable: ${repo.path}. Restore the folder or open its new location.`,
          );
          return;
        }
        const opened = repo && !repo.opened ? await api.open(repo.path) : repo;
        const result = await api.select(opened?.id ?? null);
        setSession((current) => acceptSession(current, result));
      })
      .catch((e) => setError(errorMessage(e)));
  }, []);
  useEffect(() => {
    if (
      !operation ||
      operation.state === "running" ||
      finishedOperation.current === operation.id
    )
      return;
    finishedOperation.current = operation.id;
    if (operation.repoId && !operation.repo) {
      const repo = repos.find((item) => item.id === operation.repoId);
      if (repo)
        void refreshAfterMutation(repo).catch((failure) =>
          setError(errorMessage(failure)),
        );
    }
    const continuation = pendingPull.forOperation(operation.id);
    if (continuation && !operation.authentication)
      pendingPull.clear(operation.id);
    if (operation.state === "completed" && continuation) {
      if (selectedRef.current?.id === continuation.repo.id)
        void reviewFetchedPull(continuation.repo, continuation.sourceId);
      return;
    }
    if (operation.state === "completed") {
      if (operation.repo) choose(operation.repo);
      setNotice(operation.message);
      void reload();
    } else if (operation.authentication) {
      setError("");
      setAuthenticationOperation(operation);
    } else setError(operation.message);
  }, [operation, reload, choose, repos, refreshAfterMutation]);
  async function favorite(repo: RepoInfo) {
    try {
      await api.favorite(repo.id, !repo.favorite);
      await reload();
    } catch (e) {
      setError(errorMessage(e));
    }
  }
  async function closeRepo(repo: RepoInfo) {
    try {
      await sessionActions.current.run(async () => {
        const result = await api.close(repo.id);
        setSession((current) => acceptSession(current, result));
      });
    } catch (e) {
      setError(errorMessage(e));
    }
  }
  const visible = repos.filter((r) =>
    `${r.name} ${r.path}`.toLowerCase().includes(filter.toLowerCase()),
  );
  const running = operation?.state === "running";
  const features = [
    {
      icon: Folder,
      title: "Open a repository",
      text: "Pick up where you left off.",
      action: "open" as const,
      shortcut: "⌘ / Ctrl O",
    },
    {
      icon: GitFork,
      title: "Clone a repository",
      text: "Bring a remote project home.",
      action: "clone" as const,
      shortcut: "HTTPS · SSH · Local",
    },
    {
      icon: Plus,
      title: "Start something new",
      text: "A clean history for your next idea.",
      action: "init" as const,
      shortcut: "git init",
    },
  ];
  return (
    <div className="app">
      <header className="tabbar">
        <button
          className="brand"
          onClick={() => choose(null)}
          aria-label={t("GitDesk home")}
        >
          <GitFork size={22} />
          <span>{t("GitDesk")}</span>
        </button>
        <div className="tab-list" role="tablist" aria-label={t("Repositories")}>
          <button
            role="tab"
            aria-selected={!selected}
            onClick={() => choose(null)}
            className={!selected ? "tab active" : "tab"}
          >
            <FolderGit2 size={14} />
            {t(" Repositories")}
          </button>
          {repos
            .filter((repo) => repo.opened)
            .map((repo) => (
              <div className="repo-tab" key={repo.id}>
                <button
                  role="tab"
                  aria-selected={selected?.id === repo.id}
                  className={selected?.id === repo.id ? "tab active" : "tab"}
                  onClick={() => choose(repo)}
                >
                  {repo.name}
                </button>
                <button
                  className="close-tab"
                  aria-label={`Close ${repo.name}`}
                  onClick={() => void closeRepo(repo)}
                >
                  <X size={12} />
                </button>
              </div>
            ))}
          <button
            className="icon-button"
            aria-label={t("Open repository")}
            onClick={() => setMode("open")}
          >
            <Plus size={16} />
          </button>
        </div>
        <button
          className="icon-button"
          aria-label={t("Activity and recovery")}
          title={t("Activity and recovery")}
          onClick={() => setActivity(true)}
        >
          <History size={16} />
        </button>
        <span className="local-pill">
          <span />
          {t(" LOCAL FIRST")}
        </span>
        <button
          className="icon-button"
          aria-label={t("Preferences")}
          onClick={() => setSettings(true)}
        >
          <Settings2 size={16} />
        </button>
      </header>
      <nav className="toolbar" aria-label={t("Repository actions")}>
        <div className="toolbar-location">
          <FolderGit2 size={17} />
          <span>{selected?.name ?? t("Your repositories")}</span>
          <ChevronDown size={13} />
        </div>
        <div className="tool-group">
          {[
            [History, "Undo"],
            [History, "Redo"],
            [ArrowDown, "Fetch"],
            [ArrowDown, "Pull"],
            [ArrowUp, "Push"],
            [GitBranch, "Branch"],
          ].map(([Icon, name]) => {
            const Glyph = Icon as typeof History;
            if (name === "Fetch")
              return (
                <button
                  key="Fetch"
                  disabled={
                    !selected ||
                    selected.missing ||
                    !selected.trusted ||
                    running
                  }
                  onClick={() => {
                    if (selected) {
                      setRemoteMode("fetch");
                      setRemoteRepo(selected);
                    }
                  }}
                >
                  <ArrowDown size={16} />
                  <span>{t("Fetch")}</span>
                </button>
              );
            if (name === "Pull")
              return (
                <div className="sync-toolbar-group" key="Pull">
                  <button
                    disabled={
                      !selected ||
                      selected.missing ||
                      !selected.trusted ||
                      running ||
                      pullInspecting ||
                      pushInspecting
                    }
                    onClick={() => selected && void startPull(selected)}
                  >
                    <ArrowDown size={16} />
                    <span>{t("Pull")}</span>
                  </button>
                  {selected &&
                    !selected.missing &&
                    selected.trusted &&
                    !running &&
                    !pullInspecting &&
                    !pushInspecting && (
                      <PullOptions pull={() => void startPull(selected)} />
                    )}
                </div>
              );
            if (name === "Push")
              return (
                <button
                  key="Push"
                  disabled={
                    !selected ||
                    selected.missing ||
                    !selected.trusted ||
                    running ||
                    pushInspecting ||
                    pullInspecting
                  }
                  onClick={() => selected && void startPush(selected)}
                >
                  <ArrowUp size={16} />
                  <span>{t("Push")}</span>
                </button>
              );
            if (name === "Branch")
              return (
                <button
                  key="Branch"
                  disabled={
                    !selected ||
                    selected.missing ||
                    snapshot?.repoId !== selected.id ||
                    !snapshot.head ||
                    snapshot.bare
                  }
                  onClick={() => {
                    if (selected && snapshot?.head)
                      setBranchDialog({
                        repo: selected,
                        target: { kind: "create", oid: snapshot.head },
                      });
                  }}
                >
                  <GitBranch size={16} />
                  <span>{t("Branch")}</span>
                </button>
              );
            return (
              <button
                key={String(name)}
                disabled
                title={`${String(name)} is not implemented yet`}
              >
                <Glyph size={16} />
                <span>{String(name)}</span>
              </button>
            );
          })}
        </div>
        <div className="toolbar-end">
          <button className="quiet-button" onClick={() => setMode("open")}>
            <Folder size={15} />
            {t(" Open repository")}
          </button>
        </div>
      </nav>
      <div className="notices">
        {layout.error && (
          <div className="banner error" role="alert">
            {layout.error}
          </div>
        )}
        {t(" ")}
        {error && (
          <div className="banner error" role="alert">
            <span>{error}</span>
            <button
              aria-label={t("Dismiss error")}
              onClick={() => setError("")}
            >
              <X size={15} />
            </button>
          </div>
        )}
        {notice && (
          <div className="banner success" role="status">
            <Check size={15} />
            <span>{notice}</span>
            <button
              aria-label={t("Dismiss notification")}
              onClick={() => setNotice("")}
            >
              <X size={15} />
            </button>
          </div>
        )}
      </div>
      <div
        className="workspace"
        style={
          {
            "--sidebar-width": `${showSidebar ? widths.left : 0}px`,
            gridTemplateColumns: `${showSidebar ? widths.left : 0}px ${showSidebar ? 5 : 0}px minmax(0,1fr) 5px ${widths.right}px`,
          } as CSSProperties
        }
      >
        <aside className="sidebar">
          <div className="sidebar-title">
            {t("WORKSPACE ")}
            <span>{t("PERSONAL")}</span>
          </div>
          <label className="search">
            <Search size={14} />
            <input
              aria-label={t("Filter repositories")}
              placeholder={t("Find a repository\u2026")}
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            />
            <kbd>{t("\u2315")}</kbd>
          </label>
          <button
            className={!selected ? "sidebar-nav selected" : "sidebar-nav"}
            onClick={() => choose(null)}
          >
            <FolderGit2 size={16} />
            {t(" Repositories ")}
            <span>{repos.length}</span>
          </button>
          <div className="section-label">
            <ChevronDown size={12} />
            {t(" FAVORITES ")}
            <Star size={12} />
          </div>
          {visible.filter((r) => r.favorite).length ? (
            visible
              .filter((r) => r.favorite)
              .map((r) => (
                <button
                  className="repo-link"
                  key={r.id}
                  onClick={() => choose(r)}
                >
                  <GitBranch size={14} />
                  {r.name}
                </button>
              ))
          ) : (
            <p className="sidebar-empty">
              {t("Star a repository to keep it close.")}
            </p>
          )}
          <div className="section-label">
            <ChevronDown size={12} />
            {t(" RECENT REPOSITORIES")}
            {t(" ")}
            <button
              className="icon-button"
              onClick={() => setMode("open")}
              aria-label={t("Add repository")}
            >
              <Plus size={12} />
            </button>
          </div>
          {visible.length ? (
            visible.map((r) => (
              <button
                className="repo-link"
                key={r.id}
                onClick={() => choose(r)}
              >
                <Folder size={14} />
                <span>{r.name}</span>
                {r.missing && <span className="missing">{t("Missing")}</span>}
              </button>
            ))
          ) : (
            <p className="sidebar-empty">
              {filter
                ? t("No repositories match.")
                : t("Your next project starts here.")}
            </p>
          )}
          {selected && (
            <RefSidebar
              moveTag={(reference) =>
                reviewTagAnnotation(selected, reference, true)
              }
              annotateTag={(reference) =>
                reviewTagAnnotation(selected, reference)
              }
              inspectTag={(reference) =>
                setTagInspection({ repo: selected, reference })
              }
              createBranchFromTag={(reference) =>
                openTagBranch(selected, reference, "create-from-tag")
              }
              checkoutTag={(reference) =>
                openTagBranch(selected, reference, "detach-tag")
              }
              deleteLocalTag={(reference) =>
                reviewLocalTagDelete(selected, reference)
              }
              createTagAtHead={() => {
                if (snapshot?.head)
                  createTagAtCommit(selected, snapshot, snapshot.head);
              }}
              browseRemoteTags={() => {
                if (
                  !running &&
                  !pushApplying &&
                  !pullApplying &&
                  !remoteTagApplying &&
                  !deleteApplying &&
                  !tagApplying &&
                  !tagAnnotating &&
                  !tagCreating &&
                  !tagDeleting
                )
                  setRemoteTagsRepo(selected);
              }}
              deleteRemoteTag={(reference) =>
                reviewRemoteTagDelete(selected, reference)
              }
              pushTag={(reference) => reviewTagPush(selected, reference)}
              deleteRemoteBranch={(reference) =>
                reviewRemoteDelete(selected, reference)
              }
              pushBranch={(reference) => reviewBranchPush(selected, reference)}
              manageRemotes={() => {
                setRemoteMode("manage");
                setRemoteRepo(selected);
              }}
              addRemote={() => {
                setRemoteMode("add");
                setRemoteRepo(selected);
              }}
              key={selected.id}
              snapshot={snapshot?.repoId === selected.id ? snapshot : null}
              loading={loading}
              missing={selected.missing}
              retry={() => void refresh(selected)}
              deleteBranch={(reference) =>
                setBranchDialog({
                  repo: selected,
                  target: { kind: "delete", reference },
                })
              }
              renameBranch={(reference) =>
                setBranchDialog({
                  repo: selected,
                  target: { kind: "rename", reference },
                })
              }
              manageUpstream={(reference) =>
                setBranchDialog({
                  repo: selected,
                  target: { kind: "upstream", reference },
                })
              }
              switchBranch={(reference) =>
                setBranchDialog({
                  repo: selected,
                  target: { kind: "switch", reference },
                })
              }
              visibility={refVisibility[selected.id] ?? allRefs}
              toggleHidden={(id) =>
                updateRefVisibility(selected.id, (current) => {
                  const hidden = new Set(current.hidden);
                  if (hidden.has(id)) hidden.delete(id);
                  else hidden.add(id);
                  return {
                    ...current,
                    hidden,
                    solo: current.solo === id ? null : current.solo,
                  };
                })
              }
              toggleSolo={(id) =>
                updateRefVisibility(selected.id, (current) => ({
                  ...current,
                  solo: current.solo === id ? null : id,
                }))
              }
              jumpToCommit={(oid) => {
                setWorkingDiff(null);
                setRefJump({ repoId: selected.id, oid });
              }}
            />
          )}
          <div className="sidebar-bottom">
            <ShieldCheck size={16} />
            <div>
              {t("On your machine.")}
              <small>{t("No account required.")}</small>
            </div>
          </div>
        </aside>
        <Resize
          side="left"
          value={widths.left}
          change={(left) =>
            setWidths((w) => ({
              ...w,
              left: Math.max(190, Math.min(340, left)),
            }))
          }
        />
        <main
          className={selected ? "main-panel repository-panel" : "main-panel"}
        >
          {!selected ? (
            <>
              <div className="main-heading">
                <span>
                  <span className="tiny-dot" />
                  {t(" REPOSITORY MANAGER")}
                </span>
                <span className="subtle">
                  {t("A little clarity for your code.")}
                </span>
              </div>
              <section className="welcome">
                <div className="welcome-mark">
                  <GitFork size={32} strokeWidth={1.5} />
                </div>
                <div className="eyebrow">{t("YOUR CODE. IN PERSPECTIVE.")}</div>
                <h1>
                  {t("A good place to")}
                  <br />
                  {t("make your next move.")}
                </h1>
                <p>
                  {t("Every branch has a story. Open a project")}
                  <br className="wide-break" />
                  {t(" and see where yours goes next.")}
                </p>
                <div className="action-cards">
                  {features.map(
                    ({ icon: Icon, title, text, action, shortcut }) => (
                      <button
                        className="action-card"
                        key={action}
                        onClick={() => setMode(action)}
                      >
                        <span className={`card-icon ${action}`}>
                          <Icon size={21} strokeWidth={1.6} />
                        </span>
                        <span className="card-copy">
                          <strong>{title}</strong>
                          <span>{text}</span>
                          <small>{shortcut}</small>
                        </span>
                        <ArrowUpRight size={17} className="card-arrow" />
                      </button>
                    ),
                  )}
                </div>
                <div className="privacy-line">
                  <LockKeyhole size={12} />
                  {t(" Local repositories stay local. Always your call.")}
                </div>
              </section>
              <section className="recent-section">
                <div className="recent-heading">
                  <h2>{t("Recently opened")}</h2>
                  <button
                    className="quiet-button"
                    disabled={sessionLoading || !isDesktop}
                    onClick={() => void reload()}
                  >
                    <RefreshCw size={12} />
                    {t(" Refresh saved repositories")}
                  </button>
                  <span>
                    {count(repos.length)}
                    {t(" repositories")}
                  </span>
                </div>
                {sessionLoading ? (
                  <div className="recent-empty" role="status">
                    <LoaderCircle className="spin" size={16} />
                    {t("Restoring saved repositories\u2026")}
                  </div>
                ) : visible.length ? (
                  visible.map((repo) => (
                    <div className="recent-row" key={repo.id}>
                      <button
                        className="recent-open"
                        onClick={() => choose(repo)}
                      >
                        <span className="repo-avatar" aria-hidden="true">
                          {preferenceState.data.settings["appearance.avatar"]
                            .value === "initials" ? (
                            initials(repo.name)
                          ) : (
                            <FolderGit2 size={18} />
                          )}
                        </span>
                        <span>
                          <strong>{repo.name}</strong>
                          <small>{repo.path}</small>
                        </span>
                      </button>
                      {repo.missing ? (
                        <span className="missing">{t("Path unavailable")}</span>
                      ) : (
                        <span className="repo-state">
                          {repo.opened ? t("Open") : t("Closed")}
                        </span>
                      )}
                      <button
                        className={`icon-button ${repo.favorite ? "starred" : ""}`}
                        aria-label={`${repo.favorite ? "Unstar" : "Star"} ${repo.name}`}
                        onClick={() => void favorite(repo)}
                      >
                        <Star
                          size={16}
                          fill={repo.favorite ? "currentColor" : "none"}
                        />
                      </button>
                    </div>
                  ))
                ) : (
                  <div className="recent-empty">
                    <History size={19} />
                    <div>
                      <strong>
                        {filter
                          ? t("No matching repositories")
                          : t("Your workspace is a clean slate")}
                      </strong>
                      <p>
                        {filter
                          ? t("Try a different name or path.")
                          : t("Repositories you open will appear here.")}
                      </p>
                    </div>
                    <span>
                      {t("Ready when you are ")}
                      <ArrowUpRight size={14} />
                    </span>
                  </div>
                )}
              </section>
            </>
          ) : (
            <>
              <div className="main-heading">
                <span>
                  <GitBranch size={14} /> {snapshot?.branch ?? selected.name}
                </span>
                <button
                  className="quiet-button narrow-working-toggle"
                  type="button"
                  aria-pressed={workingInspectorOpen}
                  onClick={() => setWorkingInspectorOpen((open) => !open)}
                >
                  {t("Working directory")}
                </button>
                <button
                  className="quiet-button"
                  disabled={loading}
                  onClick={() => {
                    if (selected.missing) void reload();
                    else void refresh(selected);
                  }}
                >
                  <RefreshCw size={13} className={loading ? "spin" : ""} />
                  {t(" ")}
                  {t("Refresh")}
                </button>
              </div>
              {!selected.trusted && (
                <div className="trust-notice">
                  <ShieldCheck size={18} />
                  <span>
                    {t("Read-only inspection. Repository code is not trusted.")}
                  </span>
                  <button
                    disabled={selected.missing}
                    onClick={() => setTrust(true)}
                  >
                    {t("Review trust")}
                  </button>
                </div>
              )}
              {snapshot?.repoId === selected.id &&
                snapshot.operations.length > 0 && (
                  <div className="trust-notice" role="status">
                    <strong>{t("Git operation in progress")}</strong>
                    <p>
                      {snapshot.operations
                        .map((operation) =>
                          t(
                            (
                              {
                                merge: "Merge",
                                cherry_pick: "Cherry-pick",
                                revert: "Revert",
                                rebase: "Rebase",
                                rebase_or_am: "Rebase or patch application",
                                am: "Patch application",
                                sequencer: "Commit sequence",
                                unknown: "Unrecognized operation state",
                              } as const
                            )[operation as "merge"] ??
                              "Unrecognized operation state",
                          ),
                        )
                        .join(" · ")}
                    </p>
                    <p>
                      {t(
                        "Review conflicts and finish or abort the operation with trusted Git before starting another history operation.",
                      )}
                    </p>
                  </div>
                )}
              {snapshot?.filtersDisabled && (
                <div className="trust-notice">
                  {t(
                    "Safe inspection: repository filters are disabled. Working directory status may differ from terminal Git.",
                  )}
                </div>
              )}
              <section className="repo-workspace" aria-label={selected.name}>
                <div className="repo-context" title={selected.path}>
                  <h1>{selected.name}</h1>
                  <span className="repo-path">{selected.path}</span>
                </div>
                {selected.missing ? (
                  <div className="recent-empty" role="status">
                    <p>
                      {t(
                        "This repository path is unavailable. Restore the folder or open its new location; your saved tab and favorite are retained.",
                      )}
                    </p>
                    <button onClick={() => setMode("open")}>
                      {t("Open location")}
                    </button>
                  </div>
                ) : loading && !snapshot ? (
                  <div className="loading" role="status">
                    <LoaderCircle className="spin" size={18} />
                    {t(" Reading Git status\u2026")}
                  </div>
                ) : snapshot ? (
                  snapshot.repoId === selected.id && (
                    <CommitHistoryView
                      moveTag={(reference) =>
                        reviewTagAnnotation(selected, reference, true)
                      }
                      annotateTag={(reference) =>
                        reviewTagAnnotation(selected, reference)
                      }
                      inspectTag={(reference) =>
                        setTagInspection({ repo: selected, reference })
                      }
                      createBranchFromTag={(reference) =>
                        openTagBranch(selected, reference, "create-from-tag")
                      }
                      checkoutTag={(reference) =>
                        openTagBranch(selected, reference, "detach-tag")
                      }
                      deleteLocalTag={(reference) =>
                        reviewLocalTagDelete(selected, reference)
                      }
                      createTagAt={(oid) =>
                        createTagAtCommit(selected, snapshot, oid)
                      }
                      deleteRemoteTag={(reference) =>
                        reviewRemoteTagDelete(selected, reference)
                      }
                      pushTag={(reference) =>
                        reviewTagPush(selected, reference)
                      }
                      deleteRemoteBranch={(reference) =>
                        reviewRemoteDelete(selected, reference)
                      }
                      pushBranch={(reference) =>
                        reviewBranchPush(selected, reference)
                      }
                      deleteBranch={(reference) =>
                        setBranchDialog({
                          repo: selected,
                          target: { kind: "delete", reference },
                        })
                      }
                      switchBranch={(reference) =>
                        setBranchDialog({
                          repo: selected,
                          target: { kind: "switch", reference },
                        })
                      }
                      renameBranch={(reference) =>
                        setBranchDialog({
                          repo: selected,
                          target: { kind: "rename", reference },
                        })
                      }
                      manageUpstream={(reference) =>
                        setBranchDialog({
                          repo: selected,
                          target: { kind: "upstream", reference },
                        })
                      }
                      key={selected.id}
                      snapshot={snapshot}
                      inspectorContainer={commitInspector}
                      checkoutCommit={(oid) =>
                        setBranchDialog({
                          repo: selected,
                          target: { kind: "detach", oid },
                        })
                      }
                      createBranchAt={(oid) =>
                        setBranchDialog({
                          repo: selected,
                          target: { kind: "create", oid },
                        })
                      }
                      workingDirectoryRequest={workingDirectoryRequest}
                      canChangeWorkingIndex={
                        selected.trusted &&
                        !snapshot.filtersDisabled &&
                        activeWorkingDiff !== null &&
                        snapshot.files.some(
                          (file) =>
                            file.pathId === activeWorkingDiff?.pathId &&
                            !file.conflicted &&
                            !["C", "T"].includes(file.index) &&
                            (activeWorkingDiff.staged
                              ? ["M", "A", "D", "R"].includes(file.index)
                              : ["M", "A", "D", "?"].includes(file.worktree)),
                        )
                      }
                      workingPatchChanged={async () => {
                        await refreshAfterMutation(selected);
                      }}
                      onCommitSelectionChange={setHasSelectedCommit}
                      showWorkingDirectory={() => setWorkingInspectorOpen(true)}
                      workingPatch={activeWorkingDiff}
                      closeWorkingPatch={closeWorkingDiff}
                      refJump={refJump?.repoId === selected.id ? refJump : null}
                      refVisibility={refVisibility[selected.id] ?? allRefs}
                      resetRefVisibility={() =>
                        updateRefVisibility(selected.id, () => allRefs)
                      }
                      clearRefJump={() => setRefJump(null)}
                    />
                  )
                ) : (
                  <div className="recent-empty">
                    <p>{t("Repository status unavailable.")}</p>
                    <button onClick={() => void refresh(selected)}>
                      {t("Retry")}
                    </button>
                  </div>
                )}
              </section>
            </>
          )}
        </main>
        <Resize
          side="right"
          value={widths.right}
          change={(right) =>
            setWidths((w) => ({
              ...w,
              right: Math.max(260, Math.min(460, right)),
            }))
          }
        />
        <aside
          className="inspector"
          data-working-open={workingInspectorOpen}
          data-inspector-mode={hasSelectedCommit ? "commit" : "working"}
        >
          <div
            ref={setCommitInspector}
            className="commit-inspector-slot"
            style={{ display: hasSelectedCommit ? "block" : "none" }}
          />
          <div
            className="workspace-inspector"
            style={{ display: hasSelectedCommit ? "none" : "flex" }}
          >
            <div className="inspector-heading">
              {selected ? t("WORKING DIRECTORY") : t("AT A GLANCE")}
              <CircleDot size={14} />
            </div>
            {selected ? (
              <WorkingDirectory
                reportError={setError}
                key={`working:${selected.id}`}
                repo={selected}
                snapshot={snapshot?.repoId === selected.id ? snapshot : null}
                active={activeWorkingDiff}
                changed={async () => {
                  await refreshAfterMutation(selected);
                }}
                openDiff={(file, staged, source) =>
                  setWorkingDiff({
                    repoId: selected.id,
                    handle: file.handle,
                    pathId: file.pathId,
                    path: file.displayPath,
                    untracked: file.index === "?",
                    staged,
                    source,
                  })
                }
              />
            ) : (
              <>
                <div className="inspector-illustration" aria-hidden="true">
                  <svg
                    width="180"
                    height="134"
                    viewBox="0 0 180 134"
                    fill="none"
                  >
                    <path
                      d="M49 18v92M49 78C49 52 119 69 119 40V18M119 40v70"
                      stroke="var(--line)"
                      strokeWidth="2"
                    />
                    <path
                      d="M49 78C49 52 119 69 119 40V18"
                      stroke="var(--accent)"
                      strokeWidth="2"
                    />
                    <circle
                      cx="49"
                      cy="28"
                      r="6"
                      fill="var(--panel)"
                      stroke="var(--muted)"
                      strokeWidth="2"
                    />
                    <circle
                      cx="49"
                      cy="78"
                      r="6"
                      fill="var(--panel)"
                      stroke="var(--accent)"
                      strokeWidth="2"
                    />
                    <circle
                      cx="49"
                      cy="110"
                      r="6"
                      fill="var(--panel)"
                      stroke="var(--muted)"
                      strokeWidth="2"
                    />
                    <circle cx="119" cy="40" r="6" fill="var(--accent)" />
                    <rect
                      x="99"
                      y="96"
                      width="52"
                      height="23"
                      rx="5"
                      fill="var(--surface)"
                      stroke="var(--line)"
                    />
                    <text
                      x="125"
                      y="111"
                      textAnchor="middle"
                      fill="var(--muted)"
                      fontSize="10"
                      fontFamily="monospace"
                    >
                      {t("main")}
                    </text>
                  </svg>
                </div>
                <div className="inspector-copy">
                  <h2>{t("See the bigger picture.")}</h2>
                  <p>
                    {t(
                      "Open a repository to inspect its branch and working directory.",
                    )}
                  </p>
                </div>
                <div className="detail-line">
                  <HardDrive size={15} />
                  <span>{t("Storage")}</span>
                  <strong>{t("On device")}</strong>
                </div>
                <div className="detail-line">
                  <ShieldCheck size={15} />
                  <span>{t("Privacy")}</span>
                  <strong>{t("Local first")}</strong>
                </div>
                <div className="detail-line">
                  <GitBranch size={15} />
                  <span>{t("Git engine")}</span>
                  <strong>{t("Native CLI")}</strong>
                </div>
                <div className="tip">
                  <div>
                    <span className="tiny-dot" />
                    {t(" A SMALL SHORTCUT")}
                  </div>
                  <p>
                    {t("Jump into a repository with")}
                    <br />
                    <kbd>{t("Ctrl / \u2318")}</kbd> <kbd>{t("O")}</kbd>
                  </p>
                </div>
                <div className="build-note">
                  <span>{t("FOUNDATION PREVIEW")}</span>
                  <p>
                    {t("Real Git underneath.")}
                    <br />
                    {t("More of the picture, one milestone at a time.")}
                  </p>
                </div>
              </>
            )}
          </div>
        </aside>
      </div>
      <footer className="statusbar">
        <div>
          <span className="tiny-dot" />
          {isDesktop
            ? gitVersion || t("Checking Git\u2026")
            : t("Desktop preview")}
          <span className="status-divider" />
          {running ? (
            <>
              <LoaderCircle size={12} className="spin" />
              <span role="status">{operation.message}</span>
              {operation.progress && (
                <progress
                  aria-label={operation.progress.phase}
                  max={100}
                  value={operation.progress.percent}
                />
              )}
              {t(" ")}
              <button
                onClick={() => {
                  pendingPull.clear(operation.id);
                  void api
                    .cancel(operation.id)
                    .catch((e) => setError(errorMessage(e)));
                }}
              >
                {t("Cancel")}
              </button>
            </>
          ) : (
            "No background operations"
          )}
        </div>
        <div>
          <LockKeyhole size={11} />
          {isDesktop
            ? t("Local connection")
            : t("Native Git requires desktop app")}
          <span className="status-divider" />
          {t("v0.1.0")}
        </div>
      </footer>
      {mode && (
        <RepoDialog
          mode={mode}
          nativeReady={gitReady}
          busy={busy}
          setBusy={setBusy}
          close={() => {
            if (!busy) setMode(null);
          }}
          done={(repo) => {
            choose(repo);
            setMode(null);
            void reload();
          }}
          cloned={(result) => {
            setOperation(result);
            setMode(null);
          }}
        />
      )}
      {activity && (
        <Activity
          repositories={repos}
          activeRepoId={selected?.id ?? null}
          close={() => setActivity(false)}
        />
      )}
      {settings && (
        <Preferences
          close={() => setSettings(false)}
          resetLayout={() => setWidths({ left: 230, right: 310 })}
        />
      )}
      {commandPalette && (
        <CommandPalette
          close={() => setCommandPalette(false)}
          execute={executeCommand}
        />
      )}
      {authenticationOperation && (
        <AuthenticationDialog
          operation={authenticationOperation}
          repoName={
            repos.find((repo) => repo.id === authenticationOperation.repoId)
              ?.name ?? t("Repository")
          }
          close={() => {
            if (authenticationOperation)
              pendingPull.clear(authenticationOperation.id);
            setAuthenticationOperation(null);
          }}
          started={(next) => {
            if (authenticationOperation)
              pendingPull.retry(authenticationOperation.id, next.id);
            setAuthenticationOperation(null);
            setError("");
            setNotice("");
            setOperation(next);
          }}
        />
      )}
      {tagInspection && (
        <Modal title={t("Tag details")} close={() => setTagInspection(null)}>
          <TagDetailsPanel
            key={`${tagInspection.repo.id}:${tagInspection.reference.handle}`}
            repo={tagInspection.repo}
            reference={tagInspection.reference}
            selectionCurrent={
              snapshot?.repoId === tagInspection.repo.id &&
              snapshot.references.some(
                (reference) =>
                  reference.handle === tagInspection.reference.handle,
              )
            }
            jump={(oid) => {
              setRefJump({ repoId: tagInspection.repo.id, oid });
              setTagInspection(null);
            }}
          />
        </Modal>
      )}
      {tagAnnotation && (
        <Modal
          title={tagAnnotation.move ? t("Move local tag") : t("Annotate tag")}
          close={() => {
            if (!tagAnnotating) setTagAnnotation(null);
          }}
        >
          <TagMutationPanel
            key={`${tagAnnotation.repo.id}:${tagAnnotation.reference.handle}`}
            move={tagAnnotation.move}
            repo={tagAnnotation.repo}
            reference={tagAnnotation.reference}
            applying={setTagAnnotating}
            reportError={setError}
            changed={() => refreshAfterMutation(tagAnnotation.repo)}
            completed={() => {
              const name = tagAnnotation.repo.name;
              setTagAnnotation(null);
              setNotice(
                `${name}: ${t(tagAnnotation.move ? "Tag moved locally." : "Tag annotated locally.")}`,
              );
            }}
            close={() => {
              if (!tagAnnotating) setTagAnnotation(null);
            }}
          />
        </Modal>
      )}
      {tagDelete && (
        <Modal
          title={t("Delete local tag")}
          close={() => {
            if (!tagDeleting) setTagDelete(null);
          }}
        >
          <TagDeletePanel
            key={`${tagDelete.repo.id}:${tagDelete.reference.handle}`}
            repo={tagDelete.repo}
            reference={tagDelete.reference}
            applying={setTagDeleting}
            reportError={setError}
            changed={() => refreshAfterMutation(tagDelete.repo)}
            completed={() => {
              const name = tagDelete.repo.name;
              setTagDelete(null);
              setNotice(`${name}: ${t("Local tag deleted.")}`);
            }}
            close={() => {
              if (!tagDeleting) setTagDelete(null);
            }}
          />
        </Modal>
      )}
      {tagCreate && (
        <Modal
          title={t("Create tag")}
          close={() => {
            if (!tagCreating) setTagCreate(null);
          }}
        >
          <TagCreatePanel
            key={`${tagCreate.repo.id}:${tagCreate.version}:${tagCreate.oid}`}
            repo={tagCreate.repo}
            version={tagCreate.version}
            oid={tagCreate.oid}
            applying={setTagCreating}
            reportError={setError}
            changed={() => refreshAfterMutation(tagCreate.repo)}
            completed={() => {
              const name = tagCreate.repo.name;
              setTagCreate(null);
              setNotice(`${name}: ${t("Tag created locally.")}`);
            }}
            close={() => {
              if (!tagCreating) setTagCreate(null);
            }}
          />
        </Modal>
      )}
      {tagPush && (
        <Modal
          title={t("Push tag")}
          close={() => {
            if (!tagApplying) setTagPush(null);
          }}
        >
          <TagPushPanel
            key={`${tagPush.repo.id}:${tagPush.handle}`}
            repo={tagPush.repo}
            referenceHandle={tagPush.handle}
            applying={setTagApplying}
            reportError={setError}
            changed={() => refreshAfterMutation(tagPush.repo)}
            completed={() => {
              const name = tagPush.repo.name;
              setTagPush(null);
              setNotice(`${name}: ${t("Tag published.")}`);
            }}
          />
        </Modal>
      )}
      {remoteTagsRepo && (
        <Modal
          title={t("Browse remote tags")}
          close={() => {
            if (!remoteTagApplying) setRemoteTagsRepo(null);
          }}
        >
          <RemoteTagsPanel
            key={remoteTagsRepo.id}
            repo={remoteTagsRepo}
            applying={setRemoteTagApplying}
            reportError={setError}
            changed={() => refreshAfterMutation(remoteTagsRepo)}
            completed={() =>
              setNotice(
                `${remoteTagsRepo.name}: ${t("Remote tag deleted. Local data kept.")}`,
              )
            }
          />
        </Modal>
      )}
      {remoteTagDelete && (
        <Modal
          title={t("Delete remote tag")}
          close={() => {
            if (!remoteTagApplying) setRemoteTagDelete(null);
          }}
        >
          <RemoteTagDeletePanel
            key={`${remoteTagDelete.repo.id}:${remoteTagDelete.handle}`}
            repo={remoteTagDelete.repo}
            referenceHandle={remoteTagDelete.handle}
            applying={setRemoteTagApplying}
            reportError={setError}
            changed={() => refreshAfterMutation(remoteTagDelete.repo)}
            completed={() => {
              const name = remoteTagDelete.repo.name;
              setRemoteTagDelete(null);
              setNotice(`${name}: ${t("Remote tag deleted. Local tag kept.")}`);
            }}
          />
        </Modal>
      )}
      {remoteDelete && (
        <Modal
          title={t("Delete remote branch")}
          close={() => {
            if (!deleteApplying) setRemoteDelete(null);
          }}
        >
          <RemoteDeletePanel
            repo={remoteDelete.repo}
            referenceHandle={remoteDelete.handle}
            applying={setDeleteApplying}
            reportError={setError}
            changed={() => refreshAfterMutation(remoteDelete.repo)}
            completed={() => {
              const name = remoteDelete.repo.name;
              setRemoteDelete(null);
              setNotice(`${name}: ${t("Remote branch deleted.")}`);
            }}
          />
        </Modal>
      )}
      {pushRepo && (
        <Modal
          title={t("Push")}
          close={() => {
            if (!pushApplying) setPushRepo(null);
          }}
        >
          <PushPreviewPanel
            repo={pushRepo}
            publicationBranch={pushPublicationBranch}
            referenceHandle={selectedPushHandle}
            applying={setPushApplying}
            reportError={setError}
            changed={() => refreshAfterMutation(pushRepo)}
            completed={() => {
              const name = pushRepo.name;
              setPushRepo(null);
              setNotice(
                `${name}: ${t("Push completed. Tracking reference updated.")}`,
              );
            }}
          />
        </Modal>
      )}
      {pullRepo && (
        <Modal
          title={t("Pull · fast-forward only")}
          close={() => {
            if (!pullApplying) setPullRepo(null);
          }}
        >
          <PullPreviewPanel
            repo={pullRepo}
            expectedSourceId={pullSource}
            applying={setPullApplying}
            reportError={setError}
            changed={() => refreshAfterMutation(pullRepo)}
            completed={() => {
              const name = pullRepo.name;
              setPullRepo(null);
              setNotice(`${name}: ${t("Fast-forward completed.")}`);
            }}
          />
        </Modal>
      )}
      {remoteRepo && (
        <RemoteDialog
          repo={remoteRepo}
          initialMode={remoteMode}
          started={(operation) => {
            setError("");
            setNotice("");
            setOperation(operation);
          }}
          close={() => setRemoteRepo(null)}
          changed={() => refreshAfterMutation(remoteRepo)}
        />
      )}
      {branchDialog && (
        <BranchDialog
          key={`${branchDialog.repo.id}:${branchDialog.target.kind}:${"reference" in branchDialog.target ? branchDialog.target.reference.handle : branchDialog.target.oid}`}
          repo={branchDialog.repo}
          target={branchDialog.target}
          snapshot={snapshot?.repoId === branchDialog.repo.id ? snapshot : null}
          close={() => setBranchDialog(null)}
          changed={async (switched) => {
            if (switched) {
              setWorkingDiff(null);
              setWorkingDirectoryRequest((value) => value + 1);
              setWorkingInspectorOpen(true);
            }
            await refreshAfterMutation(branchDialog.repo);
          }}
        />
      )}
      {trust && selected && (
        <Modal title={t("Repository trust")} close={() => setTrust(false)}>
          <div className="settings-content">
            <ShieldCheck size={30} />
            <p>
              <strong>{selected.path}</strong>
            </p>
            <p>
              {t(
                "Trust enables index staging, unstaging and reviewed local commits. Hooks and repository code remain disabled. Repositories with configured content filters must be staged using trusted system Git. Only trust code you recognize.",
              )}
            </p>
            <div className="dialog-actions">
              <button onClick={() => setTrust(false)}>
                {t("Keep read-only")}
              </button>
              <button
                className="primary-button"
                onClick={() => {
                  void api
                    .trust(selected.id, true)
                    .then(() => {
                      setTrust(false);
                      void reload();
                    })
                    .catch((e) => setError(errorMessage(e)));
                }}
              >
                {t("Trust repository")}
              </button>
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}
function RepoDialog({
  mode,
  nativeReady,
  busy,
  setBusy,
  close,
  done,
  cloned,
}: {
  mode: Mode;
  nativeReady: boolean;
  busy: boolean;
  setBusy: (busy: boolean) => void;
  close: () => void;
  done: (repo: RepoInfo) => void;
  cloned: (operation: Operation) => void;
}) {
  const [path, setPath] = useState("");
  const [source, setSource] = useState("");
  const preferenceState = usePreferences();
  const [branch, setBranch] = useState(() =>
    String(preferenceState.data.settings["git.defaultInitBranch"].value),
  );
  const [readme, setReadme] = useState(true);
  const [ignore, setIgnore] = useState(true);
  const [error, setError] = useState("");
  async function browse() {
    if (!isDesktop || busy) return;
    setBusy(true);
    setError("");
    try {
      const selected = await api.pickRepositoryFolder();
      if (selected !== null) setPath(selected);
    } catch (error) {
      setError(errorMessage(error));
    } finally {
      setBusy(false);
    }
  }
  async function submit(e: React.SubmitEvent<HTMLFormElement>) {
    e.preventDefault();
    if (!nativeReady) return;
    setBusy(true);
    setError("");
    try {
      if (mode === "clone") cloned(await api.clone(source, path));
      else
        done(
          mode === "open"
            ? await api.open(path)
            : await api.init(path, branch, readme, ignore),
        );
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal
      title={
        mode === "open"
          ? t("Open a repository")
          : mode === "clone"
            ? t("Clone a repository")
            : t("Initialize a repository")
      }
      close={close}
    >
      <form onSubmit={(e) => void submit(e)}>
        <p className="dialog-description">
          {mode === "open"
            ? t(
                "Enter a local path. Nested folders resolve to the repository root.",
              )
            : t(
                "Choose a new folder inside an existing parent directory. Existing destinations are never changed.",
              )}
        </p>
        {!isDesktop && (
          <div className="preview-notice">
            <Monitor size={17} />
            {t(
              " Browser preview \u00B7 native actions require the desktop app.",
            )}
          </div>
        )}
        {!nativeReady && (
          <div className="preview-notice" role="status">
            {t(
              "Repository actions are disabled while Git compatibility is unavailable. Git 2.31 or newer is required.",
            )}
          </div>
        )}
        {mode === "clone" && (
          <label className="field">
            {t("Repository URL or local source")}
            <input
              required
              autoFocus
              placeholder={t("https://host/owner/project.git")}
              value={source}
              onChange={(e) => setSource(e.target.value)}
              disabled={busy}
            />
            <small>
              {t(
                "HTTPS, SSH, or an absolute local path. No embedded passwords.",
              )}
            </small>
          </label>
        )}
        <div className="field">
          <label htmlFor="repository-path">
            {mode === "open" ? t("Repository path") : t("Destination path")}
          </label>
          <div className="repository-path-row">
            <input
              id="repository-path"
              required
              autoFocus={mode !== "clone"}
              placeholder={
                mode === "open"
                  ? t("/home/you/projects/my-project")
                  : t("/home/you/projects/new-project")
              }
              value={path}
              onChange={(e) => setPath(e.target.value)}
              disabled={busy}
            />
            {mode === "open" && (
              <button
                type="button"
                onClick={() => void browse()}
                disabled={!isDesktop || busy}
                aria-describedby={!isDesktop ? "browse-help" : undefined}
              >
                <Folder size={15} aria-hidden="true" />
                {t("Browse…")}
              </button>
            )}
          </div>
          {mode === "open" && !isDesktop && (
            <small id="browse-help">
              {t("Folder browsing requires the desktop app.")}
            </small>
          )}
        </div>
        {mode === "init" && (
          <>
            <label className="field">
              {t("Initial branch")}
              <input
                required
                value={branch}
                onChange={(e) => setBranch(e.target.value)}
                disabled={busy}
              />
            </label>
            <label className="checkbox">
              <input
                type="checkbox"
                checked={readme}
                onChange={(e) => setReadme(e.target.checked)}
                disabled={busy}
              />
              {t(" ")}
              {t("Create README.md")}
            </label>
            <label className="checkbox">
              <input
                type="checkbox"
                checked={ignore}
                onChange={(e) => setIgnore(e.target.checked)}
                disabled={busy}
              />
              {t(" ")}
              {t("Create a basic .gitignore")}
            </label>
            <p className="form-help">
              {t("Files remain untracked. No initial commit is created.")}
            </p>
          </>
        )}
        {mode === "clone" && (
          <div className="preview-notice">
            {t(
              "Safe clone preview: downloads objects without checking out files. Checkout after trust is not implemented yet. Cancelled clones may leave an incomplete destination.",
            )}
          </div>
        )}
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        <div className="dialog-actions">
          <button type="button" disabled={busy} onClick={close}>
            {t("Cancel")}
          </button>
          <button
            className="primary-button"
            disabled={
              !nativeReady ||
              busy ||
              !path.trim() ||
              (mode === "clone" && !source.trim())
            }
          >
            {busy ? (
              <LoaderCircle size={15} className="spin" />
            ) : mode === "open" ? (
              <Folder size={15} />
            ) : (
              <Plus size={15} />
            )}
            {mode === "open"
              ? t("Open repository")
              : mode === "clone"
                ? t("Clone objects")
                : t("Create repository")}
            <ChevronRight size={14} />
          </button>
        </div>
      </form>
    </Modal>
  );
}

function TagMutationPanel(
  props: React.ComponentProps<typeof TagAnnotatePanel> & { move?: boolean },
) {
  return props.move ? (
    <TagMovePanel {...props} />
  ) : (
    <TagAnnotatePanel {...props} />
  );
}
