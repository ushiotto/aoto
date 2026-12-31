//! メトロノームの音を、曲の音と同じだけ遅らせて出す。
//!
//! 遅れのあるデバイスが 1 つでもあれば、どのトラックの音も、起きるフレームから同じだけ遅れて出る ([`crate::route`])。
//! メトロノームはチェーンを通らないので、そのままでは音符より早く鳴る。同じ長さの線を通して、そろえる。
//! 遅れがなければ、線は通らない。線は、エンジンを作るときに、上限 ([`max_compensation_frames`]) まで確保しておく。

use std::borrow::Cow;

use aoto_core::{SampleFrame, SampleRate};

use crate::route::{max_compensation_frames, Line, Tap};
use crate::timeline::Timeline;
use crate::transport::Click;
use aoto_core::Meter;

/// 1 度に作るフレーム数。
const CHUNK: usize = 256;

pub(crate) struct Metronome {
    click: Click,
    line: Line,
    tap: Tap,
    /// 直前のブロックで、鳴らす拍があったか。
    running: bool,
}

/// 1 ブロックに鳴らすもの: 時計 (鳴らさないなら `None`)、拍子、音量、ブロックの先頭のフレーム。
pub(crate) struct Beat<'a> {
    pub(crate) clock: Option<&'a Timeline>,
    pub(crate) meter: Cow<'a, Meter>,
    pub(crate) gain: f64,
    pub(crate) start: SampleFrame,
}

impl Metronome {
    pub(crate) fn new(rate: SampleRate) -> Self {
        Self {
            click: Click::new(),
            line: Line::new(max_compensation_frames(rate)),
            tap: Tap::at(0),
            running: false,
        }
    }

    /// 鳴っている音を、その場で切る。確保も解放もしない。
    pub(crate) const fn cut(&mut self) {
        self.click.cut();
        self.line.clear();
        self.tap.settle();
    }

    /// 曲の音の遅れが `latency` になった。
    pub(crate) fn aim(&mut self, latency: u32) {
        if self.tap.aims_at(latency) {
            // 中身が同じ計画がもう 1 度届いても、つなぎ替えの途中は、そのまま進む。
            return;
        }
        if !self.is_sounding() {
            self.line.clear();
            self.tap = Tap::at(latency);
            return;
        }
        if self.tap.is_direct() {
            // 線を通していなかった: いま鳴っている音の、ここまでのぶんは入っていない。
            self.line.clear();
        }
        self.tap.aim(latency);
    }

    /// 鳴っている音か、これから出てくる音があるか。
    pub(crate) fn is_sounding(&self) -> bool {
        self.click.is_sounding() || !self.line.is_quiet_for(self.tap.longest())
    }

    /// `out` (ステレオ interleaved) に足す。鳴らす拍も、鳴っている音もなければ、触らない。
    pub(crate) fn render(&mut self, beat: &Beat<'_>, rate: SampleRate, out: &mut [f32]) {
        if !self.is_sounding() {
            if beat.clock.is_none() {
                self.running = false;
                return;
            }
            if !self.running {
                // 鳴らすものがないあいだ、つなぎ替えがどこまで進んだかは、ブロックの切り方による。だから、着いたところから始める。
                self.line.clear();
                self.tap.settle();
            }
        }
        self.running = beat.clock.is_some();
        let hz = f64::from(rate.hz());
        let click = |click: &mut Click, start: SampleFrame, out: &mut [f32]| {
            click.render(beat.clock, &beat.meter, beat.gain, hz, start, out);
        };
        if self.tap.is_direct() {
            click(&mut self.click, beat.start, out);
            return;
        }
        let mut start = beat.start;
        for chunk in out.chunks_mut(CHUNK * 2) {
            let (mut dry, mut now, mut late) = (
                [[0.0f32; 2]; CHUNK],
                [[0.0f64; 2]; CHUNK],
                [[0.0f64; 2]; CHUNK],
            );
            let frames = chunk.len() / 2;
            let (Some(dry), Some(now), Some(late)) = (
                dry.get_mut(..frames),
                now.get_mut(..frames),
                late.get_mut(..frames),
            ) else {
                return;
            };
            click(&mut self.click, start, dry.as_flattened_mut());
            for (now, dry) in now.iter_mut().zip(dry.iter()) {
                *now = dry.map(f64::from);
            }
            self.tap.read(&self.line, now, late, rate);
            self.line.push(now);
            crate::mix(late, chunk);
            start = start.saturating_add(u64::try_from(frames).unwrap_or(0));
        }
    }
}
