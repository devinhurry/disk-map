import { useState } from "react";
import { localizeNodeName, useI18n } from "../i18n";
import type { DiskRowItem } from "../types";
import { formatBytes, formatCount, formatTimestamp } from "../utils/format";

interface DiskDetailsViewProps {
  directRows: DiskRowItem[];
  largestFiles: DiskRowItem[];
  onDrillDown: (nodeId: number) => void;
  onReveal: (path: string) => void;
  onRequestTrash: (item: DiskRowItem) => void;
}

export function DiskDetailsView({
  directRows,
  largestFiles,
  onDrillDown,
  onReveal,
  onRequestTrash,
}: DiskDetailsViewProps) {
  const { locale, messages } = useI18n();
  const [mode, setMode] = useState<"children" | "files">("children");
  const rows = mode === "children" ? directRows : largestFiles;

  return (
    <section className="details-panel">
      <div className="details-toolbar">
        <div
          className="segmented-control"
          role="tablist"
          aria-label={messages.details.viewSwitchAria}
        >
          <button
            type="button"
            role="tab"
            aria-selected={mode === "children"}
            className={mode === "children" ? "seg-active" : ""}
            onClick={() => setMode("children")}
          >
            {messages.details.directItems(formatCount(directRows.length, locale))}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={mode === "files"}
            className={mode === "files" ? "seg-active" : ""}
            onClick={() => setMode("files")}
          >
            {messages.details.largestFiles(formatCount(largestFiles.length, locale))}
          </button>
        </div>
      </div>

      <div className="table-scroll">
        <table className="disk-table">
          <thead>
            <tr>
              <th>{messages.details.columns.nameAndPath}</th>
              <th className="col-num">{messages.details.columns.size}</th>
              <th className="col-bar">{messages.details.columns.share}</th>
              <th className="col-num">{messages.details.columns.files}</th>
              <th className="col-num">{messages.details.columns.modified}</th>
              <th className="col-actions">{messages.details.columns.actions}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => {
              const displayName = localizeNodeName(row, messages);
              return (
                <tr key={row.key}>
                  <td>
                    <div className="row-name-cell">
                      {row.kind === "directory" && row.node_id !== null ? (
                        <button
                          type="button"
                          className="row-link"
                          onClick={() => onDrillDown(row.node_id!)}
                        >
                          {displayName}
                        </button>
                      ) : (
                        <span className="row-filename">{displayName}</span>
                      )}
                      <span className="row-subpath" title={row.path}>
                        {row.path}
                      </span>
                    </div>
                  </td>
                  <td className="col-num">{formatBytes(row.allocated_bytes)}</td>
                  <td className="col-bar">
                    <div className="share-bar-wrap">
                      <div className="share-bar-track">
                        <div
                          className="share-bar-fill"
                          style={{ width: `${Math.min(100, Math.max(1, row.share_pct))}%` }}
                        />
                      </div>
                      <span className="share-bar-pct">{row.share_pct.toFixed(1)}%</span>
                    </div>
                  </td>
                  <td className="col-num">{formatCount(row.file_count, locale)}</td>
                  <td className="col-num">{formatTimestamp(row.mtime_secs)}</td>
                  <td className="col-actions">
                    <button
                      type="button"
                      className="table-action-btn"
                      onClick={() => onReveal(row.path)}
                    >
                      {messages.details.actionFinder}
                    </button>
                    <button
                      type="button"
                      className="table-action-btn danger"
                      onClick={() => onRequestTrash(row)}
                    >
                      {messages.details.actionTrash}
                    </button>
                  </td>
                </tr>
              );
            })}
            {rows.length === 0 && (
              <tr>
                <td colSpan={6} className="table-empty">
                  {messages.details.empty}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </section>
  );
}
