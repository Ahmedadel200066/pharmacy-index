#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Temporary test UI for Index. Deliberately plain: the real design comes when
//! Ahmed sends his visual reference. Everything here talks to index-core.

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::Manager;

struct AppState {
    db: PathBuf,
    /// When the snapshot in use was built, so the UI can show its age.
    built_at: String,
    source: String,
}

fn resolve_db(app: &tauri::AppHandle) -> Result<(PathBuf, String, String), String> {
    // 1) a snapshot next to the executable (the release ships one)
    // 2) the app data dir (copied there on first run, writable for deltas)
    // 3) the dev workspace copy
    let mut candidates: Vec<PathBuf> = Vec::new();
    // Android (and any bundled build): the snapshot ships as a Tauri resource.
    if let Ok(res) = app.path().resource_dir() {
        candidates.push(res.join("snapshot.db"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("snapshot.db"));
        }
    }
    if let Ok(data) = app.path().app_data_dir() {
        let _ = std::fs::create_dir_all(&data);
        candidates.push(data.join("snapshot.db"));
    }
    candidates.push(PathBuf::from("data/snapshot.db"));

    for path in candidates {
        if path.exists() {
            let built_at = index_core::stats(&path)
                .map(|s| s.built_at)
                .unwrap_or_else(|_| "unknown".into());
            let source = index_core::stats(&path)
                .map(|s| s.sources)
                .unwrap_or_else(|_| "unknown".into());
            return Ok((path, built_at, source));
        }
    }
    Err("snapshot.db not found next to the app or in the data folder".into())
}

#[tauri::command]
fn search(state: tauri::State<Mutex<AppState>>, query: String, limit: usize) -> Result<Vec<index_core::Drug>, String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    index_core::search(&st.db, &query, limit).map_err(|e| e.to_string())
}

#[tauri::command]
fn similars(state: tauri::State<Mutex<AppState>>, id: i64, limit: usize) -> Result<Vec<index_core::Drug>, String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    index_core::similars(&st.db, id, limit).map_err(|e| e.to_string())
}

#[tauri::command]
fn info(state: tauri::State<Mutex<AppState>>) -> Result<serde_json::Value, String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    let stats = index_core::stats(&st.db).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({
        "built_at": st.built_at,
        "source": st.source,
        "db_path": st.db.to_string_lossy(),
        "stats": stats,
        "mode": "offline",
    }))
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            match resolve_db(&handle) {
                Ok((db, built_at, source)) => {
                    app.manage(Mutex::new(AppState { db, built_at, source }));
                }
                Err(err) => {
                    eprintln!("index: {err}");
                    app.manage(Mutex::new(AppState {
                        db: PathBuf::from("data/snapshot.db"),
                        built_at: "missing".into(),
                        source: err,
                    }));
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![search, similars, info])
        .run(tauri::generate_context!())
        .expect("error while running Index");
}
