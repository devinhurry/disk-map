use disk_map_core::{
    apply_path_removed, build_live_view_payload, default_cache_dir, expand_node_subtree,
    load_snapshot, measure_volume_with_ledger, move_to_trash, open_full_disk_access_settings,
    probe_physical_ledger, refresh_subtree, render_offline_html, reveal_in_finder,
    run_full_scan_with_live, run_incremental_scan_with_live, save_snapshot, AccessError,
    DeepCulprit, LiveScanPreview, PhysicalLedger, ScanOptions, ScanSnapshot, SearchResult,
    TrashPreflight, ViewPayload,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

const LEDGER_CACHE_TTL: Duration = Duration::from_secs(30);

type LedgerCacheSlot = Arc<Mutex<Option<(String, Option<PhysicalLedger>, Instant)>>>;

struct AppState {
    snapshot: Arc<Mutex<Option<ScanSnapshot>>>,
    cache_dir: PathBuf,
    active_cancel: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    ledger_cache: LedgerCacheSlot,
}

struct ActiveCancelGuard {
    slot: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    flag: Arc<AtomicBool>,
}

impl ActiveCancelGuard {
    fn install(slot: Arc<Mutex<Option<Arc<AtomicBool>>>>) -> Self {
        let flag = Arc::new(AtomicBool::new(false));
        *slot.lock().unwrap() = Some(Arc::clone(&flag));
        Self { slot, flag }
    }

    fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.flag)
    }
}

impl Drop for ActiveCancelGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.slot.lock() {
            if guard
                .as_ref()
                .map(|existing| Arc::ptr_eq(existing, &self.flag))
                .unwrap_or(false)
            {
                *guard = None;
            }
        }
    }
}

fn get_or_probe_ledger(
    root_path: &str,
    ledger_cache: &LedgerCacheSlot,
    force_refresh_ledger: bool,
) -> Option<PhysicalLedger> {
    let mut guard = ledger_cache.lock().unwrap();
    let reuse = if !force_refresh_ledger {
        guard.as_ref().and_then(|(cached_root, cached_ledger, ts)| {
            if cached_root == root_path && ts.elapsed() < LEDGER_CACHE_TTL {
                Some(cached_ledger.clone())
            } else {
                None
            }
        })
    } else {
        None
    };
    match reuse {
        Some(cached) => cached,
        None => {
            let fresh = probe_physical_ledger(Path::new(root_path));
            *guard = Some((root_path.to_string(), fresh.clone(), Instant::now()));
            fresh
        }
    }
}

fn make_live_emitter(
    app: AppHandle,
    root_path: PathBuf,
    ledger: Option<PhysicalLedger>,
    include_cloud: bool,
    summarize_small: bool,
) -> impl Fn(LiveScanPreview) + Send + Sync {
    move |preview: LiveScanPreview| {
        let vol = measure_volume_with_ledger(
            &root_path,
            preview.total_allocated_bytes,
            true,
            ledger.as_ref(),
        );
        let live_view = build_live_view_payload(
            &preview,
            vol,
            ledger.clone(),
            include_cloud,
            summarize_small,
        );
        let _ = app.emit("disk-map://live-view", &live_view);
    }
}

fn build_view_from_snapshot(
    snap: &ScanSnapshot,
    node_id: u32,
    max_depth: usize,
    ledger_cache: &LedgerCacheSlot,
    force_refresh_ledger: bool,
) -> ViewPayload {
    let ledger = get_or_probe_ledger(&snap.root_path, ledger_cache, force_refresh_ledger);

    let root = &snap.nodes[0];
    let has_gaps = !snap.errors.is_empty() || !snap.excluded_paths.is_empty();
    let vol = measure_volume_with_ledger(
        Path::new(&snap.root_path),
        root.total_allocated_bytes,
        has_gaps,
        ledger.as_ref(),
    );
    snap.build_view_with_ledger(node_id, max_depth, vol, ledger)
}

#[tauri::command]
fn default_root() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/".to_string())
}

