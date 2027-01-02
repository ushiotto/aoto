//! 音声スレッドが最後に言ったことを読む: 位置・鳴っているもの・メーター。

use aoto_app::{Acknowledged, Document};
use aoto_core::{DeviceId, LaunchReport, SampleRate};
use aoto_engine::launch::Launches;
use aoto_engine::loudness::heard;
use aoto_engine::meters::{Level, Missing, Reading};
use aoto_engine::route::key_waits;
use aoto_engine::transport::Resume;
use aoto_ipc::{AudioRefusal, AudioRefusalReason, Heard, LiveLoudness, Meter, Meters, Reduction};

use super::resolve::refusal;
use super::{unix_ms, Controller, Correction, DEFAULT_SAMPLE_RATE};

#[cfg(doc)]
use crate::audio_control::Live;
#[cfg(doc)]
use aoto_app::Sound;

#[expect(
    clippy::cast_possible_truncation,
    reason = "見せる値。大きさは、f32 で足りる細かさ"
)]
fn loudness_of(heard: heard::Heard) -> LiveLoudness {
    let short = |own: Option<f64>| own.map(|own| own as f32);
    LiveLoudness {
        momentary_lufs: short(heard.momentary),
        short_term_lufs: short(heard.short_term),
        integrated_lufs: short(heard.integrated),
        true_peak_db: short(heard.true_peak),
        missing_ms: u32::try_from(heard.missed.saturating_mul(100)).unwrap_or(u32::MAX),
    }
}

impl Controller {
    /// 動いている流れが、次に鳴らす拍 (テストが、流れを止めずに見る)。まだ計画を当てていなければ、続けるところの拍。
    #[cfg(test)]
    pub fn heard_beats(&self) -> Option<aoto_core::Beats> {
        let live = self.live.as_ref()?;
        let carried = || self.resume.map(|(resume, _)| resume);
        let resume = live.wire.link.progress().map(|progress| progress.resume);
        resume
            .or_else(carried)
            .map(|resume| resume.position.beats())
    }

    /// 動いている流れの、コールバックとの受け渡し (テストが、音声スレッドの代わりに書く)。
    #[cfg(test)]
    pub fn link(&self) -> Option<std::sync::Arc<crate::audio::Link>> {
        let live = self.live.as_ref()?;
        Some(std::sync::Arc::clone(&live.wire.link))
    }

    /// 画面に位置を知らせるときが来ていれば真 (1 度だけ)。刻みのあとで呼ぶ。知らせる位置は [`playhead`](Self::playhead)。
    pub fn take_correction(&mut self) -> bool {
        let due = match self.correction {
            Correction::Settled => false,
            Correction::After(_) => !self.is_pending(),
            Correction::Now => true,
        };
        if due {
            self.correction = Correction::Settled;
        }
        // 待っていた起動・停止が起きたか、受け取られて始まる拍が決まった。
        let launches = self
            .reached()
            .map_or_else(Launches::default, |resume| resume.launches);
        let changed = launches.lanes != self.told.lanes;
        self.told = launches;
        due || changed
    }

    /// 音声スレッドが最後に書いたところ。いまの流れがまだ何も当てていなければ、前の流れが残したもの。
    fn reached(&self) -> Option<Resume> {
        let live = self.live.as_ref();
        let progress = live.and_then(|live| live.wire.link.progress());
        progress
            .map(|progress| progress.resume)
            .or_else(|| self.resume.map(|(resume, _)| resume))
    }

    /// `resume` のうち、`document` の起動の依頼についての報告。別の文書のものなら、何も当てていない。
    fn report_of(resume: &Resume, document: &Document) -> LaunchReport {
        if resume.document == document.generation() {
            resume.launches.report()
        } else {
            LaunchReport::default()
        }
    }

    /// `document` の起動の依頼を、音声スレッドがどこまで当てたか ([`Sound::launches`])。
    pub fn launches(&self, document: &Document) -> Acknowledged {
        Acknowledged {
            report: self.reached().map_or_else(LaunchReport::default, |resume| {
                Self::report_of(&resume, document)
            }),
            // 止めている途中の流れは、まだ依頼を当てるかもしれない。
            idle: self.live.is_none() && self.stopping.is_none(),
        }
    }

    /// 位置に関わる変更のうち、音声スレッドがまだ当てていないものがあるか。
    fn is_pending(&self) -> bool {
        let Correction::After(stamp) = self.correction else {
            return false;
        };
        let progress = self
            .live
            .as_ref()
            .and_then(|live| live.wire.link.progress());
        progress.is_none_or(|progress| progress.adopted < stamp)
    }

