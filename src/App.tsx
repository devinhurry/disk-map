import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  getAccessErrors,
  getDefaultRoot,
  getNodeCulprits,
  getView,
  openFdaSettings,
  openRoot,
  pickDirectory,
  refreshDirectory,
  refreshFull,
  refreshIncremental,
  revealPath,
  subscribeScanEvents,
  trashPath,
} from "./api";
import { AccessErrorsView } from "./components/AccessErrorsView";
import { DetailSidebar } from "./components/DetailSidebar";
import { DiskDetailsView } from "./components/DiskDetailsView";
import { TopHeader } from "./components/TopHeader";
import { TrashConfirmModal } from "./components/TrashConfirmModal";
import { TreemapCanvas } from "./components/TreemapCanvas";
import { VolumeSummary } from "./components/VolumeSummary";
import { localizeNodeName, useI18n } from "./i18n";
import type {
  AccessError,
  DeepCulprit,
  DiskRowItem,
  ScanProgress,
  TreemapNodeView,
  ViewPayload,
} from "./types";
import { formatBytes, formatCount } from "./utils/format";

type ActiveTab = "map" | "details" | "errors";

interface PendingTrash {
  name: string;
  path: string;
  allocatedBytes: number;
}

function findNodeByKey(node: TreemapNodeView, key: string): TreemapNodeView | null {
  if (node.key === key) return node;
  for (const child of node.children) {
    const found = findNodeByKey(child, key);
    if (found) return found;
  }
  return null;
}

