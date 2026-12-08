use disk_map_core::{
    apply_path_removed, build_live_view_payload, default_cache_dir,
    expand_node_subtree_cancellable, load_snapshot, measure_volume_with_ledger,
    open_full_disk_access_settings, probe_physical_ledger, refresh_subtree_cancellable,
    render_offline_html, reveal_in_finder, run_full_scan_with_live, run_incremental_scan_with_live,
    save_snapshot, AccessError, DeepCulprit, LiveScanPreview, PhysicalLedger, ScanOptions,
    ScanSnapshot, SearchResult, TrashPreflight, ViewPayload,
};
use std::collections::HashMap;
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
    delete_previews: Arc<Mutex<HashMap<String, disk_map_core::deletion::DeletePreview>>>,
}

struct ActiveCancelGuard {
    slot: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    flag: Arc<AtomicBool>,
}

impl ActiveCancelGuard {
    fn install(slot: Arc<Mutex<Option<Arc<AtomicBool>>>>) -> Result<Self, String> {
        let flag = Arc::new(AtomicBool::new(false));
        let mut active = slot.lock().unwrap();
        if active.is_some() {
            return Err("已有操作正在进行，请先停止或等待完成".into());
        }
        *active = Some(flag.clone());
        drop(active);
        Ok(Self { slot, flag })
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
    cache_dir: PathBuf,
    snapshot_arc: Arc<Mutex<Option<ScanSnapshot>>>,
) -> impl Fn(LiveScanPreview) + Send + Sync {
    let last_saved = Mutex::new(Instant::now() - Duration::from_secs(2));
    move |preview: LiveScanPreview| {
        let mut last = last_saved.lock().unwrap();
        if last.elapsed() >= Duration::from_secs(1) {
            if let Some(partial) =
                disk_map_core::snapshot::from_live_preview(&preview, include_cloud, summarize_small)
            {
                if save_snapshot(&cache_dir, &partial).is_ok() {
                    *snapshot_arc.lock().unwrap() = Some(partial);
                }
            }
            *last = Instant::now();
        }
        drop(last);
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
    let volume_path = existing_volume_path(Path::new(&snap.root_path));
    let ledger = get_or_probe_ledger(
        &volume_path.to_string_lossy(),
        ledger_cache,
        force_refresh_ledger,
    );

    let root = &snap.nodes[0];
    let has_gaps = !snap.errors.is_empty() || !snap.excluded_paths.is_empty();
    let vol = measure_volume_with_ledger(
        volume_path,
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
    let cancel_guard = ActiveCancelGuard::install(Arc::clone(&state.active_cancel))?;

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
                    cache_dir.clone(),
                    snapshot_arc.clone(),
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
                    cache_dir.clone(),
                    snapshot_arc.clone(),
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
                cache_dir.clone(),
                snapshot_arc.clone(),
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

        save_snapshot(&cache_dir, &snap)?;
        let view = build_view_from_snapshot(&snap, 0, max_depth, &ledger_cache, true);
        write_report(&cache_dir, &snap, &view)?;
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
    let cancel_guard = ActiveCancelGuard::install(Arc::clone(&state.active_cancel))?;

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
            cache_dir.clone(),
            snapshot_arc.clone(),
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
        save_snapshot(&cache_dir, &snap)?;

        let next_id = snap.find_node_by_path(&current_path).unwrap_or(0);
        let view = build_view_from_snapshot(&snap, next_id, max_depth, &ledger_cache, true);
        write_report(&cache_dir, &snap, &view)?;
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
    let cancel_guard = ActiveCancelGuard::install(Arc::clone(&state.active_cancel))?;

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
            cache_dir.clone(),
            snapshot_arc.clone(),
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
        save_snapshot(&cache_dir, &snap)?;

        let next_id = snap.find_node_by_path(&current_path).unwrap_or(0);
        let view = build_view_from_snapshot(&snap, next_id, max_depth, &ledger_cache, true);
        write_report(&cache_dir, &snap, &view)?;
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
    let gate = ActiveCancelGuard::install(state.active_cancel.clone())?;
    let snapshot_arc = Arc::clone(&state.snapshot);
    let ledger_cache = Arc::clone(&state.ledger_cache);
    let cache_dir = state.cache_dir.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let cancel = gate.flag();
        let _gate = gate;
        let mut snap = {
            let guard = snapshot_arc.lock().unwrap();
            guard
                .clone()
                .ok_or_else(|| "当前没有已加载的扫描结果".to_string())?
        };
        let current_path = snap.node_path(current_node_id);
        refresh_subtree_cancellable(&mut snap, Path::new(&path), Some(&cancel))?;
        save_snapshot(&cache_dir, &snap)?;

        let next_id = snap.find_node_by_path(&current_path).unwrap_or(0);
        let view = build_view_from_snapshot(&snap, next_id, max_depth, &ledger_cache, true);
        write_report(&cache_dir, &snap, &view)?;
        *snapshot_arc.lock().unwrap() = Some(snap);
        Ok(view)
    })
    .await
    .map_err(|e| format!("局部刷新异常: {}", e))?
}

#[tauri::command]
async fn get_view(
    node_id: u32,
    max_depth: usize,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    view_with_expansion(node_id, node_id, max_depth, &state).await
}
#[tauri::command]
async fn expand_directory(
    node_id: u32,
    max_depth: usize,
    current_node_id: Option<u32>,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    view_with_expansion(
        node_id,
        current_node_id.unwrap_or(node_id),
        max_depth,
        &state,
    )
    .await
}
async fn view_with_expansion(
    node_id: u32,
    view_id: u32,
    max_depth: usize,
    state: &AppState,
) -> Result<ViewPayload, String> {
    let gate = ActiveCancelGuard::install(state.active_cancel.clone())?;
    let saved = state.snapshot.clone();
    let cache = state.cache_dir.clone();
    let ledger = state.ledger_cache.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cancel = gate.flag();
        let _gate = gate;
        let (root_path, expands) = {
            let guard = saved.lock().unwrap();
            let snap = guard.as_ref().ok_or("尚未加载扫描结果")?;
            (
                snap.root_path.clone(),
                snap.nodes
                    .get(node_id as usize)
                    .is_some_and(|n| n.alive && (n.aggregated || n.fast_summarized)),
            )
        };
        // A ledger probe or subtree scan must not block other commands on the snapshot lock.
        get_or_probe_ledger(
            &existing_volume_path(Path::new(&root_path)).to_string_lossy(),
            &ledger,
            false,
        );
        if expands {
            let mut snap = saved.lock().unwrap().clone().ok_or("尚未加载扫描结果")?;
            if expand_node_subtree_cancellable(&mut snap, node_id, Some(&cancel))? {
                save_snapshot(&cache, &snap)?;
            }
            let view = build_view_from_snapshot(&snap, view_id, max_depth, &ledger, false);
            *saved.lock().unwrap() = Some(snap);
            Ok(view)
        } else {
            let guard = saved.lock().unwrap();
            let snap = guard.as_ref().ok_or("尚未加载扫描结果")?;
            Ok(build_view_from_snapshot(
                snap, view_id, max_depth, &ledger, false,
            ))
        }
    })
    .await
    .map_err(|e| e.to_string())?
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
fn get_node_culprits(node_id: u32, state: State<'_, AppState>) -> Result<Vec<DeepCulprit>, String> {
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

#[derive(serde::Serialize)]
struct ConfirmedPreflight {
    #[serde(flatten)]
    details: TrashPreflight,
    token: String,
}
#[tauri::command]
async fn inspect_trash_target(
    path: String,
    state: State<'_, AppState>,
) -> Result<ConfirmedPreflight, String> {
    let saved = state.snapshot.clone();
    let previews = state.delete_previews.clone();
    tauri::async_runtime::spawn_blocking(move || {
        prepare_trash_target(&saved, &previews, Path::new(&path))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn prepare_trash_target(
    saved: &Mutex<Option<ScanSnapshot>>,
    previews: &Mutex<HashMap<String, disk_map_core::deletion::DeletePreview>>,
    path: &Path,
) -> Result<ConfirmedPreflight, String> {
    // Read-only preflight may overlap a scan or another preflight. Only deletion needs the gate.
    let snapshot = saved.lock().unwrap().clone().ok_or("尚未加载扫描结果")?;
    let preview = disk_map_core::deletion::prepare(&snapshot, path)?;
    let details = TrashPreflight {
        path: preview.path.display().to_string(),
        name: preview.name.clone(),
        is_dir: preview.directory,
        file_count: preview.files,
        allocated_bytes: preview.allocated_bytes,
        logical_bytes: preview.logical_bytes,
        hardlinked_files: preview.hardlinked,
        sparse_files: preview.sparse,
        purpose: disk_map_core::classify_path_purpose(&preview.path),
        active_handles: vec![],
        lsof_checked: true,
        partial_inspection: false,
    };
    let token = preview.token.clone();
    let mut pending = previews.lock().unwrap();
    let now = disk_map_core::macos_scan::unix_now();
    pending.retain(|_, p| now - p.created <= 300);
    if pending.len() >= 16 {
        if let Some(oldest) = pending
            .iter()
            .min_by_key(|(_, p)| p.created)
            .map(|(token, _)| token.clone())
        {
            pending.remove(&oldest);
        }
    }
    pending.insert(token.clone(), preview);
    Ok(ConfirmedPreflight { details, token })
}
#[tauri::command]
async fn trash_path(
    token: String,
    confirmation: String,
    permanent: bool,
    current_node_id: u32,
    max_depth: usize,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    let gate = ActiveCancelGuard::install(state.active_cancel.clone())?;
    let preview = state
        .delete_previews
        .lock()
        .unwrap()
        .remove(&token)
        .ok_or("确认已过期，请重新选择项目")?;
    let saved = state.snapshot.clone();
    let cache = state.cache_dir.clone();
    let ledger = state.ledger_cache.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _gate = gate;
        let mut snapshot = saved.lock().unwrap().clone().ok_or("尚未加载扫描结果")?;
        let focus = snapshot.node_path(current_node_id);
        let before = build_view_from_snapshot(&snapshot, 0, 1, &ledger, false).volume;
        let outcome =
            disk_map_core::deletion::execute(&snapshot, &preview, &confirmation, permanent);
        let removed = std::fs::symlink_metadata(&preview.path)
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        let persist = !cache.starts_with(&preview.path);
        if removed {
            apply_path_removed(&mut snapshot, &preview.path);
        } else if outcome.is_err() {
            let target = snapshot
                .find_node_by_path(&preview.path.to_string_lossy())
                .or_else(|| {
                    preview
                        .path
                        .parent()
                        .and_then(|p| snapshot.find_node_by_path(&p.to_string_lossy()))
                })
                .unwrap_or(0);
            snapshot.nodes[target as usize].self_complete = false;
            snapshot.recompute_to_root(target);
            snapshot.cancelled = true;
        }
        // Publish the actual result before any fallible cache/report writes.
        *saved.lock().unwrap() = Some(snapshot.clone());
        if persist {
            save_snapshot(&cache, &snapshot)?;
        }
        let id = snapshot.find_node_by_path(&focus).unwrap_or(0);
        let view = build_view_from_snapshot(&snapshot, id, max_depth, &ledger, true);
        if persist {
            let folder = cache.join("deletions");
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            let time = disk_map_core::macos_scan::unix_now();
            let record = serde_json::json!({
                "time":time, "path":preview.path, "permanent":permanent, "removed":removed,
                "cached_contribution":preview.allocated_bytes, "before":before,
                "after":view.volume, "ledger":view.ledger, "error":outcome.as_ref().err()
            });
            std::fs::write(
                folder.join(format!("{time}-{}.json", &token[..8])),
                serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            write_report(&cache, &snapshot, &view)?;
        }
        outcome?;
        Ok(view)
    })
    .await
    .map_err(|e| e.to_string())?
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
            snapshot: Arc::new(Mutex::new(disk_map_core::snapshot::load_latest(
                &default_cache_dir(),
            ))),
            cache_dir: default_cache_dir(),
            active_cancel: Arc::new(Mutex::new(None)),
            ledger_cache: Arc::new(Mutex::new(None)),
            delete_previews: Arc::new(Mutex::new(HashMap::new())),
        })
        .invoke_handler(tauri::generate_handler![
            default_root,
            initial_view,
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

fn write_report(cache: &Path, snapshot: &ScanSnapshot, view: &ViewPayload) -> Result<(), String> {
    let root = &snapshot.nodes[0];
    let report = serde_json::json!({"time":disk_map_core::macos_scan::unix_now(),"root":snapshot.root_path,"cancelled":snapshot.cancelled,"complete":root.complete,"allocated_bytes":root.total_allocated_bytes,
        "volume":view.volume,"ledger":view.ledger,"errors":snapshot.errors,"excluded":snapshot.excluded_paths,"note":"Allocated space is not guaranteed reclaimable space; unread ranges remain unknown."});
    let folder = cache.join("reports");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    std::fs::write(
        folder.join("latest.json"),
        serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
#[tauri::command]
async fn initial_view(
    max_depth: usize,
    state: State<'_, AppState>,
) -> Result<Option<ViewPayload>, String> {
    let saved = state.snapshot.clone();
    let ledger = state.ledger_cache.clone();
    tauri::async_runtime::spawn_blocking(move || {
        Ok(saved
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| build_view_from_snapshot(s, 0, max_depth, &ledger, false)))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn existing_volume_path(path: &Path) -> &Path {
    path.ancestors()
        .find(|parent| parent.exists())
        .unwrap_or(Path::new("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_preflights_during_a_scan_keep_both_confirmations() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../target/preflight-tests")
            .join(format!(
                "{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("file"), vec![7; 8192]).unwrap();
        let snapshot =
            disk_map_core::run_full_scan(&path, &ScanOptions::default(), |_| {}).unwrap();
        let path = PathBuf::from(&snapshot.root_path);
        let saved = Mutex::new(Some(snapshot));
        let previews = Mutex::new(HashMap::new());
        let slot = Arc::new(Mutex::new(None));
        let scan = ActiveCancelGuard::install(slot.clone()).unwrap();
        let (first, second) = std::thread::scope(|scope| {
            let one = scope.spawn(|| prepare_trash_target(&saved, &previews, &path));
            let two = scope.spawn(|| prepare_trash_target(&saved, &previews, &path));
            (one.join().unwrap().unwrap(), two.join().unwrap().unwrap())
        });
        assert_ne!(first.token, second.token);
        assert!(ActiveCancelGuard::install(slot.clone()).is_err());
        assert!(Arc::ptr_eq(
            slot.lock().unwrap().as_ref().unwrap(),
            &scan.flag
        ));
        let mut pending = previews.lock().unwrap();
        assert!(pending.remove(&first.token).is_some());
        assert!(pending.remove(&second.token).is_some());
        assert!(pending.remove(&first.token).is_none());
        assert!(path.join("file").exists());
        std::fs::remove_dir_all(&path).unwrap();
    }
}
