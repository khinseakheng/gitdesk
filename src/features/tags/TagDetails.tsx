import { useEffect, useState } from "react";
import {
  errorMessage,
  type Reference,
  type RepoInfo,
  type TagDetails,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
import { formatDate } from "../../shared/locale/format";
import { usePreferences } from "../preferences/hooks/store";
import { tagDetails } from "./details";

export function TagDetailsPanel({
  repo,
  reference,
  jump,
  selectionCurrent,
}: {
  repo: RepoInfo;
  reference: Reference;
  jump: (oid: string) => void;
  selectionCurrent: boolean;
}) {
  const [details, setDetails] = useState<TagDetails | null>(null);
  const [revision, setRevision] = useState(0);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const { data } = usePreferences();
  const locale = String(
    data.settings["appearance.dateLocale"].value ?? "system",
  );
  useEffect(() => {
    let active = true;
    setDetails(null);
    setError("");
    setNotice("");
    void tagDetails
      .get(repo.id, reference.handle, revision > 0)
      .then((value) => {
        if (active) setDetails(value);
      })
      .catch((failure) => {
        if (active) setError(errorMessage(failure));
      });
    return () => {
      active = false;
    };
  }, [repo.id, reference.handle, revision]);
  async function copy(value: string) {
    try {
      await navigator.clipboard.writeText(value);
      setNotice(t("Copied to clipboard."));
    } catch (failure) {
      setError(errorMessage(failure));
    }
  }
  return (
    <div className="tag-details-panel">
      <div className="tag-details-heading">
        <strong>{reference.displayName}</strong>
        <button
          type="button"
          disabled={!selectionCurrent}
          onClick={() => setRevision((value) => value + 1)}
        >
          {t("Refresh details")}
        </button>
      </div>
      {!selectionCurrent && (
        <p role="status" className="subtle">
          {t(
            "Showing captured tag details. Close and select the tag again to refresh.",
          )}
        </p>
      )}
      {!details && !error && <p role="status">{t("Loading tag details…")}</p>}
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}
      {details && (
        <>
          <p className="subtle">
            {details.annotation ? t("Annotated tag") : t("Lightweight tag")}
          </p>
          <dl className="tag-details-fields">
            <dt>{t("Tag object")}</dt>
            <dd>
              <code>{details.oid}</code>
              <button type="button" onClick={() => void copy(details.oid)}>
                {t("Copy tag object ID")}
              </button>
            </dd>
            <dt>{t("Resolved target")}</dt>
            <dd>
              <span>{details.targetType}</span>
              <code>{details.targetOid}</code>
              <button
                type="button"
                onClick={() => void copy(details.targetOid)}
              >
                {t("Copy target object ID")}
              </button>
            </dd>
            {details.annotation && (
              <>
                <dt>{t("Annotation tag name")}</dt>
                <dd>{details.annotation.name}</dd>
                <dt>{t("Direct target")}</dt>
                <dd>
                  <span>{details.annotation.objectType}</span>
                  <code>{details.annotation.objectOid}</code>
                </dd>
                <dt>{t("Tagger")}</dt>
                <dd>
                  {details.annotation.tagger ? (
                    <>
                      <span>{details.annotation.tagger.identity}</span>
                      {details.annotation.tagger.timestamp !== null && (
                        <span>
                          {formatDate(
                            details.annotation.tagger.timestamp,
                            locale,
                          )}
                          {` · ${t("Local time")}`}
                        </span>
                      )}
                      {details.annotation.tagger.timezone && (
                        <span>
                          {t("Recorded timezone")}: UTC
                          {details.annotation.tagger.timezone}
                        </span>
                      )}
                    </>
                  ) : (
                    t("Tagger not recorded")
                  )}
                </dd>
              </>
            )}
          </dl>
          {details.annotation ? (
            <>
              <strong>{t("Annotation")}</strong>
              {details.annotation.lossy && (
                <p className="subtle">
                  {t(
                    "Some annotation bytes are not UTF-8 and are shown with replacement characters. The tag object is unchanged.",
                  )}
                </p>
              )}
              <pre className="tag-annotation-text">
                {details.annotation.message || t("Empty annotation")}
              </pre>
              <p className="subtle">
                {details.annotation.signaturePresent
                  ? t(
                      "Signature block present; verification was not performed.",
                    )
                  : t(
                      "No recognized signature block. Signature verification was not performed.",
                    )}
              </p>
            </>
          ) : (
            <p className="subtle">
              {t("Lightweight tags do not store an annotation or tagger.")}
            </p>
          )}
          {details.targetType === "commit" && (
            <button type="button" onClick={() => jump(details.targetOid)}>
              {t("Jump to commit")}
            </button>
          )}
        </>
      )}
      {notice && <p role="status">{notice}</p>}
    </div>
  );
}
