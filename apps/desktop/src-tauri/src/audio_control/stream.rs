//! 流れを開く・止める・立て直す。決まりは、親のモジュールの先頭のコメントにある。

use std::sync::Arc;
use std::time::{Duration, Instant};

use aoto_app::{Document, SoundFiles};
use aoto_core::{Generation, SampleFrame, SampleRate};
use aoto_engine::exchange::exchange;
use aoto_engine::meters::Follower;
use aoto_engine::plan::Planner;
use aoto_engine::transport::Resume;
use aoto_engine::voices::VOICES_PER_TRACK;
use aoto_ipc::{AudioEventKind, AudioFailure, AudioSettings, AudioState, DeviceChoice, RateChoice};

use crate::audio::{Fault, Link, Renderer};
use crate::audio_devices::OpenError;
use crate::long_sounds::LongSounds;

use super::resolve::{failure_of, resolve, Fit, Resolved};
use super::{
    Controller, Correction, Course, Live, Recovery, Retired, Watch, Wire, MAX_ATTEMPTS,
    PLAN_CAPACITY, STABLE_MS,
};

/// 曲が進むあいだ、これから鳴り始めるところを見直す間 (ミリ秒)。読む側が先に貸す 8 秒 ([`aoto_engine::larder::AHEAD_SECONDS`]) より、ずっと短い。
const LOOK_AHEAD_MS: u64 = 500;

/// `attempt` 度めの開き直しの前に待つ時間 (ミリ秒)。1 度めはすぐ、2 度めから 250 ms、倍々に、4 秒まで。
/// [`MAX_ATTEMPTS`] を超えたら、もうやらない (`None`)。
#[must_use]
pub fn delay_before(attempt: u32) -> Option<u64> {
    match attempt {
        0 => None,
        1 => Some(0),
        attempt if attempt <= MAX_ATTEMPTS => {
            Some(250u64.saturating_mul(1 << (attempt - 2).min(4)).min(4_000))
        }
        _ => None,
    }
}

/// エンジンが鳴らせなかったノートが `count` 個あったことを知らせる文。なければ `None`。
#[must_use]
pub fn refused_notes(count: u64) -> Option<String> {
    (count > 0).then(|| {
        format!(
            "audio: {count} notes were not played (more than {VOICES_PER_TRACK} sounding voices \
             of one track were replaced within 1 ms)"
        )
    })
}

/// 鳴らせなかったノートがあれば、標準エラーに 1 行書く (制御側で呼ぶ)。
fn report_refused(count: u64) {
    if let Some(line) = refused_notes(count) {
        crate::report(format_args!("{line}"));
    }
}

/// エンジンが消した、有限でない値の知らせ。なければ `None`。音は続くが、aoto の間違い。
#[must_use]
pub fn broken_frames(count: u64) -> Option<String> {
    (count > 0).then(|| {
        format!(
            "audio: aoto made broken numbers (NaN or infinity) in {count} frames and silenced them; \
             this is a bug in aoto, please report it"
        )
    })
}

/// 有限でない値があれば、標準エラーに 1 行書く (制御側で呼ぶ)。
fn report_broken(count: u64) {
    if let Some(line) = broken_frames(count) {
        crate::report(format_args!("{line}"));
    }
}

/// 止まった流れ (`from_rate` Hz) が残した `resume` を、`to_rate` Hz の流れが続けるところにする。
///
/// 位置・数えた拍・当てたものは、そのまま渡す (tick に満たない端数まで。新しい流れのエンジンは、最初のブロックの頭を、その拍にする)。
/// フレーム (再生を始めてからの時間) は、レートの比で直す。拍を、フレームから数え直すことはしない: テンポを変えた
/// あとの拍は、フレームからは求まらない。
#[must_use]
pub fn carry_over(resume: &Resume, from_rate: u32, to_rate: u32) -> Resume {
    let scaled =
        u128::from(resume.frame.get()) * u128::from(to_rate) / u128::from(from_rate.max(1));
    Resume {
        frame: SampleFrame::new(u64::try_from(scaled).unwrap_or(u64::MAX)),
        ..*resume
    }
}

impl Controller {
    /// 止まった流れのうち、デバイスの層がまだ手放していないものの数 (テストが、片づいたことを見る)。
    #[cfg(test)]
    pub fn retired(&self) -> usize {
        self.retired.len() + usize::from(self.stopping.is_some())
    }

