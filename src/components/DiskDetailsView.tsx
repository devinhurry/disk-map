import { useState } from "react";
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
  const [mode, setMode] = useState<"children" | "files">("children");
  const rows = mode === "children" ? directRows : largestFiles;

  return (
    <section className="details-panel">
      <div className="details-toolbar">
        <div className="segmented-control" role="tablist" aria-label="详情视图切换">
          <button
            type="button"
            role="tab"
            aria-selected={mode === "children"}
            className={mode === "children" ? "seg-active" : ""}
            onClick={() => setMode("children")}
          >
            当前目录子项（{directRows.length}）
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={mode === "files"}
            className={mode === "files" ? "seg-active" : ""}
            onClick={() => setMode("files")}
          >
            子树最大文件（{largestFiles.length}）
          </button>
        </div>
      </div>

      <div className="table-scroll">
        <table className="disk-table">
          <thead>
            <tr>
              <th>名称与路径</th>
              <th className="col-num">占用空间</th>
              <th className="col-bar">占比</th>
              <th className="col-num">文件数</th>
              <th className="col-num">修改时间</th>
              <th className="col-actions">操作</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.key}>
                <td>
                  <div className="row-name-cell">
                    {row.kind === "directory" && row.node_id !== null ? (
                      <button
                        type="button"
                        className="row-link"
                        onClick={() => onDrillDown(row.node_id!)}
                      >
                        {row.name}
                      </button>
                    ) : (
                      <span className="row-filename">{row.name}</span>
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
                <td className="col-num">{formatCount(row.file_count)}</td>
                <td className="col-num">{formatTimestamp(row.mtime_secs)}</td>
                <td className="col-actions">
                  <button
                    type="button"
                    className="table-action-btn"
                    onClick={() => onReveal(row.path)}
                  >
                    访达
                  </button>
                  <button
                    type="button"
                    className="table-action-btn danger"
                    onClick={() => onRequestTrash(row)}
                  >
                    废纸篓
                  </button>
                </td>
              </tr>
            ))}
            {rows.length === 0 && (
              <tr>
                <td colSpan={6} className="table-empty">
                  当前视图没有数据
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </section>
  );
}
