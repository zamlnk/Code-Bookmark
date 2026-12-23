use reqwest::blocking::{Client, Response};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read},
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command},
    time::Duration,
};
use tauri::Manager;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX: u64 = 150 * 1024 * 1024;
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
    assets: Vec<Asset>,
}
#[derive(Serialize, Deserialize)]
struct Asset {
    id: u64,
    name: String,
    size: u64,
    digest: Option<String>,
}
#[derive(Serialize)]
pub(super) struct Info {
    version: String,
    notes: String,
    status: String,
    asset: Option<Asset>,
}
fn valid_repo(repo: &str) -> bool {
    let parts: Vec<_> = repo.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 100
                && !p.starts_with('.')
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
}
fn newer(tag: &str) -> Result<bool, String> {
    let v = Version::parse(tag.trim_start_matches(['v', 'V']))
        .map_err(|_| "发布版本号无法识别，请使用 v2.2.0 这样的格式")?;
    Ok(v.cmp_precedence(&Version::parse(VERSION).unwrap()).is_gt())
}
fn client() -> Result<Client, String> {
    Client::builder()
        .https_only(true)
        .user_agent("Code-Bookmark")
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|_| "网络初始化失败".into())
}
fn network(_: reqwest::Error) -> String {
    "无法连接更新服务器，请检查网络、系统代理或稍后重试".into()
}
fn success(r: Response) -> Result<Response, String> {
    if r.status().is_success() {
        return Ok(r);
    }
    Err(match r.status().as_u16() {
        403 | 429 => "更新请求过于频繁，请稍后重试或检查访问权限".into(),
        401 | 404 => "仓库或资源不可见，请检查地址、私有仓库权限或发布状态".into(),
        n => format!("更新服务器暂时无法响应（{n}）"),
    })
}
fn portable(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    (name.ends_with(".exe") || name.ends_with(".zip"))
        && ![
            "setup",
            "installer",
            "arm64",
            "i686",
            "win32",
            "x86-",
            "安装",
        ]
        .iter()
        .any(|s| name.contains(s))
}
fn check(c: &Client, repo: &str) -> Result<Info, String> {
    if !valid_repo(repo) {
        return Err("请填写仓库所有者和仓库名，用斜杠分隔".into());
    }
    let base = format!("https://api.github.com/repos/{repo}");
    let r = c
        .get(format!("{base}/releases/latest"))
        .send()
        .map_err(network)?;
    if r.status().as_u16() == 404 {
        let meta: serde_json::Value = success(c.get(&base).send().map_err(network)?)?
            .json()
            .map_err(network)?;
        let tip: serde_json::Value = success(
            c.get(format!("{base}/commits?per_page=1"))
                .send()
                .map_err(network)?,
        )?
        .json()
        .map_err(network)?;
        let hash = tip[0]["sha"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(7)
            .collect::<String>();
        return Ok(Info {
            version: String::new(),
            asset: None,
            status: "暂时没有可下载的版本".into(),
            notes: format!(
                "默认分支 {} · 最新提交 {hash}",
                meta["default_branch"].as_str().unwrap_or("未知")
            ),
        });
    }
    let release: Release = success(r)?.json().map_err(|_| "无法解析版本发布信息")?;
    let upgrade = newer(&release.tag_name)?;
    let asset = release
        .assets
        .into_iter()
        .filter(|a| portable(&a.name))
        .min_by_key(|a| !a.name.to_lowercase().ends_with(".exe"));
    let status = if !upgrade {
        "已是最新版本或本机版本更高"
    } else if asset.is_none() {
        "没有可用的便携版程序或压缩包"
    } else {
        "发现新版本"
    };
    Ok(Info {
        version: release.tag_name,
        notes: release.body.unwrap_or_default(),
        status: status.into(),
        asset: if upgrade { asset } else { None },
    })
}
#[tauri::command]
pub(super) async fn check_update(repo: String) -> Result<Info, String> {
    tauri::async_runtime::spawn_blocking(move || check(&client()?, &repo))
        .await
        .map_err(|_| "检查失败")?
}
fn pe(b: &[u8]) -> bool {
    if b.len() < 256 || !b.starts_with(b"MZ") {
        return false;
    }
    let pos = u32::from_le_bytes(b[60..64].try_into().unwrap()) as usize;
    let Some(h) = b.get(pos..) else { return false };
    if h.len() < 264 || !h.starts_with(b"PE\0\0\x64\x86") {
        return false;
    }
    let word = |i| u16::from_le_bytes([h[i], h[i + 1]]) as usize;
    let sections = word(6);
    let table = 24 + word(20);
    if word(22) & 0x2002 != 2
        || word(24) != 0x20b
        || !(1..=96).contains(&sections)
        || word(20) < 112
        || table + 40 * sections > h.len()
    {
        return false;
    }
    let dword = |i| u32::from_le_bytes(h[i..i + 4].try_into().unwrap()) as usize;
    (0..sections).all(|i| {
        let s = table + i * 40;
        dword(s + 16) + dword(s + 20) <= b.len()
    })
}
fn unpack(bytes: Vec<u8>, zip: bool) -> Result<Vec<u8>, String> {
    let err = "需要只含一个便携版程序的有效压缩包";
    let exe = if zip {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| err)?;
        let mut result = None;
        for i in 0..archive.len() {
            let file = archive.by_index(i).map_err(|_| err)?;
            if file.enclosed_name().is_none() {
                return Err(err.into());
            }
            if !file.name().to_lowercase().ends_with(".exe") {
                continue;
            }
            if !portable(file.name()) || result.is_some() || file.size() > MAX {
                return Err(err.into());
            }
            let mut data = vec![];
            file.take(MAX + 1).read_to_end(&mut data).map_err(|_| err)?;
            result = Some(data);
        }
        result.ok_or(err)?
    } else {
        bytes
    };
    if exe.len() as u64 > MAX || !pe(&exe) {
        return Err("更新文件不是完整的 64 位程序".into());
    }
    Ok(exe)
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn download(c: &Client, url: &str, a: &Asset) -> Result<Vec<u8>, String> {
    if a.size == 0 || a.size > MAX {
        return Err("更新包大小异常".into());
    }
    let r = success(
        c.get(url)
            .timeout(Duration::from_secs(180))
            .header("Accept", "application/octet-stream")
            .send()
            .map_err(network)?,
    )?;
    let mut data = vec![];
    r.take(a.size + 1)
        .read_to_end(&mut data)
        .map_err(|_| "下载中断")?;
    if data.len() as u64 != a.size
        || a.digest.as_deref() != Some(&format!("sha256:{}", hash(&data)))
    {
        return Err("缺少更新包校验信息或文件校验失败，已取消更新".into());
    }
    unpack(data, a.name.to_lowercase().ends_with(".zip"))
}

fn replace(exe: &Path, pid: u32, data: &[u8]) -> Result<Child, String> {
    let stage = std::env::temp_dir().join(format!("bookmark-{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&stage, data).map_err(|_| "无法保存更新文件".to_owned())?;
    let shell = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("找不到系统目录")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    Command::new(shell)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("replace.ps1"),
        ])
        .env("BOOKMARK_STAGE", &stage)
        .env("BOOKMARK_PID", pid.to_string())
        .env("BOOKMARK_TARGET", exe)
        .env("BOOKMARK_HASH", hash(data))
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|_| "无法启动更新程序".to_owned())
}
#[tauri::command]
pub(super) async fn install_update(
    app: tauri::AppHandle,
    repo: String,
    id: u64,
    version: String,
) -> Result<(), String> {
    let data = tauri::async_runtime::spawn_blocking(move || {
        let c = client()?;
        let info = check(&c, &repo)?;
        let a = info
            .asset
            .filter(|a| a.id == id && info.version == version)
            .ok_or("版本信息已变，请重新检查")?;
        download(
            &c,
            &format!("https://api.github.com/repos/{repo}/releases/assets/{id}"),
            &a,
        )
    })
    .await
    .map_err(|_| "下载失败")??;
    if super::recorder::recording_status(app.state())?.active {
        return Err("请先停止并保存录音".into());
    }
    replace(
        &std::env::current_exe().map_err(|_| "无法定位当前程序".to_owned())?,
        std::process::id(),
        &data,
    )?;
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(newer("v2.10.0").unwrap());
        assert!(!newer("2.2.0-beta.2").unwrap());
        assert!(!newer("v2.2.0").unwrap());
        assert!(newer("latest").is_err());
        assert!(!valid_repo("../repo") && !valid_repo("user/repo?x") && !valid_repo("a/b/c"));
        assert!(valid_repo("zamlnk/Code-Bookmark"));
    }
    #[test]
    fn package_validation() {
        assert!(!portable("app-setup.exe"));
        assert!(unpack(b"MZ".to_vec(), false).is_err());
        assert!(unpack(b"PK".to_vec(), true).is_err());
        assert!(unpack(vec![0; 4096], false).is_err());
        assert!(pe(&fs::read(std::env::current_exe().unwrap()).unwrap()));
    }
    // 在验收目录运行专用无界面程序，不启动用户程序。
    #[test]
    #[ignore = "需要隔离的验收程序"]
    fn simulated_release() {
        use std::{io::Write, net::TcpListener};
        let dir = std::path::PathBuf::from(std::env::var_os("BOOKMARK_QA").unwrap());
        let exe = dir.join("demo.exe");
        let old = fs::read(&exe).unwrap();
        let new = fs::read(dir.join("next.exe")).unwrap();
        let before = || {
            ["bookmarks", "images", "recordings"]
                .map(|d| fs::read(dir.join(d).join("sample")).unwrap())
        };
        let original = before();
        let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
        zip.start_file("demo.exe", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&new).unwrap();
        let payload = zip.finish().unwrap().into_inner();
        let a = Asset {
            id: 1,
            name: "demo.zip".into(),
            size: payload.len() as u64,
            digest: Some(format!("sha256:{}", hash(&payload))),
        };
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/release", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let mut request = [0; 4096];
            let _ = s.read(&mut request).unwrap();
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            )
            .unwrap();
            s.write_all(&payload).unwrap();
        });
        let bytes = download(&Client::builder().no_proxy().build().unwrap(), &url, &a).unwrap();
        let mut running = Command::new(&exe)
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        let mut helper = replace(&exe, running.id(), &bytes).unwrap();
        assert!(running.wait().unwrap().success());
        assert!(helper.wait().unwrap().success());
        for _ in 0..50 {
            if dir.join("started").exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100))
        }
        assert!(dir.join("started").exists());
        assert_eq!(
            hash(&fs::read(dir.join("demo.exe.bak")).unwrap()),
            hash(&old)
        );
        assert_eq!(hash(&fs::read(exe).unwrap()), hash(&new));
        assert_eq!(before(), original);
    }
}
