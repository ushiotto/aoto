//! 録音・演奏の記録・モニター。

use std::sync::Arc;
use std::time::Duration;

use aoto_app::{Document, InputEnd};
use aoto_core::{Beats, ClipId, SampleRate, TakeEnd, TrackId};
use aoto_engine::jot::{Jot, JotOrder};
use aoto_engine::marks::PlayedMark;
use aoto_engine::monitor::Dial;
use aoto_engine::record::AskedAt;
use aoto_ipc::{AudioRefusal, AudioRefusalReason, MonitorState, Monitoring};
use aoto_recording::{Husk, Reel};

use crate::audio::Desk;
use crate::audio_input::{self, order, Wish};
use crate::scroll::{jot_room, room, Reader, Scroll};

use super::resolve::refusal;
use super::Controller;

#[cfg(doc)]
use crate::audio_input::Inputs;
#[cfg(doc)]
use aoto_app::Sound;

impl Controller {
    /// 入力の音を聞いているか。
    pub(super) fn monitoring(&self) -> Monitoring {
        let consent = self.consents.now();
        let state = match (self.consents.lost(), consent) {
            (Some(refusal), _) => MonitorState::Failed {
                refusal: refusal.clone(),
            },
            (None, None) => MonitorState::Off,
            (None, Some(_)) if !self.inputs.is_wanted() => MonitorState::Idle,
            (None, Some(consent)) if self.inputs.is_heard(consent) => MonitorState::On,
            (None, Some(_)) => MonitorState::Opening,
        };
        let dial = self.inputs.dial().filter(|_| consent.is_some());
        let latency = dial.filter(|_| state == MonitorState::On);
        let latency = latency.and_then(|dial| {
            let ahead = u64::from(self.ahead) * 1_000_000 / u64::from(self.rate().hz());
            let whole = dial.latency()? + Duration::from_micros(ahead);
            // 切り上げる: 短く言わない。
            u32::try_from(whole.as_micros().div_ceil(1_000)).ok()
        });
        Monitoring {
            state,
            latency_ms: latency,
            underruns: dial.map_or(0, Dial::underruns),
            overruns: dial.map_or(0, Dial::overruns),
            turn: self.consents.turn(),
        }
    }

    /// 聞いているかが、前に知らせたものから変わっていたら知らせる。遅れは、時計のずれで少しずつ動くので、2 ms を超えて
    /// 変わったときだけ。
    fn tell_monitoring(&mut self) {
        let now = self.monitoring();
        let told = &self.told_monitoring;
        let near = match (now.latency_ms, told.latency_ms) {
            (Some(now), Some(told)) => now.abs_diff(told) <= 2,
            (now, told) => now == told,
        };
        let same = Monitoring {
            latency_ms: told.latency_ms,
            ..now.clone()
        } == *told;
        if !(near && same) {
            self.told_monitoring = now;
            self.touch();
        }
    }

    /// 入力の音を、`document` のあいだ聞く。`turn` は、頼んだ人が見ていた番号。もう聞いていれば、何も変えない。
    ///
    /// # Errors
    ///
    /// 出力の流れが動いていないか、入力を決められない。何も変えていない (マイクも開いていない)。
    pub(super) fn listen(&mut self, turn: u32, document: &Document) -> Result<(), AudioRefusal> {
        // 届いていて、まだ読んでいない「入力を失った」を、先に読む: 失う前の番号の依頼を通さない。
        self.tend_input(document);
        if turn != self.consents.turn() {
            return Err(AudioRefusal::stale_listen(Some(self.consents.turn())));
        }
        if self.live.is_none() {
            return Err(refusal(
                AudioRefusalReason::NotPlaying,
                "the audio output is not running, so there is nothing to hear the input \
                 through: see audio-status, then audio-restart"
                    .to_owned(),
            ));
        }
        let devices = audio_input::list(&mut *self.backend)?;
        audio_input::resolve(&self.settings.input, &devices)?;
        self.consents.give(document.generation());
        self.tend_input(document);
        Ok(())
    }

    /// 録音のための入力を開き始める。
    ///
    /// # Errors
    ///
    /// 出力の流れが動いていない、入力を決められない、前の入力が閉じきっていない。何も開いていない。
    pub fn start_recording(&mut self, document: &Document) -> Result<Reel, AudioRefusal> {
        self.tend_input(document);
        let Some(live) = &self.live else {
            return Err(refusal(
                AudioRefusalReason::NotPlaying,
                "the audio output is not running, and a recording follows its clock: see \
                 audio-status, then audio-restart"
                    .to_owned(),
            ));
        };
        let rate = live.resolved.config.sample_rate;
        let wish = Wish {
            settings: &self.settings.input,
            output_rate: rate,
            document: document.generation(),
        };
        let reel = (self.inputs).start(&mut *self.backend, &mut self.consents, wish)?;
        Ok(reel)
    }

    /// 録音を、次の境で終えるよう頼む。
    pub fn stop_recording(&mut self) {
        let desk = self
            .live
            .as_mut()
            .and_then(|live| live.wire.returned.desk());
        self.inputs.stop(desk);
    }

    /// 録音は終わった ([`Sound::end_recording`])。
    pub fn end_recording(&mut self, husk: Husk) -> InputEnd {
        let desk = self
            .live
            .as_mut()
            .and_then(|live| live.wire.returned.desk());
        self.inputs.end(&mut self.consents, desk, husk)
    }

