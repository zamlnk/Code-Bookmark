use super::RATE;
use std::collections::VecDeque;

#[derive(Clone, Copy)]
pub struct Format {
    pub rate: u32,
    pub channels: usize,
    pub width: usize,
    pub float: bool,
}
impl Format {
    pub fn decode(self, raw: &[u8]) -> Vec<f32> {
        raw.chunks_exact(self.channels * self.width)
            .map(|frame| {
                frame
                    .chunks_exact(self.width)
                    .map(|s| match (self.float, s) {
                        (true, [a, b, c, d]) => f32::from_le_bytes([*a, *b, *c, *d]),
                        (true, [a, b, c, d, e, f, g, h]) => {
                            f64::from_le_bytes([*a, *b, *c, *d, *e, *f, *g, *h]) as f32
                        }
                        (false, [a]) => (*a as f32 - 128.) / 128.,
                        (false, [a, b]) => i16::from_le_bytes([*a, *b]) as f32 / 32768.,
                        (false, [a, b, c]) => {
                            i32::from_le_bytes([0, *a, *b, *c]) as f32 / 2147483648.
                        }
                        (false, [a, b, c, d]) => {
                            i32::from_le_bytes([*a, *b, *c, *d]) as f32 / 2147483648.
                        }
                        _ => 0.,
                    })
                    .filter(|x| x.is_finite())
                    .sum::<f32>()
                    / self.channels as f32
            })
            .collect()
    }
}

// 所有位置都是当前未暂停区间内的目标帧号。只缓存尚未写出的音频。
#[derive(Default)]
pub struct Track {
    queue: VecDeque<f32>,
    head: i64,
    next: Option<f64>,
}
impl Track {
    pub fn packet(&mut self, stamp: f64, rate: u32, data: &[f32]) {
        if data.is_empty() {
            return;
        }
        // 连续包保留小数相位，用包时间戳慢慢校正晶振偏差。长时间无包则按真实时间重新定位。
        let (start, adjust) = match self.next {
            Some(t) if (t - stamp).abs() < RATE as f64 * 0.004 => {
                (t, ((stamp - t) * 0.04).clamp(-0.5, 0.5))
            }
            _ => (stamp, 0.),
        };
        let end = start + data.len() as f64 * RATE as f64 / rate as f64 + adjust;
        self.next = Some(end);
        let first = start.round() as i64;
        let last = end.round() as i64;
        if last <= self.head || last <= first || first > self.head + RATE as i64 * 2 {
            return;
        }
        let offset = (first - self.head).max(0) as usize;
        if self.queue.len() < offset {
            self.queue.resize(offset, 0.)
        }
        let step = data.len() as f64 / (last - first) as f64;
        for i in first.max(self.head + self.queue.len() as i64)..last {
            let pos = (i - first) as f64 * step;
            let idx = pos as usize;
            let sample = if step <= 1. {
                let a = data[idx];
                a + (data[(idx + 1).min(data.len() - 1)] - a) * pos.fract() as f32
            } else {
                // 降采样按区间覆盖比例积分，避免直接抽点。
                let stop = (pos + step).min(data.len() as f64);
                let mut sum = 0.;
                for j in idx..stop.ceil() as usize {
                    sum += data[j] * (stop.min((j + 1) as f64) - pos.max(j as f64)) as f32;
                }
                sum / step as f32
            };
            self.queue.push_back(sample);
        }
    }
    fn pop(&mut self) -> f32 {
        self.head += 1;
        self.queue.pop_front().unwrap_or_default()
    }
}
#[derive(Default)]
pub struct Mixer {
    pub tracks: [Track; 2],
    pub peaks: [f32; 2],
}
fn limit(v: f32) -> i16 {
    let a = v.abs();
    let gain = if a < 0.8 {
        a
    } else {
        0.8 + 0.2 * ((a - 0.8) * 5.).tanh()
    };
    (gain * v.signum() * 32767.).round() as i16
}
impl Mixer {
    pub fn render(&mut self, until: i64) -> Vec<u8> {
        let mut block = Vec::new();
        while self.tracks[0].head < until {
            let mut sum = 0.;
            for (t, peak) in self.tracks.iter_mut().zip(&mut self.peaks) {
                let s = t.pop();
                *peak = peak.max(s.abs());
                sum += s;
            }
            block.extend(limit(sum).to_le_bytes());
        }
        block
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pcm_and_float() {
        let mut fmt = Format {
            rate: 48000,
            channels: 2,
            width: 2,
            float: false,
        };
        assert_eq!(fmt.decode(&[0, 64, 0, 0]), [0.25]);
        fmt.width = 3;
        fmt.channels = 1;
        assert_eq!(fmt.decode(&[0, 0, 192]), [-0.5]);
        fmt.width = 4;
        fmt.float = true;
        assert_eq!(fmt.decode(&0.75_f32.to_le_bytes()), [0.75]);
    }
    #[test]
    fn resample_both_directions() {
        for rate in [16000, 44100, 48000, 96000] {
            let mut track = Track::default();
            for i in 0..100 {
                track.packet(
                    (i * RATE / 100) as f64,
                    rate,
                    &vec![0.5; rate as usize / 100],
                )
            }
            assert_eq!(track.queue.len(), RATE as usize);
            assert!(track.queue.iter().all(|s| (*s - 0.5).abs() < 0.0001));
        }
    }
    #[test]
    fn silence_gap_does_not_delay_mic() {
        let mut m = Mixer::default();
        m.tracks[1].packet(0., RATE, &[0.25; 200]);
        let mut bytes = m.render(120);
        m.tracks[0].packet(160., RATE, &[0.25; 40]);
        bytes.extend(m.render(240));
        let samples = bytes
            .chunks_exact(2)
            .map(|p| i16::from_le_bytes([p[0], p[1]]))
            .collect::<Vec<_>>();
        assert_eq!(&samples[..160], &[8192; 160]);
        assert_eq!(&samples[160..200], &[16384; 40]);
        assert_eq!(&samples[200..], &[0; 40]);
    }
    #[test]
    fn two_clocks_across_silence() {
        let mut mix = Mixer::default();
        let mut total = 0;
        // 两分钟，每十秒系统端停发五秒，麦克风的硬件时钟每秒快 100 微秒。
        for i in 0..12000 {
            let t = i as f64 * 240.;
            if i % 1000 < 500 {
                mix.tracks[0].packet(t, 48000, &[0.25; 480]);
            }
            mix.tracks[1].packet(t * 0.9999, 44100, &[0.25; 441]);
            let block = mix.render((i + 1) * 240 - 2880);
            total += block.len();
            if i > 12 {
                let expected = if (i - 12) % 1000 < 500 { 16384 } else { 8192 };
                assert_eq!(i16::from_le_bytes([block[240], block[241]]), expected);
            }
        }
        total += mix.render(120 * RATE as i64).len();
        assert_eq!(total, 120 * RATE as usize * 2);
    }
    #[test]
    fn dual_peak_does_not_wrap() {
        assert!(limit(1.2) > limit(0.8));
        assert!(limit(2.) > 32000);
        assert!(limit(-2.) < -32000);
    }
}