export function App() {
  const { locale, messages } = useI18n();
  const [view, setView] = useState<ViewPayload | null>(null);
  const [activeTab, setActiveTab] = useState<ActiveTab>("map");
  const [maxDepth, setMaxDepth] = useState<number>(0);
  const [selectedNode, setSelectedNode] = useState<TreemapNodeView | null>(null);
  const [fetchedCulprits, setFetchedCulprits] = useState<{
    nodeId: number;
    items: DeepCulprit[];
  } | null>(null);
  const [crumbMenuOpen, setCrumbMenuOpen] = useState<boolean>(false);
  const crumbMenuRef = useRef<HTMLSpanElement>(null);
  const [errors, setErrors] = useState<AccessError[]>([]);
  const [scanning, setScanning] = useState<boolean>(true);
  const [refreshingDir, setRefreshingDir] = useState<boolean>(false);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [errorToast, setErrorToast] = useState<string | null>(null);
  const [pendingTrash, setPendingTrash] = useState<PendingTrash | null>(null);
  const [trashing, setTrashing] = useState<boolean>(false);

  const showError = useCallback((msg: unknown) => {
    const text = typeof msg === "string" ? msg : msg instanceof Error ? msg.message : String(msg);
    setErrorToast(text);
    setTimeout(() => {
      setErrorToast((cur) => (cur === text ? null : cur));
    }, 5000);
  }, []);

  const pickDefaultSelection = useCallback((payload: ViewPayload): TreemapNodeView => {
    // Prefer selecting the first sizable directory child so the sidebar shows rich detail immediately.
    if (payload.tree.children.length > 0) {
      const first = payload.tree.children[0];
      if (first.children.length > 0 && first.children[0].kind === "directory") {
        return first.children[0];
      }
      return first;
    }
    return payload.tree;
  }, []);

  const loadRoot = useCallback(
    async (path: string, depth: number, forceFull: boolean) => {
      setScanning(true);
      setProgress(null);
      try {
        const next = await openRoot(path, depth, forceFull);
        setView(next);
        setSelectedNode(pickDefaultSelection(next));
        if (next.error_count > 0) {
          getAccessErrors().then(setErrors).catch(() => {});
        } else {
          setErrors([]);
        }
      } catch (err) {
        showError(err);
      } finally {
        setScanning(false);
        setProgress(null);
      }
    },
    [pickDefaultSelection, showError],
  );

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    subscribeScanEvents({
      onCachedView: (cached) => {
        setView(cached);
        setSelectedNode((prev) => prev ?? pickDefaultSelection(cached));
      },
      onProgress: (p) => setProgress(p),
    }).then((fn) => {
      cleanup = fn;
    });

    getDefaultRoot()
      .then((root) => loadRoot(root, 0, false))
      .catch(showError);

    return () => {
      cleanup?.();
    };
  }, [loadRoot, pickDefaultSelection, showError]);

  useEffect(() => {
    if (!crumbMenuOpen) return;
    const onMouseDown = (e: MouseEvent) => {
      if (crumbMenuRef.current && !crumbMenuRef.current.contains(e.target as Node)) {
        setCrumbMenuOpen(false);
      }
    };
    document.addEventListener("mousedown", onMouseDown);
    return () => document.removeEventListener("mousedown", onMouseDown);
  }, [crumbMenuOpen]);

  // Keyboard navigation: Escape closes open menus/modals first; Escape / Backspace goes up one directory.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (pendingTrash) {
        if (e.key === "Escape") setPendingTrash(null);
        return;
      }
      if (crumbMenuOpen) {
        if (e.key === "Escape") {
          e.preventDefault();
          setCrumbMenuOpen(false);
        }
        return;
      }
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      if ((e.key === "Backspace" || e.key === "Escape") && view && view.breadcrumbs.length > 1) {
        const parent = view.breadcrumbs[view.breadcrumbs.length - 2];
        handleNavigateNode(parent.id);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  });

  async function handleNavigateNode(nodeId: number, depthOverride?: number) {
    const depth = depthOverride ?? maxDepth;
    setCrumbMenuOpen(false);
    const expanding = view && (
      findNodeByKey(view.tree, `dir:${nodeId}`)?.aggregated ||
      view.direct_rows.some((row) => row.node_id === nodeId && row.aggregated)
    );
    if (expanding) { setScanning(true); setProgress(null); }
    try {
      const next = await getView(nodeId, depth);
      setView(next);
      setSelectedNode(pickDefaultSelection(next));
      setActiveTab("map");
    } catch (err) {
      showError(err);
    } finally {
      if (expanding) setScanning(false);
    }
  }

  async function handleNavigateCulprit(culprit: DeepCulprit) {
    setCrumbMenuOpen(false);
    if (culprit.kind === "directory" && culprit.node_id !== null) {
      await handleNavigateNode(culprit.node_id);
      return;
    }
    try {
      const next = await getView(culprit.parent_node_id, maxDepth);
      setView(next);
      const found = findNodeByKey(next.tree, culprit.key);
      setSelectedNode(found ?? pickDefaultSelection(next));
      setActiveTab("map");
    } catch (err) {
      showError(err);
    }
  }

  async function handleDepthChange(nextDepth: number) {
    setMaxDepth(nextDepth);
    if (!view) return;
    try {
      const next = await getView(view.current_node_id, nextDepth);
      setView(next);
      setSelectedNode((prev) =>
        prev ? (findNodeByKey(next.tree, prev.key) ?? prev) : pickDefaultSelection(next),
      );
    } catch (err) {
      showError(err);
    }
  }

  async function handleRefreshIncremental() {
    if (!view || scanning) return;
    setScanning(true);
    setProgress(null);
    try {
      const next = await refreshIncremental(view.current_node_id, maxDepth);
      setView(next);
      setSelectedNode(pickDefaultSelection(next));
      if (next.error_count > 0) {
        getAccessErrors().then(setErrors).catch(() => {});
      } else {
        setErrors([]);
      }
    } catch (err) {
      showError(err);
    } finally {
      setScanning(false);
      setProgress(null);
    }
  }

  async function handleRefreshFull() {
    if (!view || scanning) return;
    setScanning(true);
    setProgress(null);
    try {
      const next = await refreshFull(view.current_node_id, maxDepth);
      setView(next);
      setSelectedNode(pickDefaultSelection(next));
      if (next.error_count > 0) {
        getAccessErrors().then(setErrors).catch(() => {});
      } else {
        setErrors([]);
      }
    } catch (err) {
      showError(err);
    } finally {
      setScanning(false);
      setProgress(null);
    }
  }

  async function handleRefreshDirectory(path: string) {
    if (!view || refreshingDir) return;
    setRefreshingDir(true);
    try {
      const next = await refreshDirectory(path, view.current_node_id, maxDepth);
      setView(next);
      setSelectedNode(pickDefaultSelection(next));
    } catch (err) {
      showError(err);
    } finally {
      setRefreshingDir(false);
    }
  }

  async function handlePickFolder() {
    const picked = await pickDirectory(view?.root_path, messages.header.menu.pickFolderTitle);
    if (picked) {
      await loadRoot(picked, maxDepth, false);
    }
  }

  async function handleOpenErrorsTab() {
    setActiveTab("errors");
    try {
      const list = await getAccessErrors();
      setErrors(list);
    } catch (err) {
      showError(err);
    }
  }

  async function handleConfirmTrash() {
    if (!pendingTrash || !view) return;
    setTrashing(true);
    try {
      const next = await trashPath(pendingTrash.path, view.current_node_id, maxDepth);
      setView(next);
      setSelectedNode(pickDefaultSelection(next));
      setPendingTrash(null);
    } catch (err) {
      showError(err);
    } finally {
      setTrashing(false);
    }
  }

  const rootTitle = useMemo(() => {
    if (!view) return "Disk Map";
    const segs = view.root_path.split("/").filter(Boolean);
    return segs[segs.length - 1] || "/";
  }, [view]);

  const activeSelected = selectedNode ?? view?.tree ?? null;

  useEffect(() => {
    if (
      !view ||
      !activeSelected ||
      activeSelected.kind !== "directory" ||
      activeSelected.node_id === null ||
      activeSelected.node_id === view.current_node_id
    ) {
      return;
    }

    let cancelled = false;
    const targetNodeId = activeSelected.node_id;
    getNodeCulprits(targetNodeId)
      .then((items) => {
        if (!cancelled) {
          setFetchedCulprits({ nodeId: targetNodeId, items });
        }
      })
      .catch(() => {
        if (!cancelled) {
          setFetchedCulprits({ nodeId: targetNodeId, items: [] });
        }
      });

    return () => {
      cancelled = true;
    };
  }, [activeSelected, view]);

  const activeCulprits = useMemo<DeepCulprit[]>(() => {
    if (
      !view ||
      !activeSelected ||
      activeSelected.kind !== "directory" ||
      activeSelected.node_id === null
    ) {
      return [];
    }
    if (activeSelected.node_id === view.current_node_id) {
      return view.deep_culprits ?? [];
    }
    return fetchedCulprits?.nodeId === activeSelected.node_id ? fetchedCulprits.items : [];
  }, [activeSelected, fetchedCulprits, view]);

  return (
    <div className="app-shell">
      <TopHeader
        rootName={rootTitle}
        rootPath={view?.root_path ?? messages.header.loadingRootPath}
        scanning={scanning}
        progress={progress}
        lastMode={view?.last_mode ?? "full"}
        lastDurationMs={view?.last_duration_ms ?? 0}
        lastDirtyDirs={view?.last_dirty_dirs ?? 0}
        onRefreshIncremental={handleRefreshIncremental}
        onRefreshFull={handleRefreshFull}
        onPickFolder={handlePickFolder}
        onScanHome={async () => {
          const home = await getDefaultRoot();
          loadRoot(home, maxDepth, false);
        }}
        onScanDataVolume={() => loadRoot("/System/Volumes/Data", maxDepth, false)}
        onOpenFda={() => openFdaSettings().catch(showError)}
      />

      {errorToast && (
        <div className="error-toast" role="alert">
          <span>{errorToast}</span>
          <button
            type="button"
            onClick={() => setErrorToast(null)}
            aria-label={messages.toast.close}
          >
            ×
          </button>
        </div>
      )}

      {view ? (
        <>
          <VolumeSummary volume={view.volume} />

          <nav className="tab-bar" aria-label={messages.tabs.ariaLabel}>
            <button
              type="button"
              className={`tab-btn ${activeTab === "map" ? "active" : ""}`}
              onClick={() => setActiveTab("map")}
            >
              {messages.tabs.map}
            </button>
            <button
              type="button"
              className={`tab-btn ${activeTab === "details" ? "active" : ""}`}
              onClick={() => setActiveTab("details")}
            >
              {messages.tabs.details}
            </button>
            <button
              type="button"
              className={`tab-btn ${activeTab === "errors" ? "active" : ""}`}
              onClick={handleOpenErrorsTab}
            >
              <span>{messages.tabs.errors}</span>
              {view.error_count > 0 && (
                <span className="tab-count">{formatCount(view.error_count, locale)}</span>
              )}
            </button>
          </nav>

          {activeTab === "map" && (
            <main className="workspace-split">
              <div className="workspace-main">
                <div className="map-toolbar">
                  <div className="breadcrumb-wrap">
                    <button
                      type="button"
                      className="btn-up"
                      disabled={view.breadcrumbs.length <= 1}
                      title={messages.toolbar.goUp}
                      aria-label={messages.toolbar.goUp}
                      onClick={() => {
                        if (view.breadcrumbs.length > 1) {
                          handleNavigateNode(view.breadcrumbs[view.breadcrumbs.length - 2].id);
                        }
                      }}
                    >
                      <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                        <line x1="12" y1="19" x2="12" y2="5" />
                        <polyline points="5 12 12 5 19 12" />
                      </svg>
                    </button>

                    <div className="breadcrumbs" aria-label={messages.toolbar.breadcrumbsAria}>
                      {view.breadcrumbs.length > 4 ? (
                        <>
                          <span className="crumb-item">
                            <button
                              type="button"
                              className="crumb-btn"
                              title={view.breadcrumbs[0].name}
                              onClick={() => handleNavigateNode(view.breadcrumbs[0].id)}
                            >
                              {view.breadcrumbs[0].name}
                            </button>
                          </span>

                          <span className="crumb-item crumb-ellipsis-anchor" ref={crumbMenuRef}>
                            <span className="crumb-sep">/</span>
                            <button
                              type="button"
                              className={`crumb-btn crumb-ellipsis-btn ${crumbMenuOpen ? "open" : ""}`}
                              aria-label={messages.toolbar.expandCollapsedCrumbs}
                              aria-expanded={crumbMenuOpen}
                              aria-haspopup="menu"
                              onClick={() => setCrumbMenuOpen((open) => !open)}
                            >
                              …
                            </button>
                            {crumbMenuOpen && (
                              <div
                                className="crumb-dropdown"
                                role="menu"
                                aria-label={messages.toolbar.collapsedCrumbsMenu}
                              >
                                {view.breadcrumbs.slice(1, -2).map((ancestor) => (
                                  <button
                                    key={ancestor.id}
                                    type="button"
                                    role="menuitem"
                                    className="crumb-dropdown-item"
                                    title={ancestor.path}
                                    onClick={() => handleNavigateNode(ancestor.id)}
                                  >
                                    {ancestor.name}
                                  </button>
                                ))}
                              </div>
                            )}
                          </span>

                          {view.breadcrumbs.slice(-2).map((crumb, offset) => {
                            const isLast = offset === 1;
                            return (
                              <span className="crumb-item" key={crumb.id}>
                                <span className="crumb-sep">/</span>
                                <button
                                  type="button"
                                  className={`crumb-btn ${isLast ? "current" : ""}`}
                                  title={crumb.name}
                                  onClick={() => !isLast && handleNavigateNode(crumb.id)}
                                  disabled={isLast}
                                >
                                  {crumb.name}
                                </button>
                              </span>
                            );
                          })}
                        </>
                      ) : (
                        view.breadcrumbs.map((crumb, idx) => {
                          const isLast = idx === view.breadcrumbs.length - 1;
                          return (
                            <span className="crumb-item" key={crumb.id}>
                              {idx > 0 && <span className="crumb-sep">/</span>}
                              <button
                                type="button"
                                className={`crumb-btn ${isLast ? "current" : ""}`}
                                title={crumb.name}
                                onClick={() => !isLast && handleNavigateNode(crumb.id)}
                                disabled={isLast}
                              >
                                {crumb.name}
                              </button>
                            </span>
                          );
                        })
                      )}
                    </div>
                  </div>

                  <div className="map-controls">
                    <span className="current-dir-stat">
                      {messages.toolbar.currentFolder}{" "}
                      <strong>{formatBytes(view.current_allocated_bytes)}</strong>
                    </span>
                    <label className="depth-control" htmlFor="depth-select">
                      <span>{messages.toolbar.depthLabel}</span>
                      <select
                        id="depth-select"
                        name="depth"
                        value={maxDepth}
                        onChange={(e) => handleDepthChange(Number(e.target.value))}
                      >
                        <option value={0}>{messages.toolbar.depthAuto}</option>
                        <option value={1}>{messages.toolbar.depth1}</option>
                        <option value={2}>{messages.toolbar.depth2}</option>
                        <option value={3}>{messages.toolbar.depth3}</option>
                        <option value={4}>{messages.toolbar.depth4}</option>
                      </select>
                    </label>
                  </div>
                </div>

                <TreemapCanvas
                  root={view.tree}
                  maxDepth={maxDepth}
                  selectedKey={activeSelected?.key ?? null}
                  onSelect={(node) => setSelectedNode(node)}
                  onDrillDown={(node) => {
                    if (node.node_id !== null) {
                      handleNavigateNode(node.node_id);
                    }
                  }}
                />
              </div>

              {activeSelected && (
                <DetailSidebar
                  selected={activeSelected}
                  rootPath={view.root_path}
                  culprits={activeCulprits}
                  refreshingDir={refreshingDir}
                  onDrillDown={(node) => {
                    if (node.node_id !== null) handleNavigateNode(node.node_id);
                  }}
                  onSelectChild={(child) => setSelectedNode(child)}
                  onNavigateCulprit={handleNavigateCulprit}
                  onRefreshDir={handleRefreshDirectory}
                  onReveal={(p) => revealPath(p).catch(showError)}
                  onRequestTrash={(node) =>
                    setPendingTrash({
                      name: localizeNodeName(node, messages),
                      path: node.path,
                      allocatedBytes: node.allocated_bytes,
                    })
                  }
                />
              )}
            </main>
          )}

          {activeTab === "details" && (
            <DiskDetailsView
              directRows={view.direct_rows}
              largestFiles={view.largest_files}
              onDrillDown={(nodeId) => handleNavigateNode(nodeId)}
              onReveal={(p) => revealPath(p).catch(showError)}
              onRequestTrash={(row: DiskRowItem) =>
                setPendingTrash({
                  name: localizeNodeName(row, messages),
                  path: row.path,
                  allocatedBytes: row.allocated_bytes,
                })
              }
            />
          )}

          {activeTab === "errors" && (
            <AccessErrorsView
              errors={errors}
              onOpenFda={() => openFdaSettings().catch(showError)}
              onRefreshFull={handleRefreshFull}
            />
          )}
        </>
      ) : (
        <div className="initial-loading">
          <div className="loading-spinner" />
          <p className="loading-title">{messages.loading.scanningTitle}</p>
          {progress && (
            <p className="loading-sub">
              {messages.loading.progress(
                formatCount(progress.scanned_dirs, locale),
                formatCount(progress.scanned_files, locale),
                formatBytes(progress.scanned_bytes),
              )}
            </p>
          )}
        </div>
      )}

      {pendingTrash && (
        <TrashConfirmModal
          name={pendingTrash.name}
          path={pendingTrash.path}
          allocatedBytes={pendingTrash.allocatedBytes}
          busy={trashing}
          onCancel={() => setPendingTrash(null)}
          onConfirm={handleConfirmTrash}
        />
      )}
    </div>
  );
}