    /// 起動する: いまの設定で流れを開き、`document` を鳴らす。開けなければ `failed` になり、開き直しを予定する。
    pub fn launch(&mut self, document: &Document) {
        self.launched = true;
        self.restart(document, AudioEventKind::Started);
    }

    /// `document` のいまの状態を鳴らす計画を作って、音声スレッドへ送る。待たない。流れがなければ、何もしない
    /// (開けたときに、そのときの文書の計画を作る)。古い計画は、音声スレッドが手放したあと、ここで解放する。
    pub fn publish(&mut self, document: &Document) {
        self.tend_input(document);
        // 計画を送る前に: 頭出しや編集で、再生位置の音が替わるなら、鳴らす側が着くより先に、読み始める。
        self.look_ahead_at = 0;
        self.look_ahead(document);
        let (previews, booth) = self.previews();
        let is_playing = document.session().runtime().transport().playing();
        let ended = previews.keep_to(booth, document.generation(), is_playing);
        if self.refit_preview(document, true) || ended {
            self.touch();
        }
        if let Some(live) = &mut self.live {
            let session = document.session();
            let plan = self.planner.plan_dubbed(
                document.generation(),
                session.project(),
                session.runtime(),
                (document.samples(), document.dub()),
            );
            // 前の計画が長い履歴をまだ持っていて、もう作れない。間の状態は飛ばし、解放できたあとの刻みで、そのときの文書の計画を作る。
            let plan = match plan {
                Ok(plan) => plan,
                Err(crowded) => {
                    self.unsent = Some(crowded);
                    return;
                }
            };
            self.unsent = None;
            self.ahead = plan.latency_frames();
            let course = Some(Course::of(&plan));
            if self.course != course {
                self.course = course;
                self.correction = Correction::After(plan.stamp());
            }
            live.wire.sender.send(plan);
        }
    }

    /// 曲の拍を待っている試し聞きを、いまの曲のテンポに合わせる ([`Previews::refit`](crate::previews::Previews::refit))。
    fn refit_preview(&mut self, document: &Document, changed: bool) -> bool {
        let tempo = document.session().project().song_tempo();
        let (previews, booth) = self.previews();
        previews.refit(booth, &tempo, changed)
    }

    /// 片づけの刻み。待ちの計画を送り、戻ってきた計画を解放し、流れが届けた知らせと、デバイスのいまの形を読んで、
    /// 要れば立て直す。予定した開き直しの時刻が来ていれば、やる。デバイスの一覧は、立て直すときにしか調べない。
    pub fn tick(&mut self, document: &Document) {
        let now = (self.clock)();
        self.settle();
        self.take_loudness();
        self.tend_input(document);
        let (previews, booth) = self.previews();
        let meter = document.session().project().meter();
        let changed = previews.tick(booth, Duration::from_millis(now), &meter);
        if self.refit_preview(document, false) || changed {
            self.touch();
        }
        let Some(live) = &mut self.live else {
            if self.recovery.due.is_some_and(|due| now >= due) {
                self.recovery.due = None;
                self.recover(document);
            } else {
                self.watch_the_default(document);
            }
            return;
        };
        live.wire.sender.reclaim();
        if let Some(booth) = live.wire.returned.booth() {
            booth.reclaim();
        }
        if self.unsent.is_some() {
            self.publish(document);
        }
        let Some(live) = &mut self.live else {
            return;
        };
        let signals = live.wire.link.faults.take();
        let config = &live.resolved.config;
        let follows_default = config.as_default;
        // 既定の出力として開いた流れには、レートが外から変えられたことが届かない。チャンネル数が変えられたことは、
        // どの流れにも届かない。自分で比べる。
        let shape = live.stream.device_shape();
        let rate_moved = shape.is_some_and(|shape| shape.sample_rate != config.sample_rate);
        let channels_moved = shape.is_some_and(|shape| shape.channels != config.channels);
        let device = config.device.clone();
        if signals.other > 0 {
            crate::report(format_args!("audio stream error ({} times)", signals.other));
        }
        report_refused(signals.refused);
        report_broken(signals.broken);
        if signals.xruns > 0 {
            self.xruns = self.xruns.saturating_add(signals.xruns);
            self.touch();
        }
        let cause = if signals.lost > 0 {
            Some((AudioEventKind::DeviceLost, AudioFailure::DeviceLost))
        } else if signals.permission_denied > 0 {
            Some((
                AudioEventKind::PermissionDenied,
                AudioFailure::PermissionDenied,
            ))
        } else if signals.config_changed > 0 || rate_moved {
            Some((AudioEventKind::RateChanged, AudioFailure::Invalidated))
        } else if channels_moved {
            Some((AudioEventKind::ChannelsChanged, AudioFailure::Invalidated))
        } else if signals.default_changed > 0 && follows_default {
            Some((AudioEventKind::DefaultChanged, AudioFailure::Invalidated))
        } else {
            None
        };
        // ここまで動き続けていたなら、回数を数え直す (この刻みで読んだ知らせにも、すぐ応じる)。
        if self.recovery.stable_at.is_some_and(|at| now >= at) {
            self.recovery = Recovery::default();
        }
        let Some((kind, reason)) = cause else {
            return;
        };
        self.close();
        self.state = AudioState::Failed { reason };
        if kind == AudioEventKind::RateChanged {
            self.follow_device_rate = Some(device);
        }
        self.recovery.stable_at = None;
        self.note(kind);
        if self.recovery.made == 0 {
            self.recover(document);
        } else {
            self.schedule();
        }
    }

