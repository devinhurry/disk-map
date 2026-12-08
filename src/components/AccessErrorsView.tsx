import { useCallback, useMemo, useState } from "react";
import { useI18n } from "../i18n";
import type { AccessError, ExcludedEntry } from "../types";
import { formatCount } from "../utils/format";

interface AccessErrorsViewProps {
  errors: AccessError[];
  excludedPaths: ExcludedEntry[];
  includeCloud: boolean;
  scanning?: boolean;
  onOpenFda: () => void;
  onRefreshFull: () => void;
  onEnableIncludeCloud: () => void;
}

interface UnifiedRow {
  key: string;
  kind: "excluded" | "inaccessible";
  path: string;
  statusLabel: string;
  reasonRaw: string;
  reasonLabel: string;
  detail: string;
}

export function AccessErrorsView({
  errors,
  excludedPaths,
  includeCloud,
  scanning = false,
  onOpenFda,
  onRefreshFull,
  onEnableIncludeCloud,
}: AccessErrorsViewProps) {
  const { locale, messages } = useI18n();
  const [query, setQuery] = useState("");

  const localizeErrorReason = useCallback(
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

  const localizeExcludedReason = useCallback(
    (reason: string): string => {
      switch (reason) {
        case "cloud_sync":
          return messages.errors.excludedReasons.cloud_sync;
        case "self_cache":
          return messages.errors.excludedReasons.self_cache;
        default:
          return reason;
      }
    },
    [messages],
  );

  const localizeExcludedDetail = useCallback(
    (reason: string): string => {
      switch (reason) {
        case "cloud_sync":
          return messages.errors.excludedDetails.cloud_sync;
        case "self_cache":
          return messages.errors.excludedDetails.self_cache;
        default:
          return "";
      }
    },
    [messages],
  );

  const hasCloudExcluded = useMemo(
    () => excludedPaths.some((entry) => entry.reason === "cloud_sync"),
    [excludedPaths],
  );

  const allRows = useMemo<UnifiedRow[]>(() => {
    const excludedRows: UnifiedRow[] = excludedPaths.map((entry, idx) => ({
      key: `excluded:${entry.path}:${idx}`,
      kind: "excluded",
      path: entry.path,
      statusLabel: messages.errors.status.excluded,
      reasonRaw: entry.reason,
      reasonLabel: localizeExcludedReason(entry.reason),
      detail: localizeExcludedDetail(entry.reason),
    }));

    const errorRows: UnifiedRow[] = errors.map((err, idx) => ({
      key: `error:${err.path}:${idx}`,
      kind: "inaccessible",
      path: err.path,
      statusLabel: messages.errors.status.inaccessible,
      reasonRaw: err.reason,
      reasonLabel: localizeErrorReason(err.reason),
      detail: err.detail,
    }));

    return [...excludedRows, ...errorRows];
  }, [
    errors,
    excludedPaths,
    localizeErrorReason,
    localizeExcludedDetail,
    localizeExcludedReason,
    messages.errors.status.excluded,
    messages.errors.status.inaccessible,
  ]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return allRows;
    return allRows.filter(
      (row) =>
        row.path.toLowerCase().includes(q) ||
        row.statusLabel.toLowerCase().includes(q) ||
        row.reasonRaw.toLowerCase().includes(q) ||
        row.reasonLabel.toLowerCase().includes(q) ||
        row.detail.toLowerCase().includes(q),
    );
  }, [allRows, query]);

  const bannerTitle =
    errors.length > 0 && excludedPaths.length > 0
      ? messages.errors.bannerTitleCombined(
          formatCount(errors.length, locale),
          errors.length,
          formatCount(excludedPaths.length, locale),
        )
      : errors.length === 0 && excludedPaths.length > 0
        ? messages.errors.bannerTitleExcludedOnly(
            formatCount(excludedPaths.length, locale),
            excludedPaths.length,
          )
        : messages.errors.bannerTitle(formatCount(errors.length, locale), errors.length);

  const bannerDesc =
    errors.length === 0 && excludedPaths.length > 0
      ? messages.errors.bannerDescExcludedOnly
      : messages.errors.bannerDesc;

  return (
    <section className="errors-panel">
      <div className="fda-banner">
        <div>
          <h3>{bannerTitle}</h3>
          <p>{bannerDesc}</p>
        </div>
        <div className="fda-actions">
          {hasCloudExcluded && !includeCloud && (
            <button
              type="button"
              className="btn-secondary"
              disabled={scanning}
              onClick={onEnableIncludeCloud}
            >
              {messages.errors.includeCloudButton}
            </button>
          )}
          <button type="button" className="btn-secondary" onClick={onOpenFda}>
            {messages.errors.openSettings}
          </button>
          <button
            type="button"
            className="btn-primary-soft"
            disabled={scanning}
            onClick={onRefreshFull}
          >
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
            formatCount(allRows.length, locale),
          )}
        </span>
      </div>

      <div className="table-scroll">
        <table className="disk-table">
          <thead>
            <tr>
              <th>{messages.errors.columns.path}</th>
              <th>{messages.errors.columns.status}</th>
              <th>{messages.errors.columns.reason}</th>
              <th>{messages.errors.columns.detail}</th>
            </tr>
          </thead>
          <tbody>
            {filtered.slice(0, 500).map((row) => (
              <tr key={row.key}>
                <td className="error-path-cell">{row.path}</td>
                <td
                  className={
                    row.kind === "excluded" ? "access-status-excluded" : "access-status-error"
                  }
                >
                  {row.statusLabel}
                </td>
                <td className="access-reason-cell">{row.reasonLabel}</td>
                <td className="muted-cell">{row.detail}</td>
              </tr>
            ))}
            {filtered.length === 0 && (
              <tr>
                <td colSpan={4} className="table-empty">
                  {allRows.length === 0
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
