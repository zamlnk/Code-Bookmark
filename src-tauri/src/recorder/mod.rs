mod mix;
mod storage;
mod wasapi;
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use tauri::{Manager, State};
use wasapi::{endpoint, Input, Session};

const RATE: u32 = 24000;
#[derive(Clone, Copy, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    #[default]
    Both,
    System,
    Mic,
}
impl Mode {
    fn label(self) -> &'static str {
        match self {
            Self::Both => "双端混录",
            Self::System => "仅系统声音",
            Self::Mic => "仅麦克风",
        }
    }
    fn enabled(self, i: usize) -> bool {
        match self {
            Self::Both => true,
            Self::System => i == 0,
            Self::Mic => i == 1,
        }
    }
}
#[derive(Serialize, Default, Clone)]
pub(crate) struct Status {
    pub(crate) active: bool,
    paused: bool,
    mode: Mode,
    name: String,
    ms: u64,
    devices: [String; 2],
    peaks: [f32; 2],
    error: String,
}
type Shared = Arc<Mutex<Status>>;
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Action {
    Pause,
    Resume,
    Stop,
}
struct Job {
    sender: Sender<Action>,
    handle: JoinHandle<()>,
}
impl Job {
    fn stop(self) {
        let _ = self.sender.send(Action::Stop);
        let _ = self.handle.join();
    }
}
#[derive(Default)]
pub(crate) struct Recorder {
    job: Mutex<Option<Job>>,
    status: Shared,
}
impl Recorder {
    pub fn shutdown(&self) {
        if let Ok(mut slot) = self.job.lock() {
            if let Some(job) = slot.take() {
                job.stop()
            }
        }
    }
    fn active(&self) -> Result<String, String> {
        Ok(self.status.lock().map_err(|_| "状态读取失败")?.name.clone())
    }
}

#[tauri::command]
pub(crate) fn recording_status(state: State<'_, Recorder>) -> Result<Status, String> {
    Ok(state.status.lock().map_err(|_| "无法读取录音状态")?.clone())
}

#[tauri::command]
pub(crate) async fn audio_devices() -> Result<[Vec<(String, String)>; 2], String> {
    thread::Builder::new()
        .spawn(|| {
            let _session = Session::new()?;
            Ok([0, 1].map(wasapi::options))
        })
        .map_err(|_| "无法查询设备")?
        .join()
        .map_err(|_| "音频服务异常")?
}
#[tauri::command]
pub(crate) async fn recording_start(
    state: State<'_, Recorder>,
    mode: Mode,
    devices: [String; 2],
) -> Result<(), String> {
    let mut slot = state.job.lock().map_err(|_| "录音服务忙")?;
    if slot.as_ref().is_some_and(|j| !j.handle.is_finished()) {
        return Err("已有录音进行中".into());
    }
    let status = state.status.clone();
    *status.lock().map_err(|_| "录音状态异常")? = Status {
        active: true,
        mode,
        ..Status::default()
    };
    let (sender, rx) = mpsc::channel();
    let job = thread::Builder::new().name("WASAPI".into()).spawn(move || {
        let result = std::panic::catch_unwind(|| capture(mode, &status, rx, devices))
            .unwrap_or_else(|_| Err("音频设备异常，录音已停止".into()));
        if let Ok(mut s) = status.lock() {
            s.active = false;
            s.paused = false;
            s.name.clear();
            s.peaks = [0.; 2];
            s.error = result.err().unwrap_or_default();
        }
    });
    match job {
        Ok(handle) => {
            *slot = Some(Job { sender, handle });
            Ok(())
        }
        Err(_) => {
            if let Ok(mut s) = state.status.lock() {
                s.active = false
            }
            Err("无法启动录音".into())
        }
    }
}
#[tauri::command]
pub(crate) async fn recording_control(
    state: State<'_, Recorder>,
    action: Action,
) -> Result<(), String> {
    if action == Action::Stop {
        state.shutdown();
        return Ok(());
    }
    let slot = state.job.lock().map_err(|_| "录音服务忙")?;
    slot.as_ref()
        .ok_or("录音已停止")?
        .sender
        .send(action)
        .map_err(|_| "录音已结束".into())
}

