import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { LockKeyhole, X } from "lucide-react";
import { api, errorMessage, type Operation } from "../../shared/ipc";
import { t } from "../../shared/locale/messages";

export function AuthenticationDialog({
  operation,
  repoName,
  close,
  started,
}: {
  operation: Operation;
  repoName: string;
  close: () => void;
  started: (next: Operation) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const element = dialog.current!;
    element.showModal();
    return () => {
      element.close();
      if (previous?.isConnected) previous.focus({ preventScroll: true });
    };
  }, []);
  async function cancel() {
    if (busy) return;
    setPassword("");
    try {
      await api.cancelFetchSignIn(operation.id);
      close();
    } catch (failure) {
      setError(errorMessage(failure));
    }
  }
  async function submit() {
    if (busy || !username || !password) return;
    setBusy(true);
    setError("");
    const secret = password;
    setPassword("");
    try {
      started(await api.signInFetch(operation.id, username, secret));
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  }
  return createPortal(
    <dialog
      ref={dialog}
      className="branch-dialog"
      aria-labelledby="sign-in-title"
      aria-busy={busy}
      onCancel={(event) => {
        event.preventDefault();
        void cancel();
      }}
    >
      <div className="dialog-title">
        <h2 id="sign-in-title">{t("Sign in to fetch")}</h2>
        <button
          type="button"
          aria-label={t("Close dialog")}
          disabled={busy}
          onClick={() => void cancel()}
        >
          <X size={18} />
        </button>
      </div>
      <form
        className="branch-dialog-content"
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        <p className="subtle">{repoName}</p>
        <p role="alert">{operation.message}</p>
        <p className="branch-starting-commit">
          <LockKeyhole size={16} aria-hidden="true" />
          <span>{t("HTTPS host")}</span>
          <strong>{operation.authentication?.host}</strong>
        </p>
        <label>
          {t("Username")}
          <input
            autoFocus
            autoComplete="off"
            value={username}
            onChange={(event) => setUsername(event.currentTarget.value)}
            disabled={busy}
            required
            maxLength={256}
            spellCheck={false}
          />
        </label>
        <label>
          {t("Password or personal access token")}
          <input
            type="password"
            autoComplete="off"
            value={password}
            onChange={(event) => setPassword(event.currentTarget.value)}
            disabled={busy}
            required
            maxLength={8192}
            aria-describedby="sign-in-hint"
          />
          <small className="subtle" id="sign-in-hint">
            {t("Use a personal access token if your host requires one.")}
          </small>
        </label>
        <p className="subtle">
          {t(
            "Credentials are used for this fetch attempt only and are not saved.",
          )}
        </p>
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        <div className="dialog-actions">
          <button type="button" disabled={busy} onClick={() => void cancel()}>
            {t("Cancel")}
          </button>
          <button
            type="submit"
            className="primary"
            disabled={busy || !username || !password}
          >
            {busy ? t("Signing in…") : t("Sign in and retry")}
          </button>
        </div>
      </form>
    </dialog>,
    document.body,
  );
}
