import { useState } from "react";
import type { DeepCulprit, TreemapNodeView } from "../types";
import { formatBytes, formatCount, formatTimestamp } from "../utils/format";

interface DetailSidebarProps {
  selected: TreemapNodeView;
  rootPath: string;
  culprits: DeepCulprit[];
  refreshingDir: boolean;
  onDrillDown: (node: TreemapNodeView) => void;
  onSelectChild: (node: TreemapNodeView) => void;
  onNavigateCulprit: (culprit: DeepCulprit) => void;
  onRefreshDir: (path: string) => void;
  onReveal: (path: string) => void;
  onRequestTrash: (node: TreemapNodeView) => void;
}

export function DetailSidebar({
  selected,
  rootPath,
  culprits,
  refreshingDir,
  onDrillDown,
  onSelectChild,
  onNavigateCulprit,
  onRefreshDir,
  onReveal,
  onRequestTrash,
}: DetailSidebarProps) {
  const [detailsOpen, setDetailsOpen] = useState(true);
  const [copied, setCopied] = useState(false);

  const isDirectory = selected.kind === "directory" && selected.node_id !== null;
  const isSummary = selected.kind === "summary";
  const isRoot = selected.path === rootPath;
  const canTrash = !isSummary && !isRoot;

  async function handleCopyPath() {
    try {
      await navigator.clipboard.writeText(selected.path);
      setCopied(true);
      setTimeout(() => setCopied(false), 1400);
    } catch {
      // Ignore clipboard failures in restricted environments.
    }
  }

  return (
    <aside className="detail-sidebar" aria-label="选中项详情">
      <div className="sidebar-header">
        <div className="sidebar-title-wrap">
          <h2 className="sidebar-title" title={selected.name}>
            {selected.name}
          </h2>
          {isDirectory && !isRoot && (
            <button
              type="button"
              className="btn-inline-icon"
              title="进入此目录"
              aria-label="进入此目录"
              onClick={() => onDrillDown(selected)}
            >
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                <line x1="5" y1="12" x2="19" y2="12" />
                <polyline points="12 5 19 12 12 19" />
              </svg>
            </button>
          )}
        </div>

        <div className="sidebar-header-actions">
          {isDirectory && (
            <button
              type="button"
              className="btn-inline-icon"
              title="强制重扫此目录"
              aria-label="强制重扫此目录"
              disabled={refreshingDir}
              onClick={() => onRefreshDir(selected.path)}
            >
              <svg
                className={refreshingDir ? "icon-spin" : ""}
                width="15"
                height="15"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
                strokeLinejoin="round"
              >
                <path d="M21 12a9 9 0 1 1-2.64-6.36" />
                <polyline points="21 3 21 9 15 9" />
              </svg>
            </button>
          )}
          <button
            type="button"
            className="btn-inline-icon"
            title={copied ? "已复制路径" : "复制完整路径"}
            aria-label="复制完整路径"
            onClick={handleCopyPath}
          >
            {copied ? (
              <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="#4D7C59" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
                <polyline points="20 6 9 17 4 12" />
              </svg>
            ) : (
              <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
                <rect x="9" y="9" width="13" height="13" rx="2" />
                <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
              </svg>
            )}
          </button>
        </div>
      </div>

      <div className="sidebar-path-row">
        <button
          type="button"
          className="sidebar-path-text"
          onClick={handleCopyPath}
          title={`${selected.path}（点击复制）`}
        >
          {selected.path}
        </button>
        <button
          type="button"
          className="btn-inline-icon"
          title="在访达中显示"
          aria-label="在访达中显示"
          onClick={() => onReveal(selected.path)}
        >
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
            <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
          </svg>
        </button>
      </div>

      {selected.folded_segments && selected.folded_segments.length > 1 && (
        <div className="sidebar-folded-note">
          已自动合并 {selected.folded_segments.length} 层单主导路径
        </div>
      )}

      <div className="sidebar-size-row">
        <div>
          <div className="sidebar-size-value">{formatBytes(selected.allocated_bytes)}</div>
          <div className="sidebar-size-note">
            {selected.complete ? "已刷新" : "部分统计（含无权限子项）"}
          </div>
        </div>

        {canTrash && (
          <button
            type="button"
            className="btn-trash"
            onClick={() => onRequestTrash(selected)}
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <polyline points="3 6 5 6 21 6" />
              <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
              <path d="M10 11v6" />
              <path d="M14 11v6" />
              <path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2" />
            </svg>
            <span>移到废纸篓...</span>
          </button>
        )}
      </div>

      <div className="sidebar-divider" />

      <div className="sidebar-details">
        <button
          type="button"
          className="details-toggle"
          onClick={() => setDetailsOpen((v) => !v)}
          aria-expanded={detailsOpen}
        >
          <span className={`disclosure-arrow ${detailsOpen ? "open" : ""}`}>▸</span>
          <span>详细信息</span>
        </button>

        {detailsOpen && (
          <div className="details-body">
            <dl className="meta-list">
              <div className="meta-row">
                <dt>类型</dt>
                <dd>
                  {selected.kind === "directory"
                    ? "文件夹"
                    : selected.kind === "file"
                      ? "文件"
                      : "合并汇总"}
                </dd>
              </div>
              <div className="meta-row">
                <dt>文件数量</dt>
                <dd>{formatCount(selected.file_count)}</dd>
              </div>
              {selected.kind !== "file" && (
                <div className="meta-row">
                  <dt>子目录数</dt>
                  <dd>{formatCount(selected.dir_count)}</dd>
                </div>
              )}
              <div className="meta-row">
                <dt>最近修改</dt>
                <dd>{formatTimestamp(selected.mtime_secs)}</dd>
              </div>
            </dl>

            {selected.children.length > 0 && (
              <div className="top-children">
                <div className="top-children-label">主要占用项</div>
                <ul className="top-children-list">
                  {selected.children.slice(0, 6).map((child) => (
                    <li key={child.key}>
                      <button
                        type="button"
                        className="child-row-btn"
                        onClick={() => onSelectChild(child)}
                        onDoubleClick={() => {
                          if (child.kind === "directory" && child.node_id !== null) {
                            onDrillDown(child);
                          }
                        }}
                      >
                        <span className="child-row-name" title={child.name}>
                          {child.name}
                        </span>
                        <span className="child-row-size">
                          {formatBytes(child.allocated_bytes)}
                        </span>
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            )}

            {culprits.length > 0 && (
              <div className="top-children">
                <div className="top-children-label">深层大户</div>
                <ul className="top-children-list">
                  {culprits.slice(0, 5).map((culprit) => {
                    const lastSlash = culprit.relative_path.lastIndexOf("/");
                    const prefix = lastSlash >= 0 ? culprit.relative_path.slice(0, lastSlash) : "";
                    const leaf =
                      lastSlash >= 0 ? culprit.relative_path.slice(lastSlash) : culprit.relative_path;
                    return (
                      <li key={culprit.key}>
                        <button
                          type="button"
                          className="child-row-btn culprit-row-btn"
                          title={culprit.relative_path}
                          onClick={() => onNavigateCulprit(culprit)}
                        >
                          <span className="culprit-path-wrap">
                            {prefix && <span className="culprit-path-prefix">{prefix}</span>}
                            <span className="culprit-path-leaf">{leaf}</span>
                          </span>
                          <span className="child-row-size">
                            {formatBytes(culprit.allocated_bytes)}
                          </span>
                        </button>
                      </li>
                    );
                  })}
                </ul>
              </div>
            )}
          </div>
        )}
      </div>
    </aside>
  );
}
