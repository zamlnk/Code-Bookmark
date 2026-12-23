use super::{
    mix::{Format, Track},
    RATE,
};
use windows::core::Result as WinResult;
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Media::{
        Audio::*, KernelStreaming::KSDATAFORMAT_SUBTYPE_PCM,
        Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
    },
    System::{
        Com::{
            StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
            *,
        },
        Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
    },
};

pub struct Session(i64);
impl Session {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let mut f = 0;
            QueryPerformanceFrequency(&mut f).map_err(|_| "无法读取系统时钟")?;
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(|_| "音频服务初始化失败".to_owned())?;
            Ok(Self(f))
        }
    }
    pub fn now(&self) -> Result<i64, String> {
        let mut ticks = 0;
        unsafe { QueryPerformanceCounter(&mut ticks) }.map_err(|_| "读取录音时钟失败")?;
        Ok((ticks as i128 * 10_000_000 / self.0 as i128) as i64)
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn enumerate(i: usize) -> WinResult<Vec<(String, IMMDevice)>> {
    let mut out = Vec::new();
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let collection = devices
            .EnumAudioEndpoints(if i == 0 { eRender } else { eCapture }, DEVICE_STATE_ACTIVE)?;
        for n in 0..collection.GetCount()? {
            let Ok(device) = collection.Item(n) else {
                continue;
            };
            let Ok(id) = device.GetId() else { continue };
            let text = id.to_string();
            CoTaskMemFree(Some(id.as_ptr().cast()));
            if let Ok(key) = text {
                out.push((key, device))
            }
        }
    }
    Ok(out)
}
pub fn options(i: usize) -> Vec<(String, String)> {
    let default = endpoint(i, "")
        .map(|(_, n)| format!("默认 · {n}"))
        .unwrap_or_else(|e| e);
    let mut out = vec![(String::new(), default)];
    for (key, device) in enumerate(i).unwrap_or_default() {
        if let Ok(name) = unsafe { friendly(&device) } {
            out.push((key, name))
        }
    }
    out
}

pub fn endpoint(i: usize, selected: &str) -> Result<(IMMDevice, String), String> {
    if !selected.is_empty() {
        let (_, device) = enumerate(i)
            .map_err(|_| "读取音频设备失败")?
            .into_iter()
            .find(|(k, _)| k == selected)
            .ok_or("所选设备已断开，请重新选择")?;
        let name = unsafe { friendly(&device) }.map_err(|_| "未能读取所选设备名称")?;
        return Ok((device, name));
    }
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|_| "无法连接系统音频服务")?;
        let device = enumerator
            .GetDefaultAudioEndpoint(if i == 0 { eRender } else { eCapture }, eConsole)
            .map_err(|_| {
                if i == 0 {
                    "没有可用的默认播放设备"
                } else {
                    "没有可用的默认麦克风"
                }
            })?;
        let name = friendly(&device).unwrap_or_else(|_| "默认设备".into());
        Ok((device, name))
    }
}
unsafe fn friendly(device: &IMMDevice) -> WinResult<String> {
    let store = device.OpenPropertyStore(STGM_READ)?;
    let mut property = store.GetValue(&PKEY_Device_FriendlyName)?;
    let ptr = PropVariantToStringAlloc(&property);
    let _ = PropVariantClear(&mut property);
    let ptr = ptr?;
    let name = ptr.to_string().unwrap_or_else(|_| "默认设备".into());
    CoTaskMemFree(Some(ptr.as_ptr().cast()));
    Ok(name)
}

unsafe fn parse(p: *const WAVEFORMATEX) -> Result<Format, String> {
    let f = *p;
    let tag = f.wFormatTag;
    let float = match tag {
        1 => false,
        3 => true,
        0xfffe if f.cbSize >= 22 => {
            let guid = (*p.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat;
            if guid == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
                true
            } else if guid == KSDATAFORMAT_SUBTYPE_PCM {
                false
            } else {
                return Err("不支持的扩展音频格式".into());
            }
        }
        _ => return Err(format!("不支持的音频编码 {tag}")),
    };
    let bits = f.wBitsPerSample;
    let channels = f.nChannels as usize;
    let width = bits as usize / 8;
    let rate = f.nSamplesPerSec;
    if channels == 0
        || channels * width != f.nBlockAlign as usize
        || !(8000..=384000).contains(&rate)
        || !(if float {
            matches!(bits, 32 | 64)
        } else {
            matches!(bits, 8 | 16 | 24 | 32)
        })
    {
        return Err(format!(
            "不支持的设备格式：{rate} 赫兹 / {bits} 位 / {channels} 声道"
        ));
    }
    Ok(Format {
        rate,
        channels,
        width,
        float,
    })
}

pub struct Input {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    format: Format,
}
impl Input {
    pub fn open(device: IMMDevice, loopback: bool) -> Result<Self, String> {
        unsafe {
            let client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|_| "无法激活设备".to_owned())?;
            let ptr = client.GetMixFormat().map_err(|_| "无法获取采样格式")?;
            if ptr.is_null() {
                return Err("采样格式为空".into());
            }
            let format = parse(ptr);
            let flags = if loopback {
                AUDCLNT_STREAMFLAGS_LOOPBACK
            } else {
                0
            };
            let result = format.and_then(|fmt| {
                client
                    .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, ptr, None)
                    .map(|_| fmt)
                    .map_err(|_| "请检查设备独占设置和麦克风权限".to_owned())
            });
            CoTaskMemFree(Some(ptr.cast()));
            let format = result?;
            let capture = client.GetService().map_err(|_| "无法建立音频采集通道")?;
            Ok(Self {
                client,
                capture,
                format,
            })
        }
    }
    pub fn start(&self) -> WinResult<()> {
        unsafe { self.client.Start() }
    }
    pub fn pause(&self) -> WinResult<()> {
        unsafe {
            self.client.Stop()?;
            self.client.Reset()
        }
    }
    pub fn drain(&self, track: &mut Track, origin: i64, now: i64) -> WinResult<()> {
        let fmt = self.format;
        // 绝不等待某一轨。空包时立即返回，由同一个 QPC 时钟推动两轨。
        unsafe {
            for _ in 0..128 {
                if self.capture.GetNextPacketSize()? == 0 {
                    break;
                }
                let (mut ptr, mut frames, mut flags, mut stamp) = (std::ptr::null_mut(), 0, 0, 0);
                self.capture.GetBuffer(
                    &mut ptr,
                    &mut frames,
                    &mut flags,
                    None,
                    Some(&mut stamp),
                )?;
                if frames == 0 {
                    break;
                }
                let samples = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || ptr.is_null() {
                    vec![0.; frames as usize]
                } else {
                    // WASAPI 缓冲区仅在 GetBuffer 和 ReleaseBuffer 之间有效。
                    fmt.decode(std::slice::from_raw_parts(
                        ptr,
                        frames as usize * fmt.channels * fmt.width,
                    ))
                };
                self.capture.ReleaseBuffer(frames)?;
                let mut ts = stamp as i64;
                if flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0
                    || ts.abs_diff(now) > 5_000_000
                {
                    ts = now - (frames as i64 * 10_000_000 / fmt.rate as i64)
                }
                track.packet(
                    (ts - origin) as f64 * RATE as f64 / 10_000_000.,
                    fmt.rate,
                    &samples,
                );
            }
        }
        Ok(())
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
