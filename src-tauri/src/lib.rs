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
    #[serde(default)]
    content: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    note: String,
    #[serde(rename = "updatedAt")]
    updated_at: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    images: Vec<photos::Photo>,
    #[serde(flatten)]
    extra: std::collections::BTreeMap<String, serde_json::Value>,
}

struct AppState {
    data_dir: Mutex<PathBuf>,
    window_pinned: Mutex<bool>,
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn normalize(bookmark: &mut Bookmark) {
    if bookmark.category.trim().is_empty() {
        bookmark.category = "通用".to_string();
    }
}

fn valid(bookmark: &Bookmark) -> bool {
    is_safe_id(&bookmark.id)
        && !bookmark.title.trim().is_empty()
        && (!bookmark.content.trim().is_empty()
            || !bookmark.note.trim().is_empty()
            || !bookmark.images.is_empty())
        && bookmark.title.chars().count() <= MAX_TITLE_LENGTH
        && bookmark.content.chars().count() <= MAX_CONTENT_LENGTH
        && bookmark.note.chars().count() <= MAX_NOTE_LENGTH
}

fn bookmark_path(data_dir: &Path, id: &str) -> Result<PathBuf, String> {
    if !is_safe_id(id) {
        return Err("书签编号 无效".to_string());
    }
    Ok(data_dir.join(format!("{id}.json")))
}

fn legacy_path(data_dir: &Path) -> PathBuf {
    data_dir.parent().unwrap_or(data_dir).join("bookmarks.json")
}

fn write_bookmark(data_dir: &Path, bookmark: &Bookmark) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|_| "无法创建书签目录".to_owned())?;
    let target = bookmark_path(data_dir, &bookmark.id)?;
    let temporary = target.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let content = serde_json::to_string_pretty(bookmark).map_err(|_| "无法整理书签内容".to_owned())? + "\n";
    fs::write(&temporary, content).map_err(|_| "无法写入书签，请检查磁盘空间".to_owned())?;
    fs::rename(&temporary, &target).map_err(|_| "无法保存书签，请检查文件权限".to_owned())
}

fn legacy_bookmarks(data_dir: &Path) -> Vec<Bookmark> {
    fs::read_to_string(legacy_path(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<Bookmark>>(&text).ok())
        .unwrap_or_default()
}

fn read_bookmarks(data_dir: &Path) -> Result<Vec<Bookmark>, String> {
    fs::create_dir_all(data_dir).map_err(|_| "无法创建书签目录".to_owned())?;
    let mut files = fs::read_dir(data_dir)
        .map_err(|_| "无法读取书签目录".to_owned())?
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
            .map_err(|_| "无法读取书签目录".to_owned())?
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
        return PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("bookmarks");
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
    let dir = state.data_dir.lock().map_err(|_| "数据目录锁定失败")?;
    photos::save(&dir, bookmark)
}

#[tauri::command]
fn delete_bookmark(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let dir = state.data_dir.lock().map_err(|_| "数据目录锁定失败")?;
    photos::delete(&dir, &id)
}

#[tauri::command]
fn get_always_on_top(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(*state.window_pinned.lock().map_err(|_| "窗口状态锁定失败")?)
}

#[tauri::command]
fn set_always_on_top(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    value: bool,
) -> Result<bool, String> {
    let window = app.get_webview_window("main").ok_or("主窗口不存在")?;
    window
        .set_always_on_top(value)
        .map_err(|_| "设置窗口置顶失败".to_owned())?;
    *state.window_pinned.lock().map_err(|_| "窗口状态锁定失败")? = value;
    Ok(value)
}

mod capture;
mod vision;
mod photos;
mod recorder;
mod update;

pub fn run() {
    tauri::Builder::default()
        .manage(capture::Shots::default())
        .manage(recorder::Recorder::default())
        .manage(AppState {
            data_dir: Mutex::new(data_directory()),
            window_pinned: Mutex::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            recorder::recording_status,
            recorder::audio_devices,
            recorder::recording_start,
            recorder::recording_control,
            recorder::recording_list,
            recorder::recording_play,
            recorder::recording_locate,
            recorder::recording_delete,
            load_bookmarks,
            save_bookmark,
            photos::read_photo,
            photos::load_files,
            photos::clipboard_photos,
            photos::copy_photo,
            photos::copy_text,
            capture::screenshot, capture::shot_bytes, capture::reveal, capture::dismiss,
            capture::output, capture::scroll_shot, capture::pin_control, capture::forget_shot,
            vision::preferences, vision::translate,
            update::check_update,
            update::install_update,
            delete_bookmark,
            get_always_on_top,
            set_always_on_top
        ])
        .setup(|app| {
            capture::init(app)?;
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("启动代码书签失败")
        .run(|app, event| {
            if let tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } = &event {
                if label == "main" { app.exit(0); }
                capture::closed(app,label);
            }
            if matches!(event, tauri::RunEvent::Exit) {
                app.state::<recorder::Recorder>().shutdown();
            }
        });
}
