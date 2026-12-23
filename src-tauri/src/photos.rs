use super::*;
use arboard::{Clipboard, ImageData};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{DynamicImage, ImageFormat, ImageReader};
use std::io::{Cursor, Write};

const MAX: u64 = 32 * 1024 * 1024;
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct Photo {
    #[serde(default)]
    id: String,
    #[serde(default)]
    filename: String,
    ext: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    created_at: i64,
    // 只在草稿和便携导入时传输原图，写 JSON 前取出。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data: Option<String>,
}
fn format(ext: &str) -> Result<ImageFormat, String> {
    match ext {
        "png" => Ok(ImageFormat::Png),
        "jpg" | "jpeg" => Ok(ImageFormat::Jpeg),
        "webp" => Ok(ImageFormat::WebP),
        "bmp" => Ok(ImageFormat::Bmp),
        "gif" => Ok(ImageFormat::Gif),
        _ => Err("不支持这种图片格式，请转换为常用格式".into()),
    }
}
fn decode(bytes: &[u8], ext: &str) -> Result<DynamicImage, String> {
    if bytes.len() as u64 > MAX {
        return Err("单张图片不能超过 32 兆".into());
    }
    let fmt = format(ext)?;
    if image::guess_format(bytes).ok() != Some(fmt) {
        return Err("图片类型与文件内容不符".into());
    }
    let reader = || ImageReader::with_format(Cursor::new(bytes), fmt);
    let (w, h) = reader().into_dimensions().map_err(|_| "图片尺寸无效")?;
    if w as u64 * h as u64 > 40000000 {
        return Err("图片超过 4000 万像素，请先缩小".into());
    }
    reader().decode().map_err(|_| "图片损坏或无法解码".into())
}
fn png(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|_| "编码图片失败")?;
    Ok(buf.into_inner())
}
fn checked(dir: &Path, p: &Photo) -> Result<PathBuf, String> {
    format(&p.ext)?;
    if !p.id.starts_with("img_")
        || p.id.len() < 5
        || !p.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || p.filename != format!("{}.{}", p.id, p.ext)
    {
        return Err("图片文件名无效".into());
    }
    let parent = dir.parent().ok_or("无效目录")?;
    let folder = parent.join("images");
    fs::create_dir_all(&folder).map_err(|_| "无法创建图片目录".to_owned())?;
    let path = folder.join(&p.filename);
    if folder.canonicalize().map_err(|_| "无法核实图片位置")?
        != parent
            .canonicalize()
            .map_err(|_| "无法核实程序位置")?
            .join("images")
        || path.is_symlink()
    {
        return Err("禁止访问外部图片路径".into());
    }
    Ok(path)
}
fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let meta = path.metadata().map_err(|_| "找不到图片")?;
    if !meta.is_file() || meta.len() > MAX {
        return Err("请选择 32 兆 以内的图片文件".into());
    }
    fs::read(path).map_err(|_| "无法读取图片".into())
}
fn store(dir: &Path, p: &mut Photo, created: &mut Vec<PathBuf>) -> Result<(), String> {
    if p.id.starts_with("shot_") || p.data.is_some() {
        let bytes = if let Some(token)=p.id.strip_prefix("shot_"){capture::pending(token)?}
          else{STANDARD.decode(p.data.take().unwrap()).map_err(|_|"图片数据有误")?};
        decode(&bytes, &p.ext)?;
        p.id = format!("img_{}", uuid::Uuid::new_v4().simple());
        p.filename = format!("{}.{}", p.id, p.ext);
        p.size = bytes.len() as u64;
        p.created_at = chrono::Utc::now().timestamp_millis();
        let path = checked(dir, p)?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| "无法创建图片文件".to_owned())?;
        created.push(path);
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| "无法保存图片".to_owned())?;
    } else if !checked(dir, p)?.is_file() {
        return Err("原图不存在，请移除缺失的图片".into());
    }
    Ok(())
}
// 若有文件损坏或读取失败，宁可保留附件。
fn prune(dir: &Path, old: Vec<Photo>) -> Option<()> {
    if old.is_empty() {
        return Some(());
    }
    let mut used = std::collections::HashSet::new();
    for item in fs::read_dir(dir).ok()? {
        let path = item.ok()?.path();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            continue;
        }
        let b: Bookmark = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        for p in b.images {
            used.insert(p.filename.to_ascii_lowercase());
        }
    }
    for p in old {
        if !used.contains(&p.filename.to_ascii_lowercase()) {
            if let Ok(path) = checked(dir, &p) {
                let _ = fs::remove_file(path);
            }
        }
    }
    Some(())
}
fn previous(dir: &Path, id: &str) -> Result<Vec<Photo>, String> {
    let path = bookmark_path(dir, id)?;
    if !path.exists() {
        return Ok(vec![]);
    }
    let b: Bookmark = serde_json::from_slice(&fs::read(path).map_err(|_| "无法读取书签".to_owned())?)
        .map_err(|_| "原卡片无法读取，已阻止覆盖")?;
    Ok(b.images)
}
pub(super) fn save(dir: &Path, mut b: Bookmark) -> Result<(), String> {
    let old = previous(dir, &b.id)?;
    let mut created = vec![];
    let res = b
        .images
        .iter_mut()
        .try_for_each(|p| store(dir, p, &mut created))
        .and_then(|_| write_bookmark(dir, &b));
    if res.is_err() {
        for path in created {
            let _ = fs::remove_file(path);
        }
    } else {
        prune(dir, old);
    }
    res
}
pub(super) fn delete(dir: &Path, id: &str) -> Result<(), String> {
    let old = previous(dir, id)?;
    fs::remove_file(bookmark_path(dir, id)?).map_err(|_| "无法删除书签".to_owned())?;
    prune(dir, old);
    Ok(())
}