#[tauri::command]
async fn open_root(
    path: String,
    max_depth: usize,
    force_full: bool,
    include_cloud: Option<bool>,
    summarize_small: Option<bool>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    let snapshot_arc = Arc::clone(&state.snapshot);
    let ledger_cache = Arc::clone(&state.ledger_cache);
    let cache_dir = state.cache_dir.clone();
    let cancel_guard = ActiveCancelGuard::install(Arc::clone(&state.active_cancel));

    tauri::async_runtime::spawn_blocking(move || {
        let _cancel_guard = cancel_guard;
        let target = PathBuf::from(&path);
        let canonical = std::fs::canonicalize(&target).unwrap_or(target);
        let opts = ScanOptions {
            cancel: Some(_cancel_guard.flag()),
            include_cloud: include_cloud.unwrap_or(false),
            summarize_small: summarize_small.unwrap_or(true),
            ..ScanOptions::default()
        };

        let snap = if !force_full {
            if let Some(mut cached) = load_snapshot(&cache_dir, &canonical) {
                // Immediately emit the cached snapshot so UI renders in <50ms.
                let cached_view =
                    build_view_from_snapshot(&cached, 0, max_depth, &ledger_cache, false);
                let _ = app.emit("disk-map://cached-view", &cached_view);

                let live_ledger = get_or_probe_ledger(&cached.root_path, &ledger_cache, false);
                let live_cb = make_live_emitter(
                    app.clone(),
                    PathBuf::from(&cached.root_path),
                    live_ledger,
                    opts.include_cloud,
                    opts.summarize_small,
                );
                let app_prog = app.clone();
                run_incremental_scan_with_live(
                    &mut cached,
                    &opts,
                    move |p| {
                        let _ = app_prog.emit("disk-map://scan-progress", &p);
                    },
                    live_cb,
                )?;
                cached
            } else {
                let root_str = canonical.display().to_string();
                let live_ledger = get_or_probe_ledger(&root_str, &ledger_cache, false);
                let live_cb = make_live_emitter(
                    app.clone(),
                    canonical.clone(),
                    live_ledger,
                    opts.include_cloud,
                    opts.summarize_small,
                );
                let app_prog = app.clone();
                run_full_scan_with_live(
                    &canonical,
                    &opts,
                    move |p| {
                        let _ = app_prog.emit("disk-map://scan-progress", &p);
                    },
                    live_cb,
                )?
            }
        } else {
            let root_str = canonical.display().to_string();
            let live_ledger = get_or_probe_ledger(&root_str, &ledger_cache, false);
            let live_cb = make_live_emitter(
                app.clone(),
                canonical.clone(),
                live_ledger,
                opts.include_cloud,
                opts.summarize_small,
            );
            let app_prog = app.clone();
            run_full_scan_with_live(
                &canonical,
                &opts,
                move |p| {
                    let _ = app_prog.emit("disk-map://scan-progress", &p);
                },
                live_cb,
            )?
        };

        if !snap.cancelled {
            let _ = save_snapshot(&cache_dir, &snap);
        }
        let view = build_view_from_snapshot(&snap, 0, max_depth, &ledger_cache, true);
        *snapshot_arc.lock().unwrap() = Some(snap);
        Ok(view)
    })
    .await
    .map_err(|e| format!("扫描线程异常: {}", e))?
}

#[tauri::command]
async fn refresh_incremental(
    current_node_id: u32,
    max_depth: usize,
    include_cloud: Option<bool>,
    summarize_small: Option<bool>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    let snapshot_arc = Arc::clone(&state.snapshot);
    let ledger_cache = Arc::clone(&state.ledger_cache);
    let cache_dir = state.cache_dir.clone();
    let cancel_guard = ActiveCancelGuard::install(Arc::clone(&state.active_cancel));

    tauri::async_runtime::spawn_blocking(move || {
        let _cancel_guard = cancel_guard;
        let mut snap = {
            let guard = snapshot_arc.lock().unwrap();
            guard
                .clone()
                .ok_or_else(|| "当前没有已加载的扫描结果".to_string())?
        };
        let current_path = snap.node_path(current_node_id);
        let opts = ScanOptions {
            cancel: Some(_cancel_guard.flag()),
            include_cloud: include_cloud.unwrap_or(snap.include_cloud),
            summarize_small: summarize_small.unwrap_or(snap.summarize_small),
            ..ScanOptions::default()
        };
        let live_ledger = get_or_probe_ledger(&snap.root_path, &ledger_cache, false);
        let live_cb = make_live_emitter(
            app.clone(),
            PathBuf::from(&snap.root_path),
            live_ledger,
            opts.include_cloud,
            opts.summarize_small,
        );
        let app_prog = app.clone();
        run_incremental_scan_with_live(
            &mut snap,
            &opts,
            move |p| {
                let _ = app_prog.emit("disk-map://scan-progress", &p);
            },
            live_cb,
        )?;
        if !snap.cancelled {
            let _ = save_snapshot(&cache_dir, &snap);
        }

        let next_id = snap.find_node_by_path(&current_path).unwrap_or(0);
        let view = build_view_from_snapshot(&snap, next_id, max_depth, &ledger_cache, true);
        *snapshot_arc.lock().unwrap() = Some(snap);
        Ok(view)
    })
    .await
    .map_err(|e| format!("增量刷新异常: {}", e))?
}