    /// 少しずつ読む音を読むところ。
    pub fn long_sounds(&self) -> Arc<LongSounds> {
        Arc::clone(&self.long)
    }

    /// 刻みごとに、いまの文書の音声ファイルのあるところを受け取り、要るところを見直す ([`Controller::look_ahead`])。
    pub fn keep_reading(&mut self, files: SoundFiles, document: &Document) {
        self.sound_files = Some((document.generation(), files));
        self.look_ahead(document);
        let rate = self.live.as_ref().map(|live| live.wire.sample_rate);
        if let Some(rate) = rate.and_then(|rate| SampleRate::new(rate).ok()) {
            let now = self.long.reading().shown(rate);
            if now != self.long_now {
                self.long_now = now;
                self.touch();
            }
        }
    }

    /// 少しずつ読む音の、うまくいっていないこと (最後の刻みで確かめたもの)。
    pub(super) const fn long_trouble(&self) -> &aoto_ipc::LongSounds {
        &self.long_now
    }

    /// 少しずつ読む音の、これから要るところを、読む側に伝える。文書か流れが替わったらすぐ、曲が進むあいだは [`LOOK_AHEAD_MS`] ごと。
    /// 開いたばかりの文書のファイルのあるところは、次の刻みで分かる。
    fn look_ahead(&mut self, document: &Document) {
        let now = (self.clock)();
        let Some(live) = self.live.as_ref().filter(|_| now >= self.look_ahead_at) else {
            return;
        };
        let own = |(of, _): &&(Generation, SoundFiles)| *of == document.generation();
        let Some((_, files)) = self.sound_files.as_ref().filter(own) else {
            return;
        };
        let Ok(rate) = SampleRate::new(live.wire.sample_rate) else {
            return;
        };
        let state = document.session().runtime().transport();
        // 開き直したばかりの流れは、前の流れが止まったところから続く。
        let carried = || self.resume.map(|(resume, _)| resume);
        let resume = live.wire.link.progress().map(|own| own.resume);
        let at = resume.or_else(carried).map_or(state.position(), |own| {
            own.position_under(document.generation(), state).beats()
        });
        let heard = (document.session().project(), document.samples());
        let files = files.clone();
        self.long.reading().follow(files, heard, (rate, at));
        self.long.wake(state.playing());
        self.look_ahead_at = now.saturating_add(LOOK_AHEAD_MS);
    }

    /// 開き直しを使い切ったあと、設定が「既定についていく」なら、既定の出力が替わったかを見る。替わっていたら、
    /// もう 1 度だけ試す (だめなら、また、替わるのを待つ)。
    fn watch_the_default(&mut self, document: &Document) {
        let Watch::Since(seen) = &self.watched_default else {
            return;
        };
        let default = self.backend.default_output();
        if default == *seen {
            return;
        }
        self.watched_default = Watch::Off;
        self.recovery = Recovery {
            made: MAX_ATTEMPTS.saturating_sub(1),
            ..Recovery::default()
        };
        self.note(AudioEventKind::DefaultChanged);
        self.recover(document);
    }

    /// 流れを止めて、いまの設定で開き直す (起動と `audio_restart`)。成功したら `succeeded` を出来事に残す。
    pub(super) fn restart(&mut self, document: &Document, succeeded: AudioEventKind) {
        self.follow_device_rate = None;
        self.recovery = Recovery::default();
        self.watched_default = Watch::Off;
        self.close();
        match self.attempt(document) {
            Ok(fell_back) => self.running(succeeded, fell_back),
            Err(failure) => self.failed(failure),
        }
    }

