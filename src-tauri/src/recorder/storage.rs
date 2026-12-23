use super::{Mode, RATE};
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

pub fn directory() -> Result<PathBuf, String> {
    let data = crate::data_directory();
    let dir = data.parent().ok_or("无法确定录音目录")?.join("recordings");
    if dir == data
        || dir
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
    {
        return Err("录音目录与书签冲突或指向其他位置".into());
    }
    Ok(dir)
}

fn header(bytes: u32) -> [u8; 44] {
    let mut h = *b"RIFF....WAVEfmt \x10\0\0\0\x01\0\x01\0........\x02\0\x10\0data....";
    for (i, v) in [(4, bytes + 36), (24, RATE), (28, RATE * 2), (40, bytes)] {
        h[i..i + 4].copy_from_slice(&v.to_le_bytes());
    }
    h
}
pub struct Wave {
    file: File,
    pub name: String,
    bytes: u32,
    last: u32,
}
impl Wave {
    pub fn create(dir: &Path, mode: Mode) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
        for i in 0..1000 {
            let suffix = if i == 0 {
                String::new()
            } else {
                format!("_{i}")
            };
            let name = format!("录音_{stamp}_{}{suffix}.wav", mode.label());
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(dir.join(&name))
            {
                Ok(mut file) => {
                    file.write_all(&header(0))?;
                    return Ok(Self {
                        file,
                        name,
                        bytes: 0,
                        last: 0,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("重名录音过多"))
    }
    pub fn write(&mut self, block: &[u8]) -> io::Result<()> {
        if self.bytes as u64 + block.len() as u64 > u64::from(u32::MAX) - 44 {
            return Err(io::Error::other("录音已达容量上限，请另起一段"));
        }
        self.file.write_all(block)?;
        self.bytes += block.len() as u32;
        if self.bytes - self.last >= RATE * 2 {
            self.checkpoint()?
        }
        Ok(())
    }
    pub fn checkpoint(&mut self) -> io::Result<()> {
        self.file.rewind()?;
        self.file.write_all(&header(self.bytes))?;
        self.file.seek(SeekFrom::End(0))?;
        self.last = self.bytes;
        self.file.flush()
    }
}
impl Drop for Wave {
    fn drop(&mut self) {
        let _ = self.checkpoint();
    }
}

#[derive(Serialize)]
pub struct Entry {
    pub name: String,
    mode: &'static str,
    created: u64,
    bytes: u64,
    seconds: f64,
}
fn mode_of(name: &str) -> Option<Mode> {
    let mut parts = name.strip_prefix("录音_")?.strip_suffix(".wav")?.split('_');
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|c| c.is_ascii_digit());
    if !digits(parts.next()?, 8) || !digits(parts.next()?, 6) {
        return None;
    }
    let label = parts.next()?;
    if let Some(s) = parts.next() {
        if s.is_empty() || s.len() > 3 || !digits(s, s.len()) || parts.next().is_some() {
            return None;
        }
    }
    [Mode::Both, Mode::System, Mode::Mic]
        .into_iter()
        .find(|m| m.label() == label)
}
fn inspect(dir: &Path, name: &str) -> Option<Entry> {
    let mode = mode_of(name)?;
    let path = dir.join(name);
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() < 44 || meta.len() > u32::MAX as u64 {
        return None;
    }
    let mut h = [0; 44];
    File::open(path).ok()?.read_exact(&mut h).ok()?;
    let bytes = meta.len();
    let size = u32::from_le_bytes(h[40..44].try_into().ok()?);
    if size % 2 != 0 || size as u64 + 44 > bytes || h != header(size) {
        return None;
    }
    let created = meta
        .created()
        .or_else(|_| meta.modified())
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    Some(Entry {
        name: name.into(),
        mode: mode.label(),
        created,
        bytes,
        seconds: size as f64 / (2 * RATE) as f64,
    })
}
pub fn list(dir: &Path, active: &str) -> Result<Vec<Entry>, String> {
    if !dir.exists() {
        return Ok(vec![]);
    }
    let mut entries = fs::read_dir(dir)
        .map_err(|_| "无法读取录音目录".to_owned())?
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n != active)
        .filter_map(|n| inspect(dir, &n))
        .collect::<Vec<_>>();
    entries.sort_by_key(|item| std::cmp::Reverse(item.created));
    Ok(entries)
}
pub fn resolve(dir: &Path, name: &str, active: &str) -> Result<PathBuf, String> {
    if name == active || inspect(dir, name).is_none() {
        return Err("录音不存在、正在写入或格式不正确".into());
    }
    Ok(dir.join(name))
}
pub fn delete(dir: &Path, name: &str, active: &str) -> Result<(), String> {
    fs::remove_file(resolve(dir, name, active)?)
        .map_err(|_| "删除失败，请先关闭播放器".to_owned())
}

#[test]
fn wav_create_update_list_and_delete() {
    let dir = std::env::temp_dir().join(format!(
        "bookmark-audio-{}-{}",
        std::process::id(),
        chrono::Local::now().timestamp_nanos_opt().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let mut w = Wave::create(&dir, Mode::Both).unwrap();
    w.write(&vec![0; RATE as usize * 2]).unwrap();
    let name = w.name.clone();
    assert!(list(&dir, &name).unwrap().is_empty());
    assert!(delete(&dir, &name, &name).is_err());
    w.write(&[1, 0]).unwrap();
    drop(w);
    let items = list(&dir, "").unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].bytes, 44 + 2 * (RATE + 1) as u64);
    assert_eq!(items[0].seconds, 1. + 1. / RATE as f64);
    assert!(delete(&dir, &format!("../{name}"), "").is_err());
    let second = Wave::create(&dir, Mode::Both).unwrap();
    assert_ne!(name, second.name);
    let n = second.name.clone();
    drop(second);
    delete(&dir, &name, "").unwrap();
    assert_eq!(list(&dir, "").unwrap().len(), 1);
    delete(&dir, &n, "").unwrap();
    fs::remove_dir(dir).unwrap();
}
