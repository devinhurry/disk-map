export const en = {
  scanMode: {
    full: "Full scan",
    incremental: "Incremental",
    subtree_refresh: "Subtree refresh",
  },
  summary: {
    git: ".git · Summary",
    otherItems: "Other items",
    looseFiles: "Loose files",
  },
  header: {
    loadingRootPath: "Loading...",
    refreshButton: "Refresh",
    scanningButton: "Scanning",
    refreshTooltip: "Fast incremental refresh using system change logs",
    moreActions: "More actions",
    scanning: "Scanning...",
    scanningDirs: (count: string) => `Scanning · ${count} folders`,
    refreshed: (mode: string, duration: string) => `Refreshed · ${mode} ${duration}`,
    refreshedIncremental: (mode: string, duration: string, dirtyCount: string, dirtyRaw: number) =>
      `Refreshed · ${mode} ${duration} (${dirtyCount} ${dirtyRaw === 1 ? "change" : "changes"})`,
    menu: {
      fullRescan: "Full rescan",
      pickFolder: "Choose folder...",
      pickFolderTitle: "Choose folder to scan",
      scanHome: "Scan Home (~)",
      scanDataVolume: "Scan Data volume (/System/Volumes/Data)",
      openFda: "Full Disk Access settings",
      language: "Language",
      languageGroup: "Switch language",
    },
  },
  volume: {
    ariaLabel: "Disk usage summary",
    total: "Total",
    scanned: "Scanned",
    unlocated: "Unlocated",
    systemAndOther: "System & Other",
    systemReserved: "System Reserved",
    available: "Available",
  },
  tabs: {
    ariaLabel: "Primary views",
    map: "Space Map",
    details: "Disk Details",
    errors: "Inaccessible",
  },
  toolbar: {
    goUp: "Up one folder",
    breadcrumbsAria: "Folder path navigation",
    expandCollapsedCrumbs: "Show collapsed parent folders",
    collapsedCrumbsMenu: "Collapsed parent folders",
    currentFolder: "Current folder",
    depthLabel: "Depth",
    depthAuto: "Auto",
    depth1: "1 level",
    depth2: "2 levels",
    depth3: "3 levels",
    depth4: "4 levels",
  },
  loading: {
    scanningTitle: "Scanning disk usage...",
    progress: (dirs: string, files: string, bytes: string) =>
      `Scanned ${dirs} folders · ${files} files · ${bytes}`,
  },
  toast: {
    close: "Dismiss notice",
  },
  treemap: {
    empty: "No items to display in this folder",
    fileCount: (count: string, raw: number) => `${count} ${raw === 1 ? "file" : "files"}`,
    foldedHint: (levels: number, path: string) =>
      `Folded ${levels} single-dominant levels · ${path}`,
  },
  sidebar: {
    ariaLabel: "Selected item details",
    openFolder: "Open folder",
    rescanFolder: "Rescan folder",
    copyPath: "Copy path",
    copiedPath: "Copied",
    pathClickToCopy: (path: string) => `${path} (click to copy)`,
    revealInFinder: "Reveal in Finder",
    foldedNote: (levels: number) => `Folded ${levels} single-dominant levels`,
    refreshed: "Refreshed",
    grouped: "Grouped",
    partialStats: "Partial (restricted items)",
    moveToTrash: "Move to Trash...",
    details: "Details",
    kindLabel: "Kind",
    kind: {
      directory: "Folder",
      file: "File",
      summary: "Summary",
    },
    filesLabel: "Files",
    subfoldersLabel: "Subfolders",
    modifiedLabel: "Modified",
    topItems: "Top items",
    deepHotspots: "Deep hotspots",
  },
  details: {
    viewSwitchAria: "Detail view switcher",
    directItems: (count: string) => `Direct items (${count})`,
    largestFiles: (count: string) => `Largest files (${count})`,
    columns: {
      nameAndPath: "Name & Path",
      size: "Size",
      share: "Share",
      files: "Files",
      modified: "Modified",
      actions: "Actions",
    },
    actionFinder: "Finder",
    actionTrash: "Trash",
    empty: "No data in this view",
  },
  errors: {
    bannerTitle: (count: string, raw: number) =>
      `${count} inaccessible ${raw === 1 ? "path" : "paths"}`,
    bannerDesc:
      "macOS blocks Mail, Messages containers, and some system folders by default. Grant Full Disk Access to Disk Map and rescan to account for unlocated space.",
    openSettings: "Open System Settings",
    rescanAfterGranting: "Rescan after granting",
    searchPlaceholder: "Filter inaccessible paths...",
    shownCount: (shown: string, total: string) => `Showing ${shown} of ${total}`,
    columns: {
      path: "Path",
      reason: "Reason",
      detail: "System Detail",
    },
    reasons: {
      permission_denied: "Permission denied",
      not_found: "Not found",
      not_a_directory: "Not a folder",
      symlink_loop: "Symlink loop",
      io_error: "I/O error",
    },
    emptyAllAccessible: "All scanned paths are accessible",
    emptyNoMatch: "No matching items",
  },
  trashModal: {
    title: "Move to Trash?",
    desc: "Move the following item to the macOS Trash. It will not be permanently erased and can be restored from the Trash at any time:",
    cancel: "Cancel",
    confirm: "Move to Trash",
    moving: "Moving...",
  },
} as const;

type WidenMessageTree<T> = T extends (...args: infer A) => infer R
  ? (...args: A) => R
  : T extends string
    ? string
    : { readonly [K in keyof T]: WidenMessageTree<T[K]> };

export type Messages = WidenMessageTree<typeof en>;