fn capture(
    mode: Mode,
    status: &Shared,
    rx: Receiver<Action>,
    devices: [String; 2],
) -> Result<(), String> {
    let session = Session::new()?;
    let mut inputs: [Option<Input>; 2] = [None, None];
    let mut names = [String::new(), String::new()];
    for i in 0..2 {
        if !mode.enabled(i) {
            continue;
        }
        let (dev, name) = endpoint(i, &devices[i])?;
        inputs[i] = Some(Input::open(dev, i == 0).map_err(|e| format!("{name}：{e}"))?);
        names[i] = name;
    }
    let start = || {
        for input in inputs.iter().flatten() {
            input
                .start()
                .map_err(|_| "启动失败，请检查音频权限".to_owned())?
        }
        session.now()
    };
    let mut origin = start()?;
    let mut wave = storage::Wave::create(&storage::directory()?, mode)
        .map_err(|_| "无法创建录音，请检查目录权限".to_owned())?;
    {
        let mut s = status.lock().map_err(|_| "录音状态异常")?;
        s.name = wave.name.clone();
        s.devices = names.clone();
    }
    let mut mixer = mix::Mixer::default();
    let mut saved = 0;
    let mut last = origin;
    let disk_error = |_| "录音写入失败，请检查磁盘空间".to_owned();
    loop {
        let action = match rx.recv_timeout(Duration::from_millis(6)) {
            Ok(a) => Some(a),
            Err(RecvTimeoutError::Timeout) => None,
            Err(_) => Some(Action::Stop),
        };
        let now = session.now()?;
        if now - last > 20_000_000 {
            return Err("系统休眠或音频中断，已结束本段录音".into());
        }
        for (i, input) in inputs.iter().enumerate() {
            if let Some(device) = input {
                device
                    .drain(&mut mixer.tracks[i], origin, now)
                    .map_err(|_| format!("{} 已中断，请检查后重新录音", names[i]))?;
            }
        }
        let flush = matches!(action, Some(Action::Pause | Action::Stop));
        let elapsed = (now - origin).max(0);
        // 延迟 120 毫秒提交音频，容纳不同端点的包到达时间差，停止或暂停时补齐尾部。
        let until = (elapsed - if flush { 0 } else { 1_200_000 }).max(0) * RATE as i64 / 10_000_000;
        let block = mixer.render(until);
        if !block.is_empty() {
            wave.write(&block).map_err(disk_error)?
        }
        if now - last >= 600_000 || flush {
            let mut s = status.lock().map_err(|_| "录音状态异常")?;
            s.ms = (saved + elapsed) as u64 / 10000;
            for i in 0..2 {
                s.peaks[i] = mixer.peaks[i].max(s.peaks[i] * 0.72)
            }
            mixer.peaks = [0.; 2];
            last = now;
        }
        if flush {
            wave.checkpoint().map_err(disk_error)?;
            if action == Some(Action::Stop) {
                break;
            }
            for input in inputs.iter().flatten() {
                input.pause().map_err(|_| "设备暂停失败，已停止录音")?
            }
            saved += elapsed;
            mixer = mix::Mixer::default();
            {
                let mut s = status.lock().map_err(|_| "状态异常")?;
                s.paused = true;
                s.peaks = [0.; 2];
            }
            loop {
                match rx.recv() {
                    Ok(Action::Resume) => break,
                    Ok(Action::Pause) => continue,
                    _ => return Ok(()),
                }
            }
            origin = start()?;
            last = origin;
            status.lock().map_err(|_| "状态异常")?.paused = false;
        }
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn recording_list(
    state: State<'_, Recorder>,
) -> Result<Vec<storage::Entry>, String> {
    storage::list(&storage::directory()?, &state.active()?)
}
#[tauri::command]
pub(crate) fn recording_play(
    app: tauri::AppHandle,
    state: State<'_, Recorder>,
    name: String,
) -> Result<String, String> {
    let path = storage::resolve(&storage::directory()?, &name, &state.active()?)?;
    app.asset_protocol_scope()
        .allow_file(&path)
        .map_err(|_| "无法读取该录音")?;
    Ok(path.to_string_lossy().into_owned())
}
#[tauri::command]
pub(crate) fn recording_locate(state: State<'_, Recorder>, name: String) -> Result<(), String> {
    let path = storage::resolve(&storage::directory()?, &name, &state.active()?)?;
    locate_command(&path)?
        .spawn()
        .map_err(|_| "无法打开文件位置".to_owned())?;
    Ok(())
}
#[tauri::command]
pub(crate) fn recording_delete(state: State<'_, Recorder>, name: String) -> Result<(), String> {
    storage::delete(&storage::directory()?, &name, &state.active()?)
}

fn locate_command(path: &std::path::Path) -> Result<std::process::Command, String> {
    let windows = std::env::var_os("SystemRoot").ok_or("找不到系统目录")?;
    let mut cmd =
        std::process::Command::new(std::path::PathBuf::from(windows).join("explorer.exe"));
    cmd.arg("/select,").arg(path);
    Ok(cmd)
}
#[test]
fn explorer_selects_one_file() {
    let path = std::path::Path::new(r"C:\录音 目录\录音_20261221_210000_双端混录.wav");
    let cmd = locate_command(path).unwrap();
    assert!(std::path::Path::new(cmd.get_program()).is_file());
    assert_eq!(
        cmd.get_args().collect::<Vec<_>>(),
        [std::ffi::OsStr::new("/select,"), path.as_os_str()]
    );
}
