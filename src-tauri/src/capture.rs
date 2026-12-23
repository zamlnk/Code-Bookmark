//! 所有坐标都是显示器物理像素。只传元数据和二进制帧。
use super::*;
use serde_json::{json, Value};
use std::{collections::HashMap, ptr::null_mut, sync::LazyLock, time::Instant};
use tauri::{
    ipc::{InvokeBody, Request, Response},
    Emitter, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow as Win,
    WebviewWindowBuilder as Builder,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
type Res<T> = Result<T, String>;
type Frame = image::RgbaImage;
type Box4 = [i32; 4];
#[derive(Default)]
struct Session {
    frame: Option<Frame>,
    area: Box4,
    started: Option<Instant>,
    scroll: Option<Scroll>,
    busy: bool,
}
#[derive(Default)]
pub struct Shots {
    session: Mutex<Session>,
    pins: Mutex<HashMap<String, Vec<u8>>>,
    status: Mutex<String>,
}
static DRAFTS: LazyLock<Mutex<HashMap<String, Vec<u8>>>> = LazyLock::new(Default::default);
pub fn pending(id: &str) -> Res<Vec<u8>> {
    DRAFTS
        .lock()
        .unwrap()
        .get(id)
        .cloned()
        .ok_or("临时图片已释放".into())
}
#[tauri::command]
pub fn forget_shot(id: String) {
    DRAFTS.lock().unwrap().remove(&id);
}
pub fn closed(app: &tauri::AppHandle, label: &str) {
    app.state::<Shots>().pins.lock().unwrap().remove(label);
}
#[cfg(test)]
fn rect([x, y, w, h]: Box4) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn clip(r: RECT, [x, y, w, h]: Box4) -> Option<Box4> {
    let l = x.max(r.left);
    let t = y.max(r.top);
    let a = r.right.min(x + w) - l;
    let b = r.bottom.min(y + h) - t;
    (a > 1 && b > 1).then_some([l - x, t - y, a, b])
}
fn monitor() -> Box4 {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY), &mut mi);
        let r = mi.rcMonitor;
        [r.left, r.top, r.right - r.left, r.bottom - r.top]
    }
}
struct Targets(Box4, Vec<Box4>);
unsafe extern "system" fn collect(hwnd: HWND, v: LPARAM) -> i32 {
    let ts = &mut *(v as *mut Targets);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != std::process::id() && IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 {
        use windows_sys::Win32::Graphics::Dwm::*;
        let mut cloak = 0u32;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as _, (&mut cloak as *mut u32).cast(), 4);
        let mut r = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as _,
            (&mut r as *mut RECT).cast(),
            16,
        ) < 0
        {
            GetWindowRect(hwnd, &mut r);
        }
        if cloak == 0 {
            if let Some(b) = clip(r, ts.0) {
                ts.1.push(b)
            }
        }
    }
    1
}
pub fn rgba(bytes: &mut [u8]) {
    for pixel in bytes.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255
    }
}
// 无屏幕 DC 的隔离桌面，尝试让本桌面可见窗口按 Z 序绘制到内存位图。
unsafe extern "system" fn visible_window(hwnd: HWND, data: LPARAM) -> i32 {
    let entries = &mut *(data as *mut Vec<HWND>);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 && pid != std::process::id() {
        entries.push(hwnd)
    }
    1
}
#[link(name = "user32")]
extern "system" {
    fn PrintWindow(hwnd: HWND, dc: HDC, flags: u32) -> i32;
}
unsafe fn redraw(dc: HDC, area: Box4) -> bool {
    let [x, y, w, h] = area;
    let mut windows: Vec<HWND> = Vec::new();
    EnumWindows(Some(visible_window), (&mut windows as *mut Vec<HWND>) as _);
    PatBlt(dc, 0, 0, w, h, BLACKNESS);
    let mut painted = false;
    for hwnd in windows.into_iter().rev() {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r) == 0 || clip(r, area).is_none() {
            continue;
        }
        let width = r.right - r.left;
        let height = r.bottom - r.top;
        if width as i64 * height as i64 > 64_000_000 || IsHungAppWindow(hwnd) != 0 {
            continue;
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: 40,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let off = CreateCompatibleDC(dc);
        let mut ptr = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        let prev = SelectObject(off, bitmap);
        if !ptr.is_null() && PrintWindow(hwnd, off, 2) != 0 {
            painted |= BitBlt(dc, r.left - x, r.top - y, width, height, off, 0, 0, SRCCOPY) != 0;
        }
        SelectObject(off, prev);
        DeleteObject(bitmap);
        DeleteDC(off);
    }
    painted
}
fn grab(area: Box4) -> Res<Frame> {
    unsafe {
        let [x, y, w, h] = area;
        if w < 2 || h < 2 || w as i64 * h as i64 > 64_000_000 {
            return Err("截图区域超出限制".into());
        }
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let mut bits = null_mut();
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: 40,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let bm = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let prev = SelectObject(mem, bm);
        let ok = !bits.is_null() && !prev.is_null() && {
            let direct = BitBlt(mem, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT) != 0;
            GdiFlush();
            let black = direct
                && std::slice::from_raw_parts(bits as *const u32, (w * h) as usize)
                    .iter()
                    .step_by(193)
                    .all(|p| p & 0xffffff == 0);
            if direct && !black {
                true
            } else {
                redraw(mem, area)
            }
        };
        GdiFlush();
        let out = if ok {
            let mut bytes =
                std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            rgba(&mut bytes);
            Ok(Frame::from_raw(w as _, h as _, bytes).unwrap())
        } else {
            Err("无法读取屏幕，请检查桌面权限".into())
        };
        SelectObject(mem, prev);
        DeleteObject(bm);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
        out
    }
}
fn err(_: impl std::fmt::Display) -> String {
    "截图窗口操作失败，请重试".into()
}
fn place(win: &Win, [x, y, w, h]: Box4) -> Res<()> {
    win.set_position(PhysicalPosition::new(x, y)).map_err(err)?;
    win.set_size(PhysicalSize::new(w as u32, h as u32))
        .map_err(err)?;
    win.set_position(PhysicalPosition::new(x, y)).map_err(err)
}
fn editor(app: &tauri::AppHandle) -> Res<Win> {
    app.get_webview_window("capture")
        .ok_or("截图工具正在加载".into())
}
fn begin(app: &tauri::AppHandle, pinned: Option<(Frame, &str)>) -> Res<()> {
    let started = Instant::now();
    let win = editor(app)?;
    let state = app.state::<Shots>();
    {
        let mut s = state.session.lock().unwrap();
        if s.busy {
            return Err("截图已打开，请按 Esc 取消".into());
        }
        s.busy = true;
    }
    let result = (|| {
        let old =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let area = monitor();
        let mut cursor = POINT::default();
        unsafe {
            GetCursorPos(&mut cursor);
        }
        let mut ts = Targets(area, vec![]);
        let (frame, action) = if let Some(p) = pinned {
            (Ok(p.0), p.1)
        } else {
            let img = grab(area).or_else(|_| {
                std::thread::sleep(std::time::Duration::from_millis(45));
                grab(area)
            });
            unsafe {
                EnumWindows(Some(collect), (&mut ts as *mut Targets) as _);
            }
            (img, "")
        };
        unsafe {
            SetThreadDpiAwarenessContext(old);
        }
        let img = frame?;
        let (w, h) = img.dimensions();
        let ms = started.elapsed().as_secs_f64() * 1000.;
        place(&win, area)?;
        *state.session.lock().unwrap() = Session {
            frame: Some(img),
            area,
            started: Some(started),
            busy: true,
            scroll: None,
        };
        win.emit(
            "shot",
            json!({"area":area,"w":w,"h":h,"windows":ts.1,"cursor":[cursor.x-area[0],cursor.y-area[1]],"grab":ms,"action":action}),
        )
        .map_err(err)
    })();
    if result.is_err() {
        *state.session.lock().unwrap() = Session::default()
    }
    result
}
#[tauri::command]
pub async fn screenshot(app: tauri::AppHandle) -> Res<()> {
    begin(&app, None)
}
#[tauri::command]
pub fn shot_bytes(window: Win, id: Option<String>, state: State<Shots>) -> Res<Response> {
    if let Some(k) = id {
        return pending(&k).map(Response::new);
    }
    if window.label() == "capture" {
        return state
            .session
            .lock()
            .unwrap()
            .frame
            .take()
            .map(|f| Response::new(f.into_raw()))
            .ok_or("没有待显示画面".into());
    }
    state
        .pins
        .lock()
        .unwrap()
        .get(window.label())
        .cloned()
        .map(Response::new)
        .ok_or("贴图已关闭".into())
}
#[tauri::command]
pub async fn reveal(window: Win, state: State<'_, Shots>) -> Res<f64> {
    window.show().map_err(err)?;
    window.set_focus().map_err(err)?;
    Ok(state
        .session
        .lock()
        .unwrap()
        .started
        .map_or(0., |s| s.elapsed().as_secs_f64() * 1000.))
}
fn reset(win: &Win) {
    if let Ok(h) = win.hwnd() {
        unsafe {
            SetWindowRgn(h.0, null_mut(), 1);
        }
    }
    *win.state::<Shots>().session.lock().unwrap() = Session::default()
}
#[tauri::command]
pub async fn dismiss(window: Win) -> Res<()> {
    if window.label() == "capture" {
        window.hide().map_err(err)?;
        reset(&window);
        Ok(())
    } else if window.label().starts_with("pin-") {
        window.destroy().map_err(err)
    } else {
        Err("未知窗口".into())
    }
}
#[tauri::command]
pub async fn pin_control(window: Win, action: String, value: f64) -> Res<()> {
    if !window.label().starts_with("pin-") {
        return Err("请选择贴图".into());
    }
    let state = window.state::<Shots>();
    match action.as_str() {
        "drag" => window.start_dragging().map_err(err),
        "opacity" => unsafe {
            let h = window.hwnd().map_err(err)?.0;
            SetWindowLongW(
                h,
                GWL_EXSTYLE,
                GetWindowLongW(h, GWL_EXSTYLE) | WS_EX_LAYERED as i32,
            );
            SetLayeredWindowAttributes(h, 0, (value.clamp(0.2, 1.) * 255.) as u8, LWA_ALPHA);
            Ok(())
        },
        _ => {
            let pins = state.pins.lock().unwrap();
            let bytes = pins.get(window.label()).ok_or("贴图失效")?;
            if action == "scale" {
                // 缩放只读文件头，避免每次滚轮事件解码整张长图。
                let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
                    .with_guessed_format()
                    .map_err(err)?
                    .into_dimensions()
                    .map_err(err)?;
                drop(pins);
                let scale = value.clamp(0.05, 6.);
                window
                    .set_size(PhysicalSize::new(
                        ((width as f64 * scale) as u32).max(1),
                        ((height as f64 * scale) as u32).max(1),
                    ))
                    .map_err(err)
            } else {
                let img = image::load_from_memory(bytes).map_err(|_| "无法读取图片")?;
                drop(pins);
                begin(window.app_handle(), Some((img.into_rgba8(), &action)))
            }
        }
    }
}
// 由系统处理文件名、格式切换和覆盖确认，始终按最终扩展名编码。
fn save_picture(win: &Win, bytes: &[u8]) -> Res<bool> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let filter = wide("无损图片 (*.png)\0*.png\0压缩图片 (*.jpg)\0*.jpg;*.jpeg\0");
    let title = wide("保存图片");
    let ext = wide("png");
    let mut name = wide(&chrono::Local::now().format("截图_%Y%m%d_%H%M%S.png").to_string());
    name.resize(32768, 0);
    let mut dlg = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: win.hwnd().map_err(err)?.0,
        lpstrTitle: title.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrDefExt: ext.as_ptr(),
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as u32,
        Flags: OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // 字符串与可写缓冲区保持有效，直到模态对话框结束。
    unsafe {
        if GetSaveFileNameW(&mut dlg) == 0 {
            return if CommDlgExtendedError() == 0 { Ok(false) } else { Err("无法打开保存对话框".into()) };
        }
    }
    let end = name.iter().position(|&c| c == 0).ok_or("文件名过长")?;
    let path = std::path::PathBuf::from(std::ffi::OsString::from_wide(&name[..end]));
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    let mut jpg = Vec::new();
    let data = match ext.as_str() {
        "png" => bytes,
        "jpg" | "jpeg" => {
            let img = image::load_from_memory(bytes).map_err(|_| "无法读取图片")?.to_rgb8();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 97)
                .encode_image(&img).map_err(|_| "无法转换图片格式")?;
            &jpg
        }
        _ => return Err("请从列表选择图片格式".into()),
    };
    fs::write(path, data).map_err(|_| "无法保存图片，请检查目录权限和磁盘空间")?;
    Ok(true)
}
#[tauri::command]
pub async fn output(window: Win, request: Request<'_>) -> Res<Value> {
    let header = |key: &str| {
        request
            .headers()
            .get(key)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("")
    };
    let bytes = match request.body() {
        InvokeBody::Raw(v) => v,
        _ => return Err("未收到图片".into()),
    };
    let action = header("action");
    if action == "ocr" {
        return super::vision::recognize(bytes.clone()).await;
    }
    let state = window.state::<Shots>();
    match action {
        "save" => return save_picture(&window, bytes).map(Value::Bool),
        "copy" => {
            let img = image::load_from_memory(bytes).map_err(|_| "无法读取图片")?.into_rgba8();
            arboard::Clipboard::new()
                .map_err(|_| "剪贴板正忙，请重试")?
                .set_image(arboard::ImageData {
                    width: img.width() as _,
                    height: img.height() as _,
                    bytes: img.into_raw().into(),
                })
                .map_err(|_| "无法复制图片，请重试")?;
        }
        "book" => {
            let len = header("notesize").parse::<usize>().unwrap_or(0);
            let note = std::str::from_utf8(bytes.get(..len).ok_or("备注长度错误")?)
                .map_err(|_| "备注编码错误")?;
            let bytes = &bytes[len..];
            if bytes.len() > 32 * 1024 * 1024 {
                return Err("截图超过 32 兆，请缩小或另存为图片".into());
            }
            let id = uuid::Uuid::new_v4().to_string();
            let main = window.get_webview_window("main").ok_or("主窗口已关闭")?;
            DRAFTS.lock().unwrap().insert(id.clone(), bytes.to_vec());
            main.emit("attach-shot", json!({"id":id,"note":note}))
                .map_err(err)?;
            main.unminimize().map_err(err)?;
            main.show().map_err(err)?;
            main.set_focus().map_err(err)?;
        }
        "pin" => {
            let img = image::ImageReader::new(std::io::Cursor::new(bytes))
                .with_guessed_format()
                .map_err(err)?
                .into_dimensions()
                .map_err(err)?;
            let [x, y, w, h] = state.session.lock().unwrap().area;
            let n = |k| header(k).parse::<i32>().unwrap_or(0).clamp(0, 32000);
            let scale = (h as f64 / img.1 as f64)
                .min(w as f64 / img.0 as f64)
                .min(1.);
            let label = format!("pin-{}", uuid::Uuid::new_v4());
            state
                .pins
                .lock()
                .unwrap()
                .insert(label.clone(), bytes.clone());
            let pin = Builder::new(
                window.app_handle(),
                label,
                WebviewUrl::App("pin.html".into()),
            )
            .title("屏幕贴图")
            .visible(false)
            .decorations(false)
            .shadow(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .resizable(false)
            .build()
            .map_err(err)?;
            place(
                &pin,
                [
                    x + n("x"),
                    y + n("y"),
                    (img.0 as f64 * scale) as _,
                    (img.1 as f64 * scale) as _,
                ],
            )?;
            pin.show().map_err(err)?;
        }
        _ => return Err("未知操作".into()),
    }
    Ok(Value::Null)
}
struct Scroll {
    area: Box4,
    prev: Frame,
    full: Frame,
    idle: u32,
    miss: u32,
}
fn row_diff(a: &Frame, b: &Frame, i: u32, j: u32) -> u32 {
    let mut total = 0;
    for n in 1..=48 {
        let x = (a.width() - 1) * n / 50;
        let p = a.get_pixel(x, i);
        let q = b.get_pixel(x, j);
        for ch in 0..3 {
            total += p[ch].abs_diff(q[ch]) as u32
        }
    }
    total
}
// 先定位静止栏，再比较重叠内容的行指纹。空白、重复和跳页不盲拼。
fn overlap(a: &Frame, b: &Frame) -> Option<(u32, u32)> {
    let h = a.height();
    if h < 40 || a.dimensions() != b.dimensions() {
        return None;
    }
    let changed = |&i: &u32| row_diff(a, b, i, i) > 300;
    let first = (0..h).find(changed)?;
    let end = (0..h).rev().find(changed)? + 1;
    let mut best = (u64::MAX, 0);
    for d in 1..end.saturating_sub(first + 16) {
        let mut score = 0u64;
        let mut detail = 0;
        for k in 0..40 {
            let i = first + (end - first - d - 1) * k / 39;
            let delta = row_diff(a, b, i + d, i);
            score += delta as u64;
            if row_diff(a, b, i, i) > 300 {
                detail += 1
            }
            if score >= best.0 {
                break;
            }
        }
        if score < best.0 && detail >= 2 {
            best = (score, d)
        }
    }
    (best.0 < 40 * 144 * 4).then_some((best.1, h - end))
}
impl Scroll {
    fn append(&mut self, next: Frame) {
        self.idle += 1;
        if next == self.prev {
            return;
        }
        if let Some((d, bottom)) = overlap(&self.prev, &next) {
            let n = self.full.height();
            let w = next.width();
            let h = next.height();
            let mut raw = std::mem::take(&mut self.full).into_raw();
            raw.truncate(((n - bottom) * w * 4) as usize);
            raw.extend_from_slice(&next.as_raw()[((h - bottom - d) * w * 4) as usize..]);
            self.full = Frame::from_raw(w, n + d, raw).unwrap();
            self.prev = next;
            self.idle = 0;
            self.miss = 0;
        } else {
            self.miss += 1
        }
    }
}
#[tauri::command]
pub async fn scroll_shot(
    window: Win,
    action: String,
    region: Option<Box4>,
    auto: bool,
) -> Res<Value> {
    let state = window.state::<Shots>();
    let mut s = state.session.lock().unwrap();
    let [x, y, w, h] = s.area;
    let hwnd = window.hwnd().map_err(err)?.0;
    if action == "start" {
        let [l, t, a, b] = region.ok_or("请先框选")?;
        if l < 0
            || t < 0
            || a < 64
            || b < 80
            || l as i64 + a as i64 > w as i64
            || t as i64 + b as i64 > h as i64
        {
            return Err("请在屏幕内选取至少 64 × 80 像素".into());
        }
        let area = [x + l, y + t, a, b];
        unsafe {
            let outer = CreateRectRgn(0, 0, w, h);
            let hole = CreateRectRgn(l, t, l + a, t + b);
            CombineRgn(outer, outer, hole, RGN_DIFF);
            DeleteObject(hole);
            if SetWindowRgn(hwnd, outer, 1) == 0 {
                DeleteObject(outer);
                return Err("无法开启滚动区域".into());
            }
            windows_sys::Win32::Graphics::Dwm::DwmFlush();
        }
        std::thread::sleep(std::time::Duration::from_millis(95));
        let prev = grab(area)?;
        s.scroll = Some(Scroll {
            area,
            full: prev.clone(),
            prev,
            idle: 0,
            miss: 0,
        });
        return Ok(json!({"height":b}));
    }
    if action == "finish" || action == "cancel" {
        unsafe {
            SetWindowRgn(hwnd, null_mut(), 1);
        }
        if let Some(sc) = s.scroll.take() {
            let size = sc.full.dimensions();
            if action == "finish" {
                s.frame = Some(sc.full)
            }
            return Ok(json!(size));
        }
        return Ok(Value::Null);
    }
    let sc = s.scroll.as_mut().ok_or("长截图未启动")?;
    let [l, t, a, b] = sc.area;
    let limit = 16000.min(40_000_000 / a as u32);
    let n = sc.full.height();
    if !auto {
        sc.idle = 0;
    }
    if n < limit {
        sc.append(grab(sc.area)?)
    }
    if sc.full.height() > limit {
        sc.full = image::imageops::crop_imm(&sc.full, 0, 0, a as u32, limit).to_image();
    }
    let stop = sc.full.height() >= limit || sc.idle >= 6 && auto;
    if auto && !stop {
        unsafe {
            let p = POINT {
                x: l + a / 2,
                y: t + b / 2,
            };
            let mut dest = WindowFromPoint(p);
            let mut pid = 0;
            GetWindowThreadProcessId(dest, &mut pid);
            let mut windows: Vec<HWND> = Vec::new();
            EnumWindows(Some(visible_window), (&mut windows as *mut Vec<HWND>) as _);
            if dest.is_null()
                || pid == std::process::id()
                || !windows.contains(&GetAncestor(dest, GA_ROOT))
            {
                dest = windows
                    .into_iter()
                    .find(|&win| {
                        let mut r = RECT::default();
                        GetWindowRect(win, &mut r) != 0 && PtInRect(&r, p) != 0
                    })
                    .unwrap_or(null_mut());
            }
            if !dest.is_null() {
                PostMessageW(
                    dest,
                    WM_MOUSEWHEEL,
                    (((-120i32) as u32) << 16) as usize,
                    (((p.y as u32) << 16) | (p.x as u32 & 65535)) as isize,
                );
            }
        }
    }
    Ok(json!({"height":sc.full.height(),"added":sc.full.height()>n,"stop":stop,"miss":sc.miss}))
}

pub fn hotkey(key: &str) -> Res<(u32, u32)> {
    let mut flags = MOD_NOREPEAT;
    let mut vk = 0;
    for part in key.to_ascii_uppercase().split('+').map(str::trim) {
        match part {
            "CTRL" => flags |= MOD_CONTROL,
            "ALT" => flags |= MOD_ALT,
            "SHIFT" => flags |= MOD_SHIFT,
            "WIN" => flags |= MOD_WIN,
            _ if vk == 0 => {
                vk = if part.len() == 1 && part.as_bytes()[0].is_ascii_alphanumeric() {
                    part.as_bytes()[0] as _
                } else if let Some(i) = part
                    .strip_prefix('F')
                    .and_then(|n| n.parse::<u32>().ok())
                    .filter(|n| (1..=24).contains(n))
                {
                    111 + i
                } else {
                    return Err("请使用 Alt+Q、Ctrl+Shift+S 或 F8 等组合".into());
                }
            }
            _ => return Err("快捷键只能有一个主键".into()),
        }
    }
    if vk == 0 || vk < 112 && flags == MOD_NOREPEAT {
        return Err("请加上 Ctrl、Alt 或 Shift".into());
    }
    Ok((flags, vk))
}
// Windows 不提供热键所有者，仅在冲突时只读检查微信进程。
fn wechat_running() -> bool {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry = PROCESSENTRY32W::default();
        entry.dwSize = std::mem::size_of_val(&entry) as u32;
        let mut found = false;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            let name = String::from_utf16_lossy(&entry.szExeFile);
            let name = name.split('\0').next().unwrap_or_default();
            if name.eq_ignore_ascii_case("wechat.exe") || name.eq_ignore_ascii_case("weixin.exe") {
                found = true;
                break;
            }
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
        found
    }
}
fn conflict(key: &str, wechat: bool) -> String {
    if wechat {
        format!("{key} 已被微信占用，当前默认优先使用微信，可在设置中更换其他快捷键")
    } else {
        "当前快捷键已被其他软件占用，请更换快捷键".into()
    }
}
fn register(key: &str) -> Res<String> {
    unsafe {
        UnregisterHotKey(null_mut(), 733);
        if key.is_empty() {
            return Ok("已清除，可点击截图按钮".into());
        }
        let (f, v) = hotkey(key)?;
        if RegisterHotKey(null_mut(), 733, f, v) == 0 {
            return Err(if GetLastError() == ERROR_HOTKEY_ALREADY_REGISTERED {
                conflict(key, wechat_running())
            } else {
                format!("{key} 注册失败，请更换快捷键")
            });
        }
    }
    Ok(format!("{key} 已启用"))
}
pub fn init(app: &tauri::App) -> tauri::Result<()> {
    let w = Builder::new(app, "capture", WebviewUrl::App("shot.html".into()))
        .title("截图")
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .build()?;
    super::vision::warm();
    let handle = app.handle().clone();
    w.on_window_event(move |e| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = e {
            api.prevent_close();
            if let Ok(win) = editor(&handle) {
                let _ = win.hide();
                reset(&win);
            }
        }
    });
    let handle = app.handle().clone();
    std::thread::spawn(move || {
        let mut old = None;
        loop {
            let desired = super::vision::shortcut();
            // 仅在配置变化时尝试一次，不轮询抢回已占用的组合。
            if old.as_ref() != Some(&desired) {
                let status = register(&desired).unwrap_or_else(|e| e);
                *handle.state::<Shots>().status.lock().unwrap() = status.clone();
                let _ = handle.emit_to("main", "key-status", &status);
                old = Some(desired);
            }
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
                    if let Err(e) = begin(&handle, None) {
                        let _ = handle.emit_to("main", "key-status", e);
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
    });
    Ok(())
}
pub fn status(app: &tauri::AppHandle) -> String {
    app.state::<Shots>().status.lock().unwrap().clone()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_status() {
        assert_eq!(register("").unwrap(), "已清除，可点击截图按钮");
        assert_eq!(conflict("Alt+Q", true), "Alt+Q 已被微信占用，当前默认优先使用微信，可在设置中更换其他快捷键");
        assert_eq!(conflict("F8", false), "当前快捷键已被其他软件占用，请更换快捷键");
    }
    #[test]
    fn negative_monitor() {
        assert_eq!(
            clip(rect([-1700, 40, 500, 240]), [-1600, 0, 1600, 900]),
            Some([0, 40, 400, 240])
        )
    }
    #[test]
    fn dib_colors() {
        let mut b = [0, 2, 255, 0];
        rgba(&mut b);
        assert_eq!(b, [255, 2, 0, 255])
    }
    #[test]
    fn composed_png_keeps_pixels() {
        let mut pixels = Frame::from_pixel(12, 8, image::Rgba([255, 255, 255, 255]));
        let red = image::Rgba([255, 82, 82, 255]);
        image::imageops::overlay(&mut pixels, &Frame::from_pixel(8, 2, red), 2, 3);
        let mut png = std::io::Cursor::new(vec![]);
        pixels.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let result = image::load_from_memory(png.get_ref()).unwrap().into_rgba8();
        assert_eq!(result, pixels);
        assert_eq!(result[(9, 4)], red);
        assert_eq!(result[(10, 4)][1], 255);
    }
    #[test]
    fn keys() {
        assert_eq!(hotkey("alt+q").unwrap().1, 81);
        assert!(hotkey("q").is_err());
        assert!(hotkey("Ctrl+Q+A").is_err());
    }
    #[test]
    fn scroll_fixed() {
        let frame = |off: u32| {
            Frame::from_fn(160, 220, |x, y| {
                image::Rgba(if !(16..198).contains(&y) {
                    [40; 4]
                } else {
                    [
                        ((y + off) * 47 + x) as u8,
                        y.wrapping_add(off) as u8,
                        0,
                        255,
                    ]
                })
            })
        };
        let mut sc = Scroll {
            area: [0; 4],
            full: frame(0),
            prev: frame(0),
            idle: 0,
            miss: 0,
        };
        for n in [33, 85, 165, 165] {
            sc.append(frame(n))
        }
        assert_eq!(sc.full.height(), 385);
        for y in 16..363 {
            assert_eq!(sc.full[(15, y)][1], y as u8)
        }
        assert_eq!(sc.full[(20, 363)][1], 40);
    }
}
