use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{Manager, State};

const MAX_TITLE_LENGTH: usize = 100;
const MAX_CONTENT_LENGTH: usize = 100_000;
const MAX_NOTE_LENGTH: usize = 100_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Bookmark {
    id: String,
    title: String,
    content: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    note: String,
    #[serde(rename = "updatedAt")]
    updated_at: i64,
}

struct AppState {
    data_dir: Mutex<PathBuf>,
    window_pinned: Mutex<bool>,
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn normalize(bookmark: &mut Bookmark) {
    if bookmark.category.trim().is_empty() {
        bookmark.category = "通用".to_string();
    }
}

fn valid(bookmark: &Bookmark) -> bool {
    is_safe_id(&bookmark.id)
        && !bookmark.title.trim().is_empty()
        && !bookmark.content.trim().is_empty()
        && bookmark.title.chars().count() <= MAX_TITLE_LENGTH
        && bookmark.content.chars().count() <= MAX_CONTENT_LENGTH
        && bookmark.note.chars().count() <= MAX_NOTE_LENGTH
}

fn bookmark_path(data_dir: &Path, id: &str) -> Result<PathBuf, String> {
    if !is_safe_id(id) {
        return Err("书签 ID 无效".to_string());
    }
    Ok(data_dir.join(format!("{id}.json")))
}

fn legacy_path(data_dir: &Path) -> PathBuf {
    data_dir.parent().unwrap_or(data_dir).join("bookmarks.json")
}

fn write_bookmark(data_dir: &Path, bookmark: &Bookmark) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
    let target = bookmark_path(data_dir, &bookmark.id)?;
    let temporary = target.with_extension("json.tmp");
    let content = serde_json::to_string_pretty(bookmark).map_err(|error| error.to_string())? + "\n";
    fs::write(&temporary, content).map_err(|error| error.to_string())?;
    if target.exists() {
        fs::remove_file(&target).map_err(|error| error.to_string())?;
    }
    fs::rename(&temporary, &target).map_err(|error| error.to_string())
}

fn legacy_bookmarks(data_dir: &Path) -> Vec<Bookmark> {
    fs::read_to_string(legacy_path(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<Bookmark>>(&text).ok())
        .unwrap_or_default()
}

fn read_bookmarks(data_dir: &Path) -> Result<Vec<Bookmark>, String> {
    fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
    let mut files = fs::read_dir(data_dir)
        .map_err(|error| error.to_string())?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
        .collect::<Vec<_>>();

    if files.is_empty() {
        for mut bookmark in legacy_bookmarks(data_dir) {
            normalize(&mut bookmark);
            if valid(&bookmark) {
                write_bookmark(data_dir, &bookmark)?;
            }
        }
        files = fs::read_dir(data_dir)
            .map_err(|error| error.to_string())?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
            .collect();
    }

    let mut bookmarks = files
        .into_iter()
        .filter_map(|path| fs::read_to_string(path).ok())
        .filter_map(|text| serde_json::from_str::<Bookmark>(&text).ok())
        .filter(|bookmark| valid(bookmark))
        .collect::<Vec<_>>();
    bookmarks.iter_mut().for_each(normalize);
    bookmarks.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
    Ok(bookmarks)
}

fn data_directory() -> PathBuf {
    if let Ok(path) = std::env::var("CODE_BOOKMARKS_DATA_DIR") {
        return PathBuf::from(path);
    }
    if cfg!(debug_assertions) {
        return PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("bookmarks");
    }
    if let Ok(executable) = std::env::current_exe() {
        if let Some(parent) = executable.parent() {
            return parent.join("bookmarks");
        }
    }
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Code-Bookmark")
        .join("bookmarks")
}

#[tauri::command]
fn load_bookmarks(state: State<'_, AppState>) -> Result<Vec<Bookmark>, String> {
    read_bookmarks(&state.data_dir.lock().map_err(|_| "数据目录锁定失败")?)
}

#[tauri::command]
fn save_bookmark(state: State<'_, AppState>, mut bookmark: Bookmark) -> Result<(), String> {
    normalize(&mut bookmark);
    if !valid(&bookmark) {
        return Err("书签内容无效".to_string());
    }
    write_bookmark(&state.data_dir.lock().map_err(|_| "数据目录锁定失败")?, &bookmark)
}

#[tauri::command]
fn replace_bookmarks(state: State<'_, AppState>, mut bookmarks: Vec<Bookmark>) -> Result<(), String> {
    let data_dir = state.data_dir.lock().map_err(|_| "数据目录锁定失败")?;
    let mut keep = std::collections::HashSet::new();
    for bookmark in &mut bookmarks {
        normalize(bookmark);
        if !valid(bookmark) {
            return Err("导入的书签内容无效".to_string());
        }
        keep.insert(format!("{}.json", bookmark.id));
        write_bookmark(&data_dir, bookmark)?;
    }
    if data_dir.exists() {
        for entry in fs::read_dir(&*data_dir).map_err(|error| error.to_string())?.filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) == Some("json")
                && !keep.contains(&entry.file_name().to_string_lossy().to_string())
            {
                fs::remove_file(path).map_err(|error| error.to_string())?;
            }
        }
    }
    Ok(())
}

#[tauri::command]
fn delete_bookmark(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let target = bookmark_path(&state.data_dir.lock().map_err(|_| "数据目录锁定失败")?, &id)?;
    if !target.exists() {
        return Err("书签文件不存在".to_string());
    }
    fs::remove_file(target).map_err(|error| error.to_string())
}

#[tauri::command]
fn get_always_on_top(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(*state.window_pinned.lock().map_err(|_| "窗口状态锁定失败")?)
}

#[tauri::command]
fn set_always_on_top(app: tauri::AppHandle, state: State<'_, AppState>, value: bool) -> Result<bool, String> {
    let window = app.get_webview_window("main").ok_or("主窗口不存在")?;
    window.set_always_on_top(value).map_err(|error| error.to_string())?;
    *state.window_pinned.lock().map_err(|_| "窗口状态锁定失败")? = value;
    Ok(value)
}

pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            data_dir: Mutex::new(data_directory()),
            window_pinned: Mutex::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            load_bookmarks,
            save_bookmark,
            replace_bookmarks,
            delete_bookmark,
            get_always_on_top,
            set_always_on_top
        ])
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("启动代码书签失败");
}
