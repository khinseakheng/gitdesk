import { useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  errorMessage,
  type Reference,
  type RepoId,
  type TagDetails,
} from "../../shared/ipc";
import { t } from "../../shared/locale/messages";
import { tagDetails } from "./details";

export function useTagHover(repo: RepoId | null, version: number) {
  const id = useId();
  const token = useRef(0);
  const leaveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [card, setCard] = useState<{
    handle: string;
    name: string;
    left: number;
    top: number;
    details: TagDetails | null;
    error: string;
  } | null>(null);
  function hide() {
    ++token.current;
    if (leaveTimer.current) clearTimeout(leaveTimer.current);
    if (timer.current) clearTimeout(timer.current);
    setCard(null);
  }
  useEffect(() => {
    ++token.current;
    setCard(null);
    if (timer.current) clearTimeout(timer.current);
    if (leaveTimer.current) clearTimeout(leaveTimer.current);
    return () => {
      ++token.current;
      if (leaveTimer.current) clearTimeout(leaveTimer.current);
      if (timer.current) clearTimeout(timer.current);
    };
  }, [repo, version]);
  function leave() {
    if (leaveTimer.current) clearTimeout(leaveTimer.current);
    leaveTimer.current = setTimeout(hide, 200);
  }
  function show(reference: Reference, element: HTMLElement) {
    if (!repo || reference.kind !== "tag") return;
    hide();
    const current = token.current;
    timer.current = setTimeout(() => {
      if (
        token.current !== current ||
        !element.isConnected ||
        document.querySelector("dialog[open]")
      )
        return;
      const rect = element.getBoundingClientRect();
      const value = {
        handle: reference.handle,
        name: reference.displayName,
        left: Math.max(8, Math.min(rect.left, window.innerWidth - 368)),
        top: Math.max(8, Math.min(rect.bottom + 8, window.innerHeight - 248)),
        details: null,
        error: "",
      };
      setCard(value);
      void tagDetails
        .get(repo, reference.handle)
        .then((details) => {
          if (token.current === current) setCard({ ...value, details });
        })
        .catch((failure) => {
          if (token.current === current)
            setCard({ ...value, error: errorMessage(failure) });
        });
    }, 300);
  }
  const tooltip =
    card &&
    createPortal(
      <div
        id={id}
        role="tooltip"
        className="tag-hover-card"
        onMouseEnter={() => {
          if (leaveTimer.current) clearTimeout(leaveTimer.current);
        }}
        onMouseLeave={hide}
        style={{ left: card.left, top: card.top }}
      >
        <strong>{card.name}</strong>
        {card.error ? (
          <span>{card.error}</span>
        ) : !card.details ? (
          <span>{t("Loading tag details…")}</span>
        ) : (
          <>
            <span className="subtle">
              {card.details.annotation
                ? t("Annotated tag")
                : t("Lightweight tag")}
            </span>
            {card.details.annotation?.tagger && (
              <span>{card.details.annotation.tagger.identity}</span>
            )}
            {card.details.annotation && (
              <pre>
                {card.details.annotation.message.slice(0, 2048) ||
                  t("Empty annotation")}
              </pre>
            )}
            <code>
              {card.details.targetType} · {card.details.targetOid.slice(0, 12)}
            </code>
            <span className="subtle">
              {t(
                "Open Tag details from the context menu for the full annotation.",
              )}
            </span>
          </>
        )}
      </div>,
      document.body,
    );
  return {
    show,
    hide,
    leave,
    tooltip,
    describedBy: (reference: Reference) =>
      card?.handle === reference.handle ? id : undefined,
  };
}