#[tauri::command]
async fn refresh_full(
    current_node_id: u32,
    max_depth: usize,
    include_cloud: Option<bool>,
    summarize_small: Option<bool>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    let snapshot_arc = Arc::clone(&state.snapshot);
    let ledger_cache = Arc::clone(&state.ledger_cache);
    let cache_dir = state.cache_dir.clone();
    let cancel_guard = ActiveCancelGuard::install(Arc::clone(&state.active_cancel));

    tauri::async_runtime::spawn_blocking(move || {
        let _cancel_guard = cancel_guard;
        let (root_path, current_path, prev_include_cloud, prev_summarize_small) = {
            let guard = snapshot_arc.lock().unwrap();
            let snap = guard
                .as_ref()
                .ok_or_else(|| "当前没有已加载的扫描结果".to_string())?;
            (
                snap.root_path.clone(),
                snap.node_path(current_node_id),
                snap.include_cloud,
                snap.summarize_small,
            )
        };
        let opts = ScanOptions {
            cancel: Some(_cancel_guard.flag()),
            include_cloud: include_cloud.unwrap_or(prev_include_cloud),
            summarize_small: summarize_small.unwrap_or(prev_summarize_small),
            ..ScanOptions::default()
        };
        let live_ledger = get_or_probe_ledger(&root_path, &ledger_cache, false);
        let live_cb = make_live_emitter(
            app.clone(),
            PathBuf::from(&root_path),
            live_ledger,
            opts.include_cloud,
            opts.summarize_small,
        );
        let app_prog = app.clone();
        let snap = run_full_scan_with_live(
            Path::new(&root_path),
            &opts,
            move |p| {
                let _ = app_prog.emit("disk-map://scan-progress", &p);
            },
            live_cb,
        )?;
        if !snap.cancelled {
            let _ = save_snapshot(&cache_dir, &snap);
        }

        let next_id = snap.find_node_by_path(&current_path).unwrap_or(0);
        let view = build_view_from_snapshot(&snap, next_id, max_depth, &ledger_cache, true);
        *snapshot_arc.lock().unwrap() = Some(snap);
        Ok(view)
    })
    .await
    .map_err(|e| format!("全量刷新异常: {}", e))?
}

#[tauri::command]
async fn refresh_directory(
    path: String,
    current_node_id: u32,
    max_depth: usize,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    let snapshot_arc = Arc::clone(&state.snapshot);
    let ledger_cache = Arc::clone(&state.ledger_cache);
    let cache_dir = state.cache_dir.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let mut snap = {
            let guard = snapshot_arc.lock().unwrap();
            guard
                .clone()
                .ok_or_else(|| "当前没有已加载的扫描结果".to_string())?
        };
        let current_path = snap.node_path(current_node_id);
        refresh_subtree(&mut snap, Path::new(&path))?;
        if !snap.cancelled {
            let _ = save_snapshot(&cache_dir, &snap);
        }

        let next_id = snap.find_node_by_path(&current_path).unwrap_or(0);
        let view = build_view_from_snapshot(&snap, next_id, max_depth, &ledger_cache, true);
        *snapshot_arc.lock().unwrap() = Some(snap);
        Ok(view)
    })
    .await
    .map_err(|e| format!("局部刷新异常: {}", e))?
}

#[tauri::command]
fn get_view(
    node_id: u32,
    max_depth: usize,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    let mut guard = state.snapshot.lock().unwrap();
    let snap = guard
        .as_mut()
        .ok_or_else(|| "尚未扫描任何目录".to_string())?;
    if snap
        .nodes
        .get(node_id as usize)
        .map(|n| n.alive && n.fast_summarized)
        .unwrap_or(false)
    {
        let expanded = expand_node_subtree(snap, node_id)?;
        if expanded && !snap.cancelled {
            let _ = save_snapshot(&state.cache_dir, snap);
        }
    }
    Ok(build_view_from_snapshot(
        snap,
        node_id,
        max_depth,
        &state.ledger_cache,
        false,
    ))
}

#[tauri::command]
fn expand_directory(
    node_id: u32,
    max_depth: usize,
    current_node_id: Option<u32>,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    let mut guard = state.snapshot.lock().unwrap();
    let snap = guard
        .as_mut()
        .ok_or_else(|| "尚未扫描任何目录".to_string())?;
    let expanded = expand_node_subtree(snap, node_id)?;
    if expanded && !snap.cancelled {
        let _ = save_snapshot(&state.cache_dir, snap);
    }
    let view_id = current_node_id.unwrap_or(node_id);
    Ok(build_view_from_snapshot(
        snap,
        view_id,
        max_depth,
        &state.ledger_cache,
        false,
    ))
}

