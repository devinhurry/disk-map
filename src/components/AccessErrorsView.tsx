import { useCallback, useMemo, useState } from "react";
import { useI18n } from "../i18n";
import type { AccessError } from "../types";
import { formatCount } from "../utils/format";

interface AccessErrorsViewProps {
  errors: AccessError[];
  onOpenFda: () => void;
  onRefreshFull: () => void;
}

export function AccessErrorsView({
  errors,
  onOpenFda,
  onRefreshFull,
}: AccessErrorsViewProps) {
  const { locale, messages } = useI18n();
  const [query, setQuery] = useState("");

  const localizeReason = useCallback(
    (reason: string): string => {
      switch (reason) {
        case "permission_denied":
          return messages.errors.reasons.permission_denied;
        case "not_found":
          return messages.errors.reasons.not_found;
        case "not_a_directory":
          return messages.errors.reasons.not_a_directory;
        case "symlink_loop":
          return messages.errors.reasons.symlink_loop;
        case "io_error":
          return messages.errors.reasons.io_error;
        default:
          return reason;
      }
    },
    [messages],
  );

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return errors;
    return errors.filter(
      (e) =>
        e.path.toLowerCase().includes(q) ||
        e.reason.toLowerCase().includes(q) ||
        localizeReason(e.reason).toLowerCase().includes(q) ||
        e.detail.toLowerCase().includes(q),
    );
  }, [errors, localizeReason, query]);

  return (
    <section className="errors-panel">
      <div className="fda-banner">
        <div>
          <h3>{messages.errors.bannerTitle(formatCount(errors.length, locale), errors.length)}</h3>
          <p>{messages.errors.bannerDesc}</p>
        </div>
        <div className="fda-actions">
          <button type="button" className="btn-secondary" onClick={onOpenFda}>
            {messages.errors.openSettings}
          </button>
          <button type="button" className="btn-primary-soft" onClick={onRefreshFull}>
            {messages.errors.rescanAfterGranting}
          </button>
        </div>
      </div>

      <div className="errors-search-row">
        <input
          type="search"
          className="search-input"
          placeholder={messages.errors.searchPlaceholder}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <span className="errors-count-hint">
          {messages.errors.shownCount(
            formatCount(filtered.length, locale),
            formatCount(errors.length, locale),
          )}
        </span>
      </div>

      <div className="table-scroll">
        <table className="disk-table">
          <thead>
            <tr>
              <th>{messages.errors.columns.path}</th>
              <th>{messages.errors.columns.reason}</th>
              <th>{messages.errors.columns.detail}</th>
            </tr>
          </thead>
          <tbody>
            {filtered.slice(0, 500).map((err, idx) => (
              <tr key={`${err.path}-${idx}`}>
                <td className="error-path-cell">{err.path}</td>
                <td>{localizeReason(err.reason)}</td>
                <td className="muted-cell">{err.detail}</td>
              </tr>
            ))}
            {filtered.length === 0 && (
              <tr>
                <td colSpan={3} className="table-empty">
                  {errors.length === 0
                    ? messages.errors.emptyAllAccessible
                    : messages.errors.emptyNoMatch}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </section>
  );
}
