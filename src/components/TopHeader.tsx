import { useEffect, useRef, useState } from "react";
import type { ScanMode, ScanProgress } from "../types";
import { formatDuration, formatScanMode } from "../utils/format";

interface TopHeaderProps {
  rootName: string;
  rootPath: string;
  scanning: boolean;
  progress: ScanProgress | null;
  lastMode: ScanMode;
  lastDurationMs: number;
  lastDirtyDirs: number;
  onRefreshIncremental: () => void;
  onRefreshFull: () => void;
  onPickFolder: () => void;
  onScanHome: () => void;
  onScanDataVolume: () => void;
  onOpenFda: () => void;
}

export function TopHeader({
  rootName,
  rootPath,
  scanning,
  progress,
  lastMode,
  lastDurationMs,
  lastDirtyDirs,
  onRefreshIncremental,
  onRefreshFull,
  onPickFolder,
  onScanHome,
  onScanDataVolume,
  onOpenFda,
}: TopHeaderProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!menuOpen) return;
    const handleOutside = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", handleOutside);
    return () => window.removeEventListener("mousedown", handleOutside);
  }, [menuOpen]);

  const statusText = scanning
    ? progress
      ? `正在扫描 · ${progress.scanned_dirs.toLocaleString("zh-CN")} 目录`
      : "正在扫描..."
    : lastMode === "incremental"
      ? `已刷新 · ${formatScanMode(lastMode)} ${formatDuration(lastDurationMs)}（${lastDirtyDirs} 处变动）`
      : `已刷新 · ${formatScanMode(lastMode)} ${formatDuration(lastDurationMs)}`;

  return (
    <header className="top-header">
      <div className="top-header-left">
        <div className="brand-row">
          <svg
            className="brand-mark"
            width="28"
            height="28"
            viewBox="0 0 28 28"
            fill="none"
            aria-hidden="true"
          >
            <rect x="2" y="2" width="11" height="24" rx="2.5" fill="#AE563E" />
            <rect x="15.5" y="2" width="10.5" height="13.5" rx="2.5" fill="#CF866D" />
            <rect x="15.5" y="18" width="10.5" height="8" rx="2.5" fill="#824231" />
          </svg>
          <h1 className="root-title">{rootName || "Disk Map"}</h1>
        </div>
        <p className="root-path" title={rootPath}>
          {rootPath}
        </p>
      </div>

      <div className="top-header-right">
        <div className="header-actions">
          <button
            type="button"
            className="btn-refresh"
            onClick={onRefreshIncremental}
            disabled={scanning}
            title="使用系统变更日志极速增量刷新"
          >
            <svg
              className={scanning ? "icon-spin" : ""}
              width="15"
              height="15"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <path d="M21 12a9 9 0 1 1-2.64-6.36" />
              <polyline points="21 3 21 9 15 9" />
            </svg>
            <span>{scanning ? "扫描中" : "刷新"}</span>
          </button>

          <div className="menu-anchor" ref={menuRef}>
            <button
              type="button"
              className="btn-icon"
              aria-label="更多操作"
              aria-expanded={menuOpen}
              onClick={() => setMenuOpen((v) => !v)}
            >
              <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <circle cx="5" cy="12" r="1.8" />
                <circle cx="12" cy="12" r="1.8" />
                <circle cx="19" cy="12" r="1.8" />
              </svg>
            </button>

            {menuOpen && (
              <div className="dropdown-menu" role="menu">
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    setMenuOpen(false);
                    onRefreshFull();
                  }}
                >
                  全量重新扫描
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    setMenuOpen(false);
                    onPickFolder();
                  }}
                >
                  切换扫描目录...
                </button>
                <div className="menu-divider" />
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    setMenuOpen(false);
                    onScanHome();
                  }}
                >
                  扫描个人主目录 (~)
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    setMenuOpen(false);
                    onScanDataVolume();
                  }}
                >
                  扫描整个数据卷 (/System/Volumes/Data)
                </button>
                <div className="menu-divider" />
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    setMenuOpen(false);
                    onOpenFda();
                  }}
                >
                  打开完全磁盘访问权限设置
                </button>
              </div>
            )}
          </div>
        </div>
        <div className="refresh-status">{statusText}</div>
      </div>
    </header>
  );
}