    /// 自分でやる開き直しを 1 度。
    fn recover(&mut self, document: &Document) {
        self.recovery.made = self.recovery.made.saturating_add(1);
        match self.attempt(document) {
            Ok(fell_back) => self.running(AudioEventKind::Recovered, fell_back),
            Err(failure) => {
                let known = self.state == AudioState::Failed { reason: failure };
                self.state = AudioState::Failed { reason: failure };
                if !known {
                    self.note(AudioEventKind::OpenFailed);
                }
                self.schedule();
            }
        }
    }

    /// 流れが開いた。
    pub(super) fn running(&mut self, kind: AudioEventKind, fell_back: bool) {
        self.state = AudioState::Running;
        self.settled();
        self.note(kind);
        if fell_back {
            self.note(AudioEventKind::SettingUnavailable);
        }
    }

    /// 流れが開いたので、開き直しの予定を消し、動き続けたら回数を数え直す時刻を決める。
    pub(super) fn settled(&mut self) {
        self.recovery.due = None;
        self.recovery.stable_at = Some((self.clock)().saturating_add(STABLE_MS));
        self.watched_default = Watch::Off;
    }

    /// 頼まれて開こうとして、開けなかった。それを 1 度めに数えて、開き直しを予定する。
    pub(super) fn failed(&mut self, reason: AudioFailure) {
        self.state = AudioState::Failed { reason };
        self.recovery = Recovery {
            made: 1,
            ..Recovery::default()
        };
        self.note(AudioEventKind::OpenFailed);
        self.schedule();
    }

    /// 次の開き直しを予定する。回数を使い切っていたら、やめて、出来事に残す。設定が「既定についていく」なら、
    /// いまの既定の出力を覚えておく (替わったら、もう 1 度だけ試す)。
    fn schedule(&mut self) {
        let now = (self.clock)();
        if let Some(delay) = delay_before(self.recovery.made.saturating_add(1)) {
            self.recovery.due = Some(now.saturating_add(delay));
            self.touch();
        } else {
            self.recovery.due = None;
            if self.settings.device == DeviceChoice::Default {
                self.watched_default = Watch::Since(self.backend.default_output());
            }
            self.note(AudioEventKind::GaveUp);
        }
    }

    /// いまの設定 (レートが外から変えられたデバイスなら、デバイスのいまのレート) で、流れを開く。
    /// 返すのは、選んであるレート・バッファ・組のどれかを、デバイスの既定に替えたか。
    pub(super) fn attempt(&mut self, document: &Document) -> Result<bool, AudioFailure> {
        let devices = self
            .backend
            .devices()
            .map_err(|_| AudioFailure::OpenFailed)?;
        let decide = |settings: &AudioSettings| {
            resolve(settings, &devices, Fit::BestEffort)
                .map_err(|refusal| failure_of(refusal.reason))
        };
        let mut resolved = decide(&self.settings)?;
        if self.follow_device_rate.as_deref() == Some(resolved.config.device.as_str()) {
            resolved = decide(&AudioSettings {
                sample_rate: RateChoice::Default,
                ..self.settings.clone()
            })?;
        }
        self.open(&resolved, document)
            .map_err(|error| error.failure)?;
        Ok(resolved.fell_back)
    }