    /// `document` のトラックとマスターの、いま出ている音の大きさ。流れが動いていないか、流れがまだ `document` を
    /// 鳴らしていなければ、すべて無音。読むだけ (音声スレッドは待たせない)。音声スレッドの書き込みと重なって読めなければ、
    /// 同じ流れが同じ文書を鳴らしているときの、前に読めた値。
    ///
    /// # Errors
    ///
    /// 重なって読めず、前に読めた値もないとき ([`AudioRefusalReason::MetersBusy`])。無音とは答えない。
    pub fn meters(&mut self, document: &Document) -> Result<Meters, AudioRefusal> {
        let meter = |level: Level| {
            Meter::from_amplitude(level.peak, level.rms, level.over, level.non_finite)
        };
        let busy = |Missing| {
            refusal(
                AudioRefusalReason::MetersBusy,
                "the meters could not be read while the audio thread was writing them: \
                 try again"
                    .to_owned(),
            )
        };
        let rate = self.rate();
        let input = self.inputs.level().map_err(busy)?;
        let reading = self.reading(document).map_err(busy)?;
        let meters = Meters::of(
            document.session().project(),
            |track| {
                let level = reading.map(|reading| reading.track(track));
                meter(level.unwrap_or_default())
            },
            meter(reading.map_or_else(Level::default, Reading::master)),
            Self::reduction_of(document, rate, reading),
            input.map(meter),
        );
        self.take_loudness();
        let heard = self
            .live
            .as_ref()
            .and_then(|_| self.loud.of(document.generation()));
        Ok(Meters {
            preview: self.previews.meter(),
            loudness: heard.map(loudness_of),
            ..meters
        })
    }

    /// 流れから届いている大きさを受け取る。読む人がいなくても、列があふれないよう、刻みのたびに呼ぶ。
    pub(super) fn take_loudness(&mut self) {
        if let Some(live) = &mut self.live {
            for hop in live.wire.returned.measured() {
                self.loud.add(&hop);
            }
        }
    }

    /// 音声スレッドが最後に書いた再生位置と、いまの時刻。流れがまだ計画を当てていなければ、次に続けるところ
    /// (曲は動いていない)。どの流れも計画を当てたことがなければ `None`。数を読むだけ (待たない)。
    pub fn playhead(&self, document: &Document) -> Option<Heard> {
        let at_ms = (self.clock)();
        let progress = self
            .live
            .as_ref()
            .and_then(|live| live.wire.link.progress());
        if let Some(progress) = progress {
            return Some(Heard {
                position: progress.resume.position.beats(),
                rolling: progress.rolling,
                count_in_left: progress.count_in_left,
                played_seconds: Some(progress.played_seconds),
                at_ms,
                unix_ms: unix_ms(),
                grain_ms: self.grain_ms(),
                pending: self.is_pending(),
                launches: Self::report_of(&progress.resume, document),
            });
        }
        let (resume, _) = self.resume.as_ref()?;
        let state = document.session().runtime().transport();
        Some(Heard {
            position: resume.position_under(document.generation(), state).beats(),
            rolling: false,
            count_in_left: None,
            played_seconds: None,
            at_ms,
            unix_ms: unix_ms(),
            grain_ms: self.grain_ms(),
            pending: self.is_pending(),
            launches: Self::report_of(resume, document),
        })
    }

    /// `document` のコンプレッサーとリミッターが、いま下げている量。流れが動いていないか、まだ `document` を鳴らしていなければ 0。
    /// 書き込みと重なって読めなければ、[`Self::meters`] と同じく、前に読めた値。それもなければ、分からないので空 (0 とは言わない)。
    /// 数を読むだけ (待たない)。
    pub fn reductions(&mut self, document: &Document) -> Vec<Reduction> {
        let rate = self.rate();
        let Ok(reading) = self.reading(document) else {
            return Vec::new();
        };
        let project = document.session().project();
        Reduction::all(project, Self::reduction_of(document, rate, reading))
    }

    /// 流れが最後に書いたメーター。流れが動いていないか、まだ `document` を鳴らしていなければ `None`。読む人は 1 人 ([`Live::meters`])。
    fn reading(&mut self, document: &Document) -> Result<Option<&Reading>, Missing> {
        let Some(live) = &mut self.live else {
            return Ok(None);
        };
        live.meters
            .read(&live.wire.link.meters, document.generation())
    }

    /// 音声スレッドが最後に書いたブロックの長さ (ミリ秒、切り上げ)。数を読むだけ。
    fn grain_ms(&self) -> u64 {
        let frames = self
            .live
            .as_ref()
            .map_or(0, |live| live.wire.link.block_frames());
        (u64::from(frames) * 1_000).div_ceil(u64::from(self.rate().hz()))
    }

    /// 流れのサンプルレート。流れがなければ、画面が遅れを計算するのと同じ 48 kHz。
    pub fn rate(&self) -> SampleRate {
        let live = self.live.as_ref();
        SampleRate::clamped(
            live.map_or(DEFAULT_SAMPLE_RATE, |live| live.resolved.config.sample_rate),
        )
    }

    /// デバイスの、いま下げている量と、鍵を待っているフレーム数。
    fn reduction_of<'a>(
        document: &Document,
        rate: SampleRate,
        reading: Option<&'a Reading>,
    ) -> impl Fn(DeviceId) -> (f32, u32) + 'a {
        let waits = key_waits(document.session().project(), rate);
        move |device| {
            let wait = waits.iter().find(|(id, _)| *id == device);
            (
                reading.map_or(0.0, |reading| reading.reduction_db(device)),
                wait.map_or(0, |(_, wait)| *wait),
            )
        }
    }
}
