//! 取り込む前の音を、曲のテンポで鳴らす: 音を全部読み、オーディオクリップ 1 つの曲を作って、エンジンで鳴らしたものを渡す。
//!
//! 高さは変わらない。伸び縮みは、取り込んでワープしたクリップと同じもの: ここに、別の伸ばし方はない。
//! テンポは、ファイルの名前に書いてあるものが先で、なければ推定。分からない音と、長すぎる音は、もとの速さのまま渡し、そう言う。

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use aoto_core::{AssetSource, Beats, Bpm, Command, Identity, Launch, Runtime, SampleRate, Session};
use aoto_engine::{render_blocks, Export};
use aoto_file::sounds::Listener;
use aoto_ipc::{OwnSpeed, PreviewTempo, Refusal, TempoEstimate, TempoMatch, TempoSource};
use aoto_pcm::{resident_bytes, Loader, Pcm, Samples, Shelf, SoundKey};

use crate::plays::{Beside, Play, Pulse};
use crate::{refusal, tempos, Error};

/// 合わせて鳴らす音の、長さの上限 (拍)。音をまるごと書き出してから鳴らすので、置けるクリップの上限より短く切って、待つ時間とメモリを
/// 抑える。これより長い音は、もとの速さで鳴らす。
const MOST_BEATS: f64 = 1_024.0;

/// 曲のテンポで鳴らすために読む音の、大きさの上限。
pub const IN_TIME_BYTES: u64 = 64 << 20;

/// 音を渡すときの、ひとかたまり (フレーム)。
const BLOCK: usize = 1_024;

/// どの音も、左右の 2 つで受け取る ([`Listener::hear`])。
const CHANNELS: u16 = 2;

/// 全部読むまで、渡さずに持っておく。大きすぎると分かったら、もとの速さで渡し始める。
struct Gather<'a> {
    to: &'a mut dyn Listener,
    told: &'a mut dyn FnMut(PreviewTempo, u64),
    rate: u32,
    frames: Vec<[f32; 2]>,
    passing: bool,
}

impl Gather<'_> {
    fn at_own_speed(&mut self, why: OwnSpeed) -> bool {
        (self.told)(PreviewTempo::Own { why }, 0);
        self.pass()
    }

    /// 持っているものを、そのまま渡す。
    fn pass(&mut self) -> bool {
        self.passing = true;
        let frames = std::mem::take(&mut self.frames);
        self.to.start(self.rate) && frames.chunks(BLOCK).all(|block| self.to.hear(block))
    }
}

impl Listener for Gather<'_> {
    fn start(&mut self, rate: u32) -> bool {
        self.rate = rate;
        true
    }

    fn hear(&mut self, frames: &[[f32; 2]]) -> bool {
        if self.passing {
            return self.to.hear(frames);
        }
        self.frames.extend_from_slice(frames);
        let bytes = resident_bytes(self.frames.len() as u64, CHANNELS);
        bytes <= IN_TIME_BYTES || self.at_own_speed(OwnSpeed::TooLong)
    }
}

impl Play {
    /// [`Play::run`] と同じだが、曲の `song` に合わせて鳴らしたものを、レート `rate` で渡す。`told` には、渡し始める前に 1 度、
    /// どの速さで鳴らすかと、はじめの拍が何フレームめ (`rate` で) に来るかを言う ([`first_beat`])。テンポが曲と同じ音は、ファイルの値のまま渡す。
    ///
    /// # Errors
    ///
    /// [`Play::run`] と同じ。
    pub fn run_in_time(
        self,
        (song, rate): (Beside, SampleRate),
        told: &mut dyn FnMut(PreviewTempo, u64),
        listener: &mut dyn Listener,
    ) -> Result<bool, Refusal> {
        let (path, pulse) = (self.path().to_owned(), self.pulse());
        let mut gather = Gather {
            to: listener,
            told,
            rate: 0,
            frames: Vec::new(),
            passing: false,
        };
        let whole = self.run(&mut gather)?;
        if !whole || gather.passing {
            return Ok(whole);
        }
        let render = || in_time(gather, &path, &pulse, song, rate);
        let ended = catch_unwind(AssertUnwindSafe(render)).unwrap_or(Err(Error::JobBroke));
        ended.map_err(|error| refusal(&error))
    }
}