    /// 演奏の印を頼む ([`Sound::start_performance`])。
    ///
    /// # Errors
    ///
    /// 出力の流れが動いていないか、前の演奏の列が返ってきていない。何も頼んでいない。
    pub fn start_performance(&mut self, document: &Document) -> Result<(), AudioRefusal> {
        let not_playing =
            |message: &str| refusal(AudioRefusalReason::NotPlaying, message.to_owned());
        let live = self.live.as_mut().ok_or_else(|| {
            not_playing(
                "the audio output is not running, and a performance follows its clock: see \
                 audio-status, then audio-restart",
            )
        })?;
        let transport = document.session().runtime().transport();
        let asked = AskedAt {
            document: document.generation(),
            starts: transport.starts(),
            seeks: transport.seeks(),
            stops: transport.stops(),
        };
        let (scroll, marks) = Scroll::new(room(SampleRate::clamped(live.wire.sample_rate)));
        let desk = live.wire.returned.desk();
        if !desk.is_some_and(|desk| desk.mark(asked, scroll)) {
            return Err(not_playing(
                "the audio output has not finished with the last performance yet: try again",
            ));
        }
        self.marks = Some(Reader::new(marks, Arc::clone(&live.wire.link)));
        Ok(())
    }

    /// 演奏の印を、いま終える ([`Sound::end_performance`])。
    pub fn end_performance(&mut self, why: TakeEnd) -> Vec<PlayedMark> {
        let left = self.marks.take().map(|reader| reader.finish(why));
        if let Some(desk) = self.marking_desk() {
            desk.cancel_marking();
        }
        left.unwrap_or_default()
    }

    /// 弾いた鍵の印を頼む ([`Sound::start_notes`])。
    ///
    /// # Errors
    ///
    /// 出力の流れが動いていないか、前の列が返ってきていない。何も頼んでいない。
    pub fn start_notes(
        &mut self,
        document: &Document,
        track: TrackId,
        into: Option<ClipId>,
    ) -> Result<(), AudioRefusal> {
        let not_playing =
            |message: &str| refusal(AudioRefusalReason::NotPlaying, message.to_owned());
        let live = self.live.as_mut().ok_or_else(|| {
            not_playing(
                "the audio output is not running, and notes are recorded as they sound: see \
                 audio-status, then audio-restart",
            )
        })?;
        let rolling = (live.wire.link.progress()).is_some_and(|progress| progress.rolling);
        let when = order(document, rolling);
        let (scroll, jots) = Scroll::new(jot_room());
        let desk = live.wire.returned.desk();
        if !desk.is_some_and(|desk| desk.jot(JotOrder { when, track, into }, scroll)) {
            return Err(not_playing(
                "the audio output has not finished with the last recording of notes yet: try again",
            ));
        }
        self.jots = Some(Reader::new(jots, Arc::clone(&live.wire.link)));
        Ok(())
    }

    /// 弾いた鍵の印を、終えるところで終える ([`Sound::stop_notes`])。
    pub fn stop_notes(&mut self) {
        if let Some(desk) = self.marking_desk() {
            desk.stop_jotting();
        }
    }

    /// 弾いた鍵の印を、いま終える ([`Sound::end_notes`])。
    pub fn end_notes(&mut self, why: TakeEnd) -> Vec<Jot> {
        let left = self.jots.take().map(|reader| reader.finish(why));
        if let Some(desk) = self.marking_desk() {
            desk.cancel_jotting();
        }
        left.unwrap_or_default()
    }

    /// 届いている弾いた鍵の印 ([`Sound::noted`])。
    pub fn noted(&mut self) -> Vec<Jot> {
        if let Some(desk) = self.marking_desk() {
            desk.reclaim_scrolls();
        }
        self.jots.as_mut().map_or_else(Vec::new, Reader::read)
    }

    /// 書き取っている最中の、いまの拍 ([`Sound::noting_at`])。
    pub fn noting_at(&self) -> Option<Beats> {
        self.live.as_ref()?.wire.link.progress()?.jotting
    }

    fn marking_desk(&mut self) -> Option<&mut Desk> {
        self.live.as_mut()?.wire.returned.desk()
    }

    /// 届いている演奏の印 ([`Sound::performed`])。
    pub fn performed(&mut self) -> Vec<PlayedMark> {
        if let Some(desk) = self.marking_desk() {
            desk.reclaim_scrolls();
        }
        self.marks.as_mut().map_or_else(Vec::new, Reader::read)
    }

    /// 録音の入力の世話 ([`Inputs::tend`])。
    pub(super) fn tend_input(&mut self, document: &Document) {
        let live = self.live.as_mut();
        let rolling = live.as_ref().is_some_and(|live| {
            let progress = live.wire.link.progress();
            progress.is_some_and(|progress| progress.rolling)
        });
        // 別の文書になったら、頼まれていないところへ戻る。
        self.consents.keep_to(document.generation());
        let rate = live.as_ref().map(|live| live.resolved.config.sample_rate);
        let desk = live.and_then(|live| live.wire.returned.desk());
        let mut strips = document
            .session()
            .project()
            .tracks
            .iter()
            .map(|it| it.strip);
        let wanted = strips.any(|strip| strip.monitor.listens(strip.armed));
        let source = rate.filter(|_| wanted).map(|output_rate| Wish {
            settings: &self.settings.input,
            output_rate,
            document: document.generation(),
        });
        let heard = self.consents.now().zip(source);
        let consents = &mut self.consents;
        (self.inputs).tend(
            &mut *self.backend,
            consents,
            desk,
            (document, rolling),
            heard,
        );
        self.tell_monitoring();
    }

    /// 録音の入力を持っていないか (テストが、片づいたことを見る)。
    #[cfg(test)]
    pub const fn input_is_idle(&self) -> bool {
        self.inputs.is_idle()
    }
}
