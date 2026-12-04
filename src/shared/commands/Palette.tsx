import { t, translateLabel } from "../locale/messages";
import { createPortal } from "react-dom";
import { useEffect, useRef, useState } from "react";
import { Search, X, ChevronRight } from "lucide-react";
import { findCommands, type CommandId } from "./registry";
export function CommandPalette({
  execute,
  close,
}: {
  execute: (id: CommandId) => void;
  close: () => void;
}) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const ref = useRef<HTMLDialogElement>(null);
  const results = findCommands(query);
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const element = ref.current!;
    element.showModal();
    return () => {
      element.close();
      previous?.focus();
    };
  }, []);
  return createPortal(
    <dialog
      ref={ref}
      className="command-palette"
      aria-label={t("Command palette")}
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
    >
      <div className="command-search">
        <Search size={18} />
        <input
          autoFocus
          aria-label={t("Search commands")}
          placeholder={t("What would you like to do?")}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setIndex(0);
          }}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault();
              setIndex(
                (index + results.length + (e.key === "ArrowDown" ? 1 : -1)) %
                  Math.max(1, results.length),
              );
            }
            if (e.key === "Enter" && results[index]) {
              e.preventDefault();
              execute(results[index].id);
            }
          }}
        />
        <button
          className="icon-button"
          aria-label={t("Close command palette")}
          onClick={close}
        >
          <X size={16} />
        </button>
      </div>
      <div className="command-results">
        {results.map((command, i) => (
          <button
            key={command.id}
            className={i === index ? "highlighted" : ""}
            onClick={() => execute(command.id)}
          >
            <span>
              <strong>{translateLabel(command.label)}</strong>
              <small>{translateLabel(command.description)}</small>
            </span>
            <ChevronRight size={14} />
          </button>
        ))}
        {!results.length && (
          <p>
            {t(
              "No commands match. Try \u201Cpreferences\u201D or \u201Ctheme\u201D.",
            )}
          </p>
        )}
      </div>
    </dialog>,
    document.body,
  );
}