#[tauri::command]
pub(super) async fn read_photo(photo: Photo, thumb: bool) -> Result<String, String> {
    let bytes = read_file(&checked(&data_directory(), &photo)?)?;
    let img = decode(&bytes, &photo.ext)?;
    if thumb {
        Ok(STANDARD.encode(png(&img.thumbnail(660, 400))?))
    } else {
        Ok(STANDARD.encode(bytes))
    }
}
fn draft(bytes: Vec<u8>, ext: String) -> Result<Photo, String> {
    decode(&bytes, &ext)?;
    Ok(Photo {
        data: Some(STANDARD.encode(bytes)),
        ext,
        ..Default::default()
    })
}
#[tauri::command]
pub(super) async fn load_files(paths: Vec<PathBuf>) -> Result<Vec<Photo>, String> {
    paths
        .iter()
        .map(|p| {
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            format(&ext)?;
            draft(read_file(p)?, ext)
        })
        .collect()
}
fn clipboard() -> Result<Clipboard, String> {
    Clipboard::new().map_err(|_| "剪贴板忙，请重试".into())
}
#[tauri::command]
pub(super) async fn clipboard_photos(files: bool) -> Result<Vec<Photo>, String> {
    let mut clip = clipboard()?;
    if files {
        if let Ok(paths) = clip.get().file_list() {
            drop(clip);
            return load_files(paths).await;
        }
    }
    let im = clip.get_image().map_err(|_| "剪贴板中没有图片")?;
    let rgba = image::RgbaImage::from_raw(im.width as u32, im.height as u32, im.bytes.into_owned())
        .ok_or("无效位图")?;
    Ok(vec![draft(
        png(&DynamicImage::ImageRgba8(rgba))?,
        "png".into(),
    )?])
}
#[tauri::command]
pub(super) async fn copy_photo(photo: Photo) -> Result<(), String> {
    let img = decode(
        &read_file(&checked(&data_directory(), &photo)?)?,
        &photo.ext,
    )?
    .into_rgba8();
    clipboard()?
        .set_image(ImageData {
            width: img.width() as usize,
            height: img.height() as usize,
            bytes: img.into_raw().into(),
        })
        .map_err(|_| "无法复制图片，请重试".into())
}
#[tauri::command]
pub(super) fn copy_text(text: String) -> Result<(), String> {
    clipboard()?
        .set_text(text)
        .map_err(|_| "无法复制文字，请重试".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_and_shared_attachments() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let d = root.join("bookmarks");
        let raw = r#"{"id":"a","title":"test","content":"old","updatedAt":0}"#;
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("a.json"), raw).unwrap();
        let mut a = read_bookmarks(&d).unwrap().pop().unwrap();
        assert_eq!(fs::read_to_string(d.join("a.json")).unwrap(), raw);
        assert!(a.images.is_empty());
        a.content.clear();
        a.images
            .push(draft(png(&DynamicImage::new_rgb8(4, 2)).unwrap(), "png".into()).unwrap());
        assert!(valid(&a));
        save(&d, a).unwrap();
        let mut b = read_bookmarks(&d).unwrap().pop().unwrap();
        let path = checked(&d, &b.images[0]).unwrap();
        assert!(path.exists() && b.images[0].data.is_none());
        b.id = "b".into();
        save(&d, b.clone()).unwrap();
        delete(&d, "a").unwrap();
        assert!(path.exists());
        b.images.clear();
        b.note = "memo".into();
        save(&d, b).unwrap();
        assert!(!path.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn reject_traversal_and_invalid_clipboard() {
        for id in [
            "..",
            "img_../bad",
            "img_C:ads",
            "img_a\\..\\other",
            "img_../",
            "img_a/b",
        ] {
            let p = Photo {
                id: id.into(),
                ext: "png".into(),
                filename: format!("{id}.png"),
                ..Default::default()
            };
            assert!(checked(Path::new("x/bookmarks"), &p).is_err())
        }
        assert!(draft(vec![0; 80], "png".into()).is_err());
        assert!(draft(vec![], "exe".into()).is_err());
    }
}