    /// `resolved` の流れを開く。新しい受け渡しの対とエンジンを作り、`document` の計画を、開くレートで作って渡しておく。
    /// 呼ぶ前に、前の流れを止めておくこと ([`close`](Self::close))。前の流れが止まったと確かめられていなければ、開かない。
    pub(super) fn open(
        &mut self,
        resolved: &Resolved,
        document: &Document,
    ) -> Result<(), OpenError> {
        if !self.settle() {
            return Err(OpenError::new(
                AudioFailure::NotStopped,
                "the previous stream has not confirmed that it stopped",
            ));
        }
        let config = &resolved.config;
        let session = document.session();
        // 流れごとに作り直す: 前の流れの計画は、前の流れのエンジンのもの。
        let (planner, plan) = Planner::starting(
            config.sample_rate,
            document.generation(),
            session.project(),
            session.runtime(),
            (document.samples(), document.dub()),
        );
        self.planner = planner;
        self.unsent = None;
        let start = self
            .resume
            .map(|(resume, rate)| carry_over(&resume, rate, config.sample_rate));
        let link = Arc::new(Link::from(
            start.as_ref(),
            resolved.pair.unwrap_or_default(),
        ));
        let (mut sender, receiver) = exchange(PLAN_CAPACITY);
        let (renderer, mut returned) = Renderer::new(
            receiver,
            self.hub.attach(),
            config.sample_rate,
            usize::from(config.channels),
            Arc::clone(&link),
            self.consents.watch(),
        );
        let renderer = renderer.stocked(self.long.reading().stream());
        self.look_ahead_at = 0;
        let (course, stamp) = (Course::of(&plan), plan.stamp());
        // 最初のコールバックから鳴るよう、開く前に渡しておく。
        sender.send(plan);
        let stream = match self.backend.open(config, renderer, Arc::clone(&link)) {
            Ok(stream) => stream,
            Err(error) => {
                // 開けなかった。コールバックの中身は、デバイスの層が、ここ (呼んだスレッド) で捨てている:
                // 返ってきたエンジンと受け口、渡してあった計画を、ここで解放する。
                self.hub.detach();
                // まだ誰も聞いていないので、入力の側から預かったものはない。
                drop(returned.reclaim());
                sender.reclaim();
                return Err(error);
            }
        };
        // 開いている最中 (見張りを始める前) に既定の出力が替わっていても、デバイスの層は知らせてこない。
        // ここで 1 度確かめて、替わっていたら、次の刻みで移る。
        if config.as_default && self.backend.default_output().as_deref() != Some(&config.device) {
            link.faults.record(Fault::DefaultChanged);
        }
        self.course = Some(course);
        self.correction = Correction::After(stamp);
        self.live = Some(Live {
            stream,
            wire: Wire {
                sender,
                link,
                returned,
                sample_rate: config.sample_rate,
            },
            resolved: resolved.clone(),
            meters: Follower::default(),
        });
        Ok(())
    }

    /// 流れを止める: 止めるよう頼み、取っ手を捨て、コールバックが「止まった」と答えるのを、決めた時間まで待つ。
    /// 答えたら、コールバックが持っていたものを引き取る ([`settle`](Self::settle))。答えなければ、`stopping` に残る
    /// (次の流れは、開けない)。
    pub(super) fn close(&mut self) {
        self.take_loudness();
        self.loud.cut();
        let Some(Live { stream, wire, .. }) = self.live.take() else {
            return;
        };
        // 声は、流れと一緒に止まる (下げきる時間はない)。次の流れでは、鳴らし直さない。
        self.previews.stop(None);
        self.hub.detach();
        self.inputs.output_closed();
        wire.link.ask_to_stop();
        drop(stream);
        let asked = Instant::now();
        while !wire.link.stopped() && asked.elapsed() < self.close_wait {
            std::thread::sleep(Duration::from_micros(200));
        }
        self.stopping = Some(wire);
        self.settle();
    }

    /// 止めるよう頼んだ流れが「止まった」と答えていたら、コールバックが持っていたもの (エンジン、計画の受け口、残っていた
    /// 計画) を引き取って、ここで解放し、止まった位置を覚える。デバイスの層が手放した残りも、ここで捨てる。
    /// 返すのは、止まったと確かめられていない流れが、もう無いか。
    fn settle(&mut self) -> bool {
        self.retired.retain(|retired| !retired.released());
        let Some(wire) = self.stopping.take_if(|wire| wire.link.stopped()) else {
            return self.stopping.is_none();
        };
        let Wire {
            mut sender,
            link,
            mut returned,
            sample_rate,
        } = wire;
        // エンジンと受け口を、ここで解放する。受け口は、持っていた計画を帰りの列へ入れる。それを、送る口が解放する。
        if let Some(ear) = returned.reclaim() {
            self.inputs.regain(ear);
        }
        sender.reclaim();
        drop(sender);
        // 計画を 1 つも当てないまま止まった流れは、何も進めていない: その前の流れが残したものから続ける。
        if let Some(progress) = link.progress() {
            self.resume = Some((progress.resume, sample_rate));
        }
        self.correction = Correction::Now;
        let last = link.faults.take();
        self.xruns = self.xruns.saturating_add(last.xruns);
        report_refused(last.refused);
        report_broken(last.broken);
        let retired = Retired { link, returned };
        if !retired.released() {
            self.retired.push(retired);
        }
        true
    }
}