#[tauri::command]
fn get_access_errors(state: State<'_, AppState>) -> Result<Vec<AccessError>, String> {
    let guard = state.snapshot.lock().unwrap();
    let snap = guard
        .as_ref()
        .ok_or_else(|| "尚未扫描任何目录".to_string())?;
    Ok(snap.errors.clone())
}

#[tauri::command]
fn get_node_culprits(
    node_id: u32,
    state: State<'_, AppState>,
) -> Result<Vec<DeepCulprit>, String> {
    let guard = state.snapshot.lock().unwrap();
    let snap = guard
        .as_ref()
        .ok_or_else(|| "尚未扫描任何目录".to_string())?;
    Ok(snap.collect_deep_culprits(node_id, 6))
}

#[tauri::command]
fn cancel_scan(state: State<'_, AppState>) -> bool {
    let guard = state.active_cancel.lock().unwrap();
    if let Some(ref flag) = *guard {
        flag.store(true, Ordering::Relaxed);
        true
    } else {
        false
    }
}

#[tauri::command]
fn search_nodes(
    query: String,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<SearchResult>, String> {
    let guard = state.snapshot.lock().unwrap();
    let snap = guard
        .as_ref()
        .ok_or_else(|| "尚未扫描任何目录".to_string())?;
    Ok(snap.search_nodes(&query, limit.unwrap_or(50)))
}

#[tauri::command]
fn reveal_path(path: String) -> Result<(), String> {
    reveal_in_finder(Path::new(&path))
}

#[tauri::command]
async fn trash_path(
    path: String,
    current_node_id: u32,
    max_depth: usize,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    let snapshot_arc = Arc::clone(&state.snapshot);
    let ledger_cache = Arc::clone(&state.ledger_cache);
    let cache_dir = state.cache_dir.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let target = PathBuf::from(&path);
        move_to_trash(&target)?;

        let mut snap = {
            let guard = snapshot_arc.lock().unwrap();
            guard
                .clone()
                .ok_or_else(|| "当前没有已加载的扫描结果".to_string())?
        };
        let current_path = snap.node_path(current_node_id);
        apply_path_removed(&mut snap, &target);
        if !snap.cancelled {
            let _ = save_snapshot(&cache_dir, &snap);
        }

        let next_id = snap.find_node_by_path(&current_path).unwrap_or(0);
        let view = build_view_from_snapshot(&snap, next_id, max_depth, &ledger_cache, true);
        *snapshot_arc.lock().unwrap() = Some(snap);
        Ok(view)
    })
    .await
    .map_err(|e| format!("移到废纸篓失败: {}", e))?
}

#[tauri::command]
async fn inspect_trash_target(path: String) -> Result<TrashPreflight, String> {
    tauri::async_runtime::spawn_blocking(move || {
        disk_map_core::inspect_trash_target(Path::new(&path))
    })
    .await
    .map_err(|e| format!("删除预检线程异常: {}", e))?
}

#[tauri::command]
fn export_offline_html(
    current_node_id: u32,
    max_depth: usize,
    locale: String,
    output_path: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let view = {
        let guard = state.snapshot.lock().unwrap();
        let snap = guard
            .as_ref()
            .ok_or_else(|| "尚未扫描任何目录".to_string())?;
        build_view_from_snapshot(snap, current_node_id, max_depth, &state.ledger_cache, false)
    };
    let html = render_offline_html(&view, &locale);
    std::fs::write(&output_path, html).map_err(|e| format!("写入 HTML 快照失败: {}", e))?;
    Ok(output_path)
}

#[tauri::command]
fn open_fda_settings() -> Result<(), String> {
    open_full_disk_access_settings()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            snapshot: Arc::new(Mutex::new(None)),
            cache_dir: default_cache_dir(),
            active_cancel: Arc::new(Mutex::new(None)),
            ledger_cache: Arc::new(Mutex::new(None)),
        })
        .invoke_handler(tauri::generate_handler![
            default_root,
            open_root,
            refresh_incremental,
            refresh_full,
            refresh_directory,
            get_view,
            expand_directory,
            get_access_errors,
            get_node_culprits,
            cancel_scan,
            search_nodes,
            reveal_path,
            inspect_trash_target,
            trash_path,
            export_offline_html,
            open_fda_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running Disk Map");
}
