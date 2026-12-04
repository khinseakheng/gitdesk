import { activityTiming } from "./timing";
import { t, type MessageKey } from "../../shared/locale/messages";
import { formatDate, formatNumber } from "../../shared/locale/format";
import { usePreferences } from "../preferences/hooks/store";
import { useEffect, useState, useRef, useCallback } from "react";
import { createPortal } from "react-dom";
import { X, RefreshCw, Download, FolderOpen } from "lucide-react";
import {
  api,
  errorMessage,
  isDesktop,
  type ActivityEntry,
  type RepoInfo,
  type RepoId,
} from "../../shared/ipc";
const operationLabels: Record<string, MessageKey> = {
  init: "Initialize repository",
  clone: "Clone repository",
  fetch: "Fetch",
  stage: "Stage files",
  conflict_reopen: "Reopen conflict",
  unstage: "Unstage files",
  commit: "Create commit",
  amend: "Amend commit",
  branch_create: "Create branch",
  branch_switch: "Switch branch",
  branch_rename: "Rename branch",
  branch_delete: "Delete branch",
  branch_upstream: "Change upstream",
  remote_config: "Configure remote",
  remote_prune: "Prune remote references",
  fast_forward: "Fast-forward branch",
  push: "Push",
  remote_branch_delete: "Delete remote branch",
  tag_push: "Push tag",
  tag_create: "Create tag",
  tag_delete: "Delete local tag",
  remote_tag_delete: "Delete remote tag",
  tag_annotate: "Annotate tag",
  tag_move: "Move local tag",
  stage_hunk: "Stage hunk",
  unstage_hunk: "Unstage hunk",
  stage_lines: "Stage selected lines",
  unstage_lines: "Unstage selected lines",
};
const stateLabels: Record<string, MessageKey> = {
  running: "Running",
  completed: "Completed",
  failed: "Failed",
  cancelled: "Cancelled",
  needs_review: "Needs review",
  reviewed: "Reviewed",
};
export function Activity({
  close,
  repositories,
  activeRepoId,
}: {
  close: () => void;
  repositories: RepoInfo[];
  activeRepoId: RepoId | null;
}) {
  const [scope, setScope] = useState<RepoId | "">(activeRepoId ?? "");
  const requests = useRef(0);
  const mounted = useRef(true);
  const pendingActions = useRef(new Set<string>());
  const [busyActions, setBusyActions] = useState(new Set<string>());
  const revealSequence = useRef(0);
  function beginAction(key: string) {
    if (pendingActions.current.has(key)) return false;
    pendingActions.current.add(key);
    setBusyActions(new Set(pendingActions.current));
    return true;
  }
  function finishAction(key: string) {
    pendingActions.current.delete(key);
    if (mounted.current) setBusyActions(new Set(pendingActions.current));
  }
  const ref = useRef<HTMLDialogElement>(null);
  const { data } = usePreferences();
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30000);
    return () => clearInterval(timer);
  }, []);
  const [entries, setEntries] = useState<ActivityEntry[]>([]);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [destination, setDestination] = useState<{
    id: string;
    path: string;
  } | null>(null);
  const load = useCallback(async () => {
    const request = ++requests.current;
    setLoading(true);
    setDestination(null);
    try {
      const result = await api.activity(scope || null);
      if (!mounted.current || request !== requests.current) return;
      setEntries(result);
      setError("");
    } catch (e) {
      if (mounted.current && request === requests.current)
        setError(errorMessage(e));
    } finally {
      if (mounted.current && request === requests.current) setLoading(false);
    }
  }, [scope]);
  useEffect(() => {
    if (isDesktop) void load();
    else setLoading(false);
    return () => {
      ++requests.current;
    };
  }, [load]);
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const dialog = ref.current!;
    dialog.showModal();
    mounted.current = true;
    return () => {
      mounted.current = false;
      ++requests.current;
      dialog.close();
      previous?.focus();
    };
  }, []);
  async function revealDestination(id: string) {
    const key = `reveal:${id}`;
    if (!beginAction(key)) return;
    const reveal = ++revealSequence.current;
    const request = requests.current;
    try {
      const path = await api.activityDestination(id);
      if (
        mounted.current &&
        request === requests.current &&
        reveal === revealSequence.current
      )
        setDestination({ id, path });
    } catch (failure) {
      if (
        mounted.current &&
        request === requests.current &&
        reveal === revealSequence.current
      )
        setError(errorMessage(failure));
    } finally {
      finishAction(key);
    }
  }
  async function acknowledge(id: string) {
    const key = `review:${id}`;
    if (!beginAction(key)) return;
    const request = requests.current;
    try {
      await api.reviewActivity(id);
      if (mounted.current && request === requests.current) await load();
    } catch (failure) {
      if (mounted.current && request === requests.current)
        setError(errorMessage(failure));
    } finally {
      finishAction(key);
    }
  }
  async function exportActivity() {
    if (!beginAction("export")) return;
    const request = requests.current;
    try {
      const content = await api.diagnostics();
      if (!mounted.current || request !== requests.current) return;
      const url = URL.createObjectURL(
        new Blob([content], { type: "application/json" }),
      );
      const link = document.createElement("a");
      link.href = url;
      link.download = "gitdesk-diagnostics.json";
      try {
        link.click();
      } finally {
        URL.revokeObjectURL(url);
      }
    } catch (e) {
      if (mounted.current && request === requests.current)
        setError(errorMessage(e));
    } finally {
      finishAction("export");
    }
  }
  return createPortal(
    <dialog
      ref={ref}
      className="activity-dialog"
      aria-labelledby="activity-title"
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
    >
      <div className="dialog-title">
        <h2 id="activity-title">{t("Activity & recovery")}</h2>
        <button
          className="icon-button"
          onClick={close}
          aria-label={t("Close activity")}
        >
          <X size={18} />
        </button>
      </div>
      <div className="activity-content">
        <p className="dialog-description">
          {t(
            "Git operations are recorded on this device. Export excludes paths, repository contents, URLs, credentials and raw Git output.",
          )}
        </p>
        <label>
          {t("Activity scope")}
          <select
            value={scope}
            disabled={!isDesktop}
            onChange={(event) => {
              ++requests.current;
              setEntries([]);
              setDestination(null);
              setError("");
              setLoading(true);
              setScope(
                repositories.find(
                  (repo) => repo.id === event.currentTarget.value,
                )?.id ?? "",
              );
            }}
          >
            <option value="">{t("All repositories")}</option>
            {repositories.map((repo) => (
              <option key={repo.id} value={repo.id}>
                {repo.name} · {repo.path}
              </option>
            ))}
          </select>
        </label>
        <p className="subtle">
          {t(
            "Shows up to 200 recent operations in the selected scope. Diagnostic export includes all repositories with sensitive data removed.",
          )}
        </p>
        <div className="activity-actions">
          <button disabled={!isDesktop || loading} onClick={() => void load()}>
            <RefreshCw size={14} />
            {t("Refresh")}
          </button>
          <button
            disabled={!isDesktop || busyActions.has("export")}
            onClick={() => void exportActivity()}
          >
            <Download size={14} />
            {busyActions.has("export")
              ? t("Preparing export…")
              : t("Export diagnostics")}
          </button>
        </div>
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        {!isDesktop ? (
          <p className="preview-notice">
            {t(
              "Activity records require the desktop app. Browser preview has no Git operations.",
            )}
          </p>
        ) : loading ? (
          <p role="status">{t("Loading activity\u2026")}</p>
        ) : !entries.length ? (
          <p className="recent-empty">
            {t("No recorded operations in this scope.")}
          </p>
        ) : (
          entries.map((entry) => (
            <section className="activity-entry" key={entry.id}>
              <div>
                <strong>
                  {t(operationLabels[entry.kind] ?? "Git operation")}
                </strong>
                <span
                  className={`activity-state ${entry.state === "needs_review" ? "needs-review" : ""}`}
                >
                  {t(stateLabels[entry.state] ?? "Unknown state")}
                </span>
              </div>
              <time dateTime={new Date(entry.startedAt * 1000).toISOString()}>
                {formatDate(
                  entry.startedAt,
                  String(data.settings["appearance.dateLocale"].value),
                  String(data.settings["appearance.dateFormat"].value),
                  now,
                )}
              </time>
              <ActivityTiming
                entry={entry}
                now={now}
                locale={String(data.settings["appearance.dateLocale"].value)}
              />
              {entry.errorKind && (
                <details>
                  <summary>{t("Diagnostic details")}</summary>
                  <code>{entry.errorKind}</code>
                </details>
              )}
              {["needs_review", "failed", "cancelled"].includes(
                entry.state,
              ) && (
                <>
                  <p>
                    {t(
                      "This operation needs inspection before retrying. Interrupted or failed Git commands may leave files or locks behind. GitDesk will not remove or reset them automatically.",
                    )}
                  </p>
                  {entry.kind === "tag_move" && (
                    <p>
                      {t(
                        "Check the local tag’s current commit before retrying. The move may already have completed. No retry, rollback or remote tag update is performed from this view.",
                      )}
                    </p>
                  )}
                  <button
                    disabled={busyActions.has(`reveal:${entry.id}`)}
                    onClick={() => void revealDestination(entry.id)}
                  >
                    <FolderOpen size={13} />
                    {t("Review destination")}
                  </button>
                  {destination?.id === entry.id && (
                    <div className="activity-recovery">
                      <code>{destination.path}</code>
                      {entry.state === "needs_review" && (
                        <button
                          disabled={busyActions.has(`review:${entry.id}`)}
                          onClick={() => void acknowledge(entry.id)}
                        >
                          {t("I have reviewed this operation")}
                        </button>
                      )}
                    </div>
                  )}
                </>
              )}
              {entry.postHead && <code>{entry.postHead}</code>}
            </section>
          ))
        )}
      </div>
    </dialog>,
    document.body,
  );
}

function ActivityTiming({
  entry,
  now,
  locale,
}: {
  entry: ActivityEntry;
  now: number;
  locale: string;
}) {
  const timing = activityTiming(
    entry.startedAt,
    entry.finishedAt,
    entry.state,
    now,
  );
  return (
    <small className="subtle">
      {timing ? (
        <>
          {t(
            timing.kind === "recorded"
              ? "Recorded duration"
              : "Time since start",
          )}{" "}
          · {formatNumber(timing.seconds, locale)} {t("seconds")}
          {timing.kind === "recorded" && timing.seconds === 0
            ? ` (${t("under 1 second at recorded precision")})`
            : ""}
        </>
      ) : (
        t("Duration unavailable")
      )}
    </small>
  );
}
