use disk_map_core::{
    apply_path_removed, default_cache_dir, expand_directory, load_snapshot, measure_volume,
    move_to_trash, open_full_disk_access_settings, refresh_subtree, reveal_in_finder,
    run_full_scan, run_incremental_scan, save_snapshot, AccessError, DeepCulprit, ScanOptions,
    ScanSnapshot, ViewPayload,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};

struct AppState {
    snapshot: Arc<Mutex<Option<ScanSnapshot>>>,
    cache_dir: PathBuf,
}

fn build_view_from_snapshot(snap: &ScanSnapshot, node_id: u32, max_depth: usize) -> ViewPayload {
    let root = &snap.nodes[0];
    let vol = measure_volume(
        Path::new(&snap.root_path),
        root.total_allocated_bytes,
        !snap.errors.is_empty(),
    );
    snap.build_view(node_id, max_depth, vol)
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
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    let snapshot_arc = Arc::clone(&state.snapshot);
    let cache_dir = state.cache_dir.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let target = PathBuf::from(&path);
        let canonical = std::fs::canonicalize(&target).unwrap_or(target);
        let opts = ScanOptions::default();

        let snap = if !force_full {
            if let Some(mut cached) = load_snapshot(&cache_dir, &canonical) {
                // Immediately emit the cached snapshot so UI renders in <50ms.
                let cached_view = build_view_from_snapshot(&cached, 0, max_depth);
                let _ = app.emit("disk-map://cached-view", &cached_view);

                let app_prog = app.clone();
                run_incremental_scan(&mut cached, &opts, move |p| {
                    let _ = app_prog.emit("disk-map://scan-progress", &p);
                })?;
                cached
            } else {
                let app_prog = app.clone();
                run_full_scan(&canonical, &opts, move |p| {
                    let _ = app_prog.emit("disk-map://scan-progress", &p);
                })?
            }
        } else {
            let app_prog = app.clone();
            run_full_scan(&canonical, &opts, move |p| {
                let _ = app_prog.emit("disk-map://scan-progress", &p);
            })?
        };

        let _ = save_snapshot(&cache_dir, &snap);
        let view = build_view_from_snapshot(&snap, 0, max_depth);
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
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    let snapshot_arc = Arc::clone(&state.snapshot);
    let cache_dir = state.cache_dir.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let mut snap = {
            let guard = snapshot_arc.lock().unwrap();
            guard
                .clone()
                .ok_or_else(|| "当前没有已加载的扫描结果".to_string())?
        };
        let current_path = snap.node_path(current_node_id);
        let opts = ScanOptions::default();
        let app_prog = app.clone();
        run_incremental_scan(&mut snap, &opts, move |p| {
            let _ = app_prog.emit("disk-map://scan-progress", &p);
        })?;
        let _ = save_snapshot(&cache_dir, &snap);

        let next_id = snap.find_node_by_path(&current_path).unwrap_or(0);
        let view = build_view_from_snapshot(&snap, next_id, max_depth);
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
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ViewPayload, String> {
    let snapshot_arc = Arc::clone(&state.snapshot);
    let cache_dir = state.cache_dir.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let (root_path, current_path) = {
            let guard = snapshot_arc.lock().unwrap();
            let snap = guard
                .as_ref()
                .ok_or_else(|| "当前没有已加载的扫描结果".to_string())?;
            (snap.root_path.clone(), snap.node_path(current_node_id))
        };
        let opts = ScanOptions::default();
        let app_prog = app.clone();
        let snap = run_full_scan(Path::new(&root_path), &opts, move |p| {
            let _ = app_prog.emit("disk-map://scan-progress", &p);
        })?;
        let _ = save_snapshot(&cache_dir, &snap);

        let next_id = snap.find_node_by_path(&current_path).unwrap_or(0);
        let view = build_view_from_snapshot(&snap, next_id, max_depth);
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
        let _ = save_snapshot(&cache_dir, &snap);

        let next_id = snap.find_node_by_path(&current_path).unwrap_or(0);
        let view = build_view_from_snapshot(&snap, next_id, max_depth);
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
    let snapshot_arc = Arc::clone(&state.snapshot);
    let cache_dir = state.cache_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut snap = {
            let guard = snapshot_arc.lock().unwrap();
            let snap = guard
                .as_ref()
                .ok_or_else(|| "尚未扫描任何目录".to_string())?;
            if !snap
                .nodes
                .get(node_id as usize)
                .is_some_and(|node| node.summary.is_some())
            {
                return Ok(build_view_from_snapshot(snap, node_id, max_depth));
            }
            snap.clone()
        };
        expand_directory(&mut snap, node_id)?;
        save_snapshot(&cache_dir, &snap)?;
        let view = build_view_from_snapshot(&snap, node_id, max_depth);
        *snapshot_arc.lock().unwrap() = Some(snap);
        Ok(view)
    })
    .await
    .map_err(|e| format!("打开目录异常: {}", e))?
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
        let _ = save_snapshot(&cache_dir, &snap);

        let next_id = snap.find_node_by_path(&current_path).unwrap_or(0);
        let view = build_view_from_snapshot(&snap, next_id, max_depth);
        *snapshot_arc.lock().unwrap() = Some(snap);
        Ok(view)
    })
    .await
    .map_err(|e| format!("移到废纸篓失败: {}", e))?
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
        })
        .invoke_handler(tauri::generate_handler![
            default_root,
            open_root,
            refresh_incremental,
            refresh_full,
            refresh_directory,
            get_view,
            get_access_errors,
            get_node_culprits,
            reveal_path,
            trash_path,
            open_fda_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running Disk Map");
}