/// 読み終わった音を、曲のテンポで渡す。
fn in_time(
    mut gather: Gather<'_>,
    path: &Path,
    pulse: &Pulse,
    beside: Beside,
    rate: SampleRate,
) -> Result<bool, Error> {
    let Some(pcm) = loaded(&gather) else {
        return Ok(gather.at_own_speed(OwnSpeed::TooLong));
    };
    let named = path.file_name().map(|name| name.to_string_lossy());
    let named = named.and_then(|name| Bpm::in_file_name(&name));
    // 名前のテンポで鳴らすだけなら、推定は要らない。曲の拍を待つなら、はじめの拍を知るために要る。
    let found = (named.is_none() || beside.beat.is_some())
        .then(|| tempos::estimate(pcm.beat(&(0..pcm.frames()))));
    let (from, by) = match (named, &found) {
        (Some(named), _) => (named, TempoSource::Name),
        (None, Some(TempoEstimate::Known { bpm, .. })) => (*bpm, TempoSource::Estimate),
        (None, Some(TempoEstimate::Unknown { why })) => {
            return Ok(gather.at_own_speed(OwnSpeed::NoTempo { why: *why }));
        }
        (None, None) => return Err(Error::JobBroke),
    };
    let song = beside.tempo;
    let first = found.and_then(|found| first_beat(&found, from, gather.rate, beside.bar));
    let lead = first.map_or(0, |beats| frames_of(beats, song, rate));
    let followed = PreviewTempo::Followed { from, by, song };
    if from == song {
        (gather.told)(followed, lead);
        return Ok(gather.pass());
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "上限があるので、2^53 よりずっと短い"
    )]
    let beats = pcm.frames() as f64 / f64::from(gather.rate) * from.get() / 60.0;
    // 終わりで頭へ戻って、また鳴り始めないように、音より必ず長くする。
    let length = beats.floor() + 1.0;
    if length > MOST_BEATS {
        return Ok(gather.at_own_speed(OwnSpeed::TooLong));
    }
    gather.frames = Vec::new();
    let (session, samples) = one_clip(pcm, (from, song), length)?;
    let project = session.project();
    let launch = Launch::Clip {
        track: 1.into(),
        scene: 1.into(),
    };
    let runtime = Runtime::launching(project, &[launch])?;
    let export = Export {
        samples: &samples,
        ..Export::PLAIN
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "正で、上限のある長さ"
    )]
    let frames = (beats * 60.0 / song.get() * f64::from(rate.hz())).ceil() as usize;
    (gather.told)(followed, lead);
    if !gather.to.start(rate.hz()) {
        return Ok(false);
    }
    let listener = gather.to;
    let heard = |block: &[f32]| {
        // 計算しているあいだも、答えないディスクとは見なさせない。
        pulse.work();
        if !pulse.is_cancelled() && listener.hear(block.as_chunks::<2>().0) {
            Ok(())
        } else {
            Err(())
        }
    };
    Ok(render_blocks(project, &runtime, rate.hz(), frames, export, heard).is_ok())
}

/// 弱起の長さの上限 (拍)。1 小節がこれより長くても、ここまで。音声スレッドは、待っているあいだ、この長さだけ先の曲を調べる: 64/1 の 1 小節 (256 拍) を
/// 短いループで折り返すと、64 フレームのブロックの 27 % を使った。拍子によらない天井にする。
const MOST_PICKUP: f64 = 32.0;

/// 音の頭から、はじめの拍までの長さ (拍)。頭から鳴らすなら `None`: 拍が分からないか、ゆれているか、鳴らすのに使うテンポ `from` と合わないか、
/// 1 小節 (`bar`) か [`MOST_PICKUP`] より後。
fn first_beat(found: &TempoEstimate, from: Bpm, rate: u32, bar: Beats) -> Option<f64> {
    let TempoEstimate::Known {
        bpm,
        first_frame: Some(first),
        steady: true,
        ..
    } = found
    else {
        return None;
    };
    #[expect(clippy::cast_precision_loss, reason = "音の長さには上限がある")]
    let beats = *first as f64 / f64::from(rate) * from.get() / 60.0;
    (TempoMatch::of(from, *bpm) == TempoMatch::Same && beats <= bar.to_f64().min(MOST_PICKUP))
        .then_some(beats)
}

/// テンポ `song` での `beats` 拍の長さ (いちばん近いフレーム)。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "正で、1 小節までの長さ"
)]
fn frames_of(beats: f64, song: Bpm, rate: SampleRate) -> u64 {
    (beats * 60.0 / song.get() * f64::from(rate.hz())).round() as u64
}

/// 鳴らせる形にした音。メモリが足りなければ `None`。
fn loaded(gather: &Gather<'_>) -> Option<Pcm> {
    let rate = SampleRate::new(gather.rate).ok()?;
    let mut loader = Loader::new(gather.frames.len() as u64, CHANNELS, rate)?;
    let mut block = Vec::with_capacity(BLOCK * 2);
    for frames in gather.frames.chunks(BLOCK) {
        block.clear();
        block.extend(frames.iter().flatten().map(|value| f64::from(*value)));
        loader.push(&block);
    }
    loader.finish()
}

/// 音 `pcm` をもとのテンポ `from` でワープした、長さ `length` 拍のクリップ 1 つだけの、テンポ `song` の曲。
fn one_clip(pcm: Pcm, (from, song): (Bpm, Bpm), length: f64) -> Result<(Session, Samples), Error> {
    let frames = pcm.frames() as u64;
    let source = AssetSource {
        name: "preview.wav".to_owned(),
        // 外へは出ない、仮の名前。大きさは、この長さの音が入るだけ。
        content: Identity::from_digest(resident_bytes(frames, CHANNELS), [0; 32]),
        channels: CHANNELS,
        sample_rate: pcm.rate().hz(),
        frames,
    };
    let (track, name) = (|| 1.into(), || "preview".to_owned());
    let mut session = Session::default();
    for command in [
        Command::TempoSet { bpm: song.get() },
        Command::AudioTrackAdd { name: name() },
        Command::SceneAdd { name: name() },
        Command::AssetAdd {
            source: Box::new(source.clone()),
        },
        Command::ClipSetAudio {
            track: track(),
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        },
        Command::ClipSetWarpTempo {
            track: track(),
            scene: 1.into(),
            bpm: from.get(),
        },
        Command::ClipSetLength {
            track: track(),
            scene: 1.into(),
            beats: length,
        },
    ] {
        session.dispatch(&command)?;
    }
    let bytes = resident_bytes(source.frames, CHANNELS);
    let mut shelf = Shelf::new(bytes);
    let room = shelf.reserve(bytes).map_err(|_| Error::JobBroke)?;
    (shelf.insert(room, source.content, pcm)).map_err(|_| Error::JobBroke)?;
    Ok((session, shelf.lend([SoundKey::from(&source)])))
}

#[cfg(test)]
#[path = "in_time_tests.rs"]
mod tests;
