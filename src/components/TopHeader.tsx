import { useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import type { ScanMode, ScanProgress } from "../types";
import { formatCount, formatDuration } from "../utils/format";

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
  const { locale, setLocale, messages } = useI18n();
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

  const modeLabel = messages.scanMode[lastMode];
  const durationLabel = formatDuration(lastDurationMs);
  const statusText = scanning
    ? progress
      ? messages.header.scanningDirs(formatCount(progress.scanned_dirs, locale))
      : messages.header.scanning
    : lastMode === "incremental"
      ? messages.header.refreshedIncremental(
          modeLabel,
          durationLabel,
          formatCount(lastDirtyDirs, locale),
          lastDirtyDirs,
        )
      : messages.header.refreshed(modeLabel, durationLabel);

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
            title={messages.header.refreshTooltip}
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
            <span>{scanning ? messages.header.scanningButton : messages.header.refreshButton}</span>
          </button>

          <div className="menu-anchor" ref={menuRef}>
            <button
              type="button"
              className="btn-icon"
              aria-label={messages.header.moreActions}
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
                  {messages.header.menu.fullRescan}
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    setMenuOpen(false);
                    onPickFolder();
                  }}
                >
                  {messages.header.menu.pickFolder}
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
                  {messages.header.menu.scanHome}
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    setMenuOpen(false);
                    onScanDataVolume();
                  }}
                >
                  {messages.header.menu.scanDataVolume}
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
                  {messages.header.menu.openFda}
                </button>
                <div className="menu-divider" />
                <div className="menu-lang-row">
                  <span className="menu-lang-label">{messages.header.menu.language}</span>
                  <div
                    className="lang-toggle"
                    role="group"
                    aria-label={messages.header.menu.languageGroup}
                  >
                    <button
                      type="button"
                      className={`lang-toggle-btn ${locale === "en" ? "active" : ""}`}
                      aria-pressed={locale === "en"}
                      onClick={() => setLocale("en")}
                    >
                      EN
                    </button>
                    <button
                      type="button"
                      className={`lang-toggle-btn ${locale === "zh-CN" ? "active" : ""}`}
                      aria-pressed={locale === "zh-CN"}
                      onClick={() => setLocale("zh-CN")}
                    >
                      中文
                    </button>
                  </div>
                </div>
              </div>
            )}
          </div>
        </div>
        <div className="refresh-status">{statusText}</div>
      </div>
    </header>
  );
}
