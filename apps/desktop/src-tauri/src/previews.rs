//! 試し聞きの、制御側 ([`Previews`]) と、読む側 ([`preview_through`])。声そのものは [`aoto_engine::preview`]。
//!
//! ```text
//! sound_play ─▶ Previews::play ─ Errand (番号と Play) を置く ─▶ 読むスレッド ─ begin ─▶ 番号がまだ最後なら、声に渡して読み始める
//!                    ▲                                        └─ Pourer: レートを合わせて、列に入れる
//!                    └──────── read_ended (どう終わったか) ──────────┘
//! ```
//!
//! - **鳴るのは、最後の頼みだけ。** どの頼みにも番号があり、読むスレッドは、読み始める前に [`Previews::begin`] で、まだ最後の頼みかを尋ねる。
//!   続けて頼まれて、声に渡せる場所が空いていなければ、空くまで待つ: 最後の頼みは、黙って消えない。
//! - **止めるのは、読むスレッドを待たない。** 番号を替え、声を下げきらせるだけ。
//! - **曲に合わせる音は、曲の境界を待つ** ([`Now::beat`])。どの境界かは、音のテンポが分かるまで決まらないので、列は、そのとき ([`Previews::paced`])
//!   声に渡す。曲が止まったら、ここが終わらせる ([`Previews::keep_to`])。
//! - **読むスレッドは 1 本。** 答えないディスクで止まったら ([`aoto_app::Vigil`])、返るまで次の頼みを断る。もう 1 本は起こさない。
//! - **まだ読み始めていない頼みは、いちばん新しい 1 つだけを持つ。** 読むスレッドには、あると知らせるだけ。
//! - **0 dBFS の手前で止める**のは、判断した大きさと鳴る大きさを 1 つにしている [`aoto_engine::preview`]。ここは、超えると言われたら終える。
//! - **終わらせるのは、1 か所** ([`Now::end`])。どう終わっても、読むのをやめさせる: 誰も聞かない列の前で、読むスレッドが待ち続けない。
//! - どう終わったかを状態に出すのは、声が終わってから: 手前で止めた音も、そこまでは鳴っている。

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use aoto_app::{Beside, Listener, Play, Pulse, Vigil};
use aoto_core::{BarBeatTick, Generation, Grid, LaunchQuantize, Meter, SampleRate, Tempo};
use aoto_engine::boundary::Call;
use aoto_engine::preview::{Booth, Dial, Feeder, Level, Phase, Reel, Shift, LENT};
use aoto_ipc::{
    AudioRefusal, AudioRefusalReason, Preview, PreviewChange, PreviewMeter, PreviewSettings,
    PreviewSound, PreviewState, PreviewTempo, Refusal,
};

use crate::audio_control::Controller;

/// 列がいっぱいのとき、次に見るまでの時間。列は 2 秒ぶんあるので、空く前に起きれば足りる。
const REST: Duration = Duration::from_millis(10);
/// 声に渡せる場所が空くのを待つとき、次に見るまでの時間。コールバック 1 回で空く。
const PAUSE: Duration = Duration::from_millis(2);

/// 曲が変わらないのに、続けて作り直すのは、この回数まで。
const MOST_REMADE: u8 = 8;

/// 読むスレッドへの頼み。
pub struct Errand {
    turn: u32,
    play: Play,
}

fn decibels(peak: f32) -> Option<f32> {
    (peak > 0.0).then(|| 20.0 * peak.log10())
}

fn level(settings: PreviewSettings) -> Level {
    Level::new(f64::from(settings.level_db)).unwrap_or_default()
}

/// 読むのが、どう終わったか。
#[derive(Debug)]
enum Outcome {
    /// 終わりまで読んだか、頼まれてやめた。
    Done,
    TooLoud,
    Failed(Refusal),
}

/// 最後に頼まれた音。
struct Now {
    turn: u32,
    path: PathBuf,
    /// 頼まれたときの文書。替わったら止める。
    document: Generation,
    state: PreviewState,
    pulse: Pulse,
    /// 0 dBFS を超えても鳴らす。
    over: bool,
    /// 曲のテンポに合わせる。
    follow: bool,
    /// 曲の、どの境界を待つか。待たないなら `None`。鳴り始めたら、もう意味がない。
    beat: Option<LaunchQuantize>,
    /// 曲の境界を待つなら、同じ音をもう 1 度作るためのもの。待っているあいだにテンポが変わったら使う ([`Previews::refit`])。
    again: Option<Play>,
    /// 続けて何度作り直したか。
    remade: u8,
    /// まだ声に渡していない列。待つ境界は、テンポが分かるまで決まらない ([`Previews::paced`])。
    held: Option<Reel>,
    /// 曲のテンポに合わせるなら、どの速さで鳴らすか。
    tempo: Option<PreviewTempo>,
    /// 声に渡してからの数と、そのレート。
    dial: Option<(Dial, SampleRate)>,
    outcome: Option<Outcome>,
}

impl Now {
    /// 鳴っているか、これから鳴る。
    fn is_going(&self) -> bool {
        matches!(
            self.state,
            PreviewState::Reading | PreviewState::Waiting { .. } | PreviewState::Playing
        )
    }

    /// ここまでに読んだピーク (dBFS)。
    fn peak_db(&self) -> Option<f32> {
        decibels(self.dial.as_ref()?.0.seen())
    }

    /// 曲の境界を待つと決まっていて、まだ鳴り始めていない。
    fn is_waiting(&self) -> bool {
        let heard = self.dial.as_ref().map(|(dial, _)| dial.look().phase);
        self.is_going()
            && self.beat.is_some()
            && self.state != PreviewState::Playing
            && heard != Some(Phase::Playing)
    }

    /// まだ声に渡していない列があれば、渡す。
    fn hand_over(&mut self, booth: Option<&mut Booth>, call: Option<Call>) {
        let Some(reel) = self.held.take() else {
            return;
        };
        let played = booth.map(|booth| booth.play_on(self.document, call, reel));
        if !matches!(played, Some(Ok(()))) {
            // 流れが、もう別のもの。開き直した流れで、鳴らし直しはしない。
            self.end(PreviewState::Ended);
        }
    }

    /// もう鳴らさない。読んでいれば、やめさせる。
    fn end(&mut self, state: PreviewState) {
        self.state = state;
        self.held = None;
        self.again = None;
        self.pulse.cancel();
    }
}

/// [`Previews::begin`] の答え。
enum Begin {
    /// 読み始めてよい。
    Go(Box<Pourer>),
    /// 声に渡せる場所が、まだ空いていない。
    Wait,
    /// もう、鳴らす音ではない。
    Gone,
}

/// 試し聞きの設定と、いま。[`Controller`] が持つ。`booth` は、動いている流れのもの。
///
/// 状態を変えうるものは、変わったかを返す。
#[derive(Default)]
pub struct Previews {
    settings: PreviewSettings,
    turn: u32,
    now: Option<Now>,
    /// 読むスレッドに、`waiting` があると知らせる口。
    bell: Option<SyncSender<()>>,
    /// まだ読み始めていない頼み。
    waiting: Option<Errand>,
    /// 読むスレッドが、いま読んでいるもの。止めても、スレッドが返るまで残る。
    reading: Option<Vigil>,
}

impl Previews {
    pub fn new(settings: PreviewSettings) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }

    /// 頼みがあることを、これから、返した口に知らせる ([`read_next`])。
    pub fn connect(&mut self) -> Receiver<()> {
        // まだ聞かれていない知らせがあれば、足すことはない。
        let (bell, rung) = std::sync::mpsc::sync_channel(1);
        self.bell = Some(bell);
        rung
    }

    /// まだ読み始めていない頼みを、引き受ける。
    pub const fn next(&mut self) -> Option<Errand> {
        self.waiting.take()
    }

    pub const fn settings(&self) -> PreviewSettings {
        self.settings
    }

    pub fn status(&self) -> Preview {
        Preview {
            settings: self.settings,
            sound: self.now.as_ref().map(|now| {
                let look = now.dial.as_ref().map(|(dial, _)| dial.look());
                PreviewSound {
                    turn: now.turn,
                    path: now.path.clone(),
                    state: now.state.clone(),
                    peak_db: now.peak_db(),
                    samples_over_0db: look.map_or(0, |look| look.over),
                    gaps: look.map_or(0, |look| look.gaps),
                    tempo: now.tempo,
                }
            }),
        }
    }

    pub fn meter(&self) -> Option<PreviewMeter> {
        let now = self.now.as_ref()?;
        let (dial, rate) = now.dial.as_ref().filter(|_| now.is_going())?;
        let look = dial.look();
        Some(PreviewMeter {
            turn: now.turn,
            seconds: look.frames as f64 / f64::from(rate.hz()),
            peak_db: now.peak_db(),
            samples_over_0db: look.over,
            gaps: look.gaps,
        })
    }

    /// `play` を、`document` のあいだ鳴らす。前の音は止める。
    ///
    /// # Errors
    ///
    /// 出力の流れが動いていない、前の音のディスクが答えない。前の音は、そのまま。
    pub fn play(
        &mut self,
        booth: Option<&mut Booth>,
        play: Play,
        over: bool,
        document: Generation,
    ) -> Result<(), AudioRefusal> {
        let refuse = |reason, message: &str| {
            Err(AudioRefusal {
                reason,
                message: message.to_owned(),
            })
        };
        let Some(booth) = booth else {
            return refuse(
                AudioRefusalReason::NotPlaying,
                "the audio output is not running, so nothing can be heard: see audio-status, \
                 then audio-restart",
            );
        };
        if self.reading.as_ref().is_some_and(Vigil::is_stuck) {
            return refuse(
                AudioRefusalReason::SoundNotAnswering,
                "the disk of the sound before this one still does not answer: wait for it, or \
                 take the disk out",
            );
        }
        let follow = self.settings.follow_tempo;
        self.start(booth, play, (over, follow), document)
    }

    /// `play` を、`over` と `follow` で読み始めるように頼む。前の音は止める。
    fn start(
        &mut self,
        booth: &mut Booth,
        play: Play,
        (over, follow): (bool, bool),
        document: Generation,
    ) -> Result<(), AudioRefusal> {
        let turn = self.turn.wrapping_add(1);
        let song = play.song().filter(|_| follow);
        let now = Now {
            turn,
            path: play.path().to_owned(),
            document,
            state: PreviewState::Reading,
            pulse: play.pulse(),
            over,
            follow: song.is_some(),
            beat: song.and_then(|song| song.beat),
            again: song
                .filter(|song| song.beat.is_some())
                .map(|song| play.again(song)),
            remade: 0,
            held: None,
            tempo: None,
            dial: None,
            outcome: None,
        };
        let rung = self.bell.as_ref().map(|bell| bell.try_send(()));
        if matches!(rung, None | Some(Err(TrySendError::Disconnected(())))) {
            return Err(AudioRefusal::needs_app());
        }
        self.stop(Some(booth));
        self.waiting = Some(Errand { turn, play });
        self.turn = turn;
        self.now = Some(now);
        Ok(())
    }

    /// 止める。鳴っていなければ、何もしない。流れがもうなければ、読むのをやめさせるだけ。
    pub fn stop(&mut self, booth: Option<&mut Booth>) -> bool {
        self.end(booth, PreviewState::Ended)
    }

    fn end(&mut self, booth: Option<&mut Booth>, state: PreviewState) -> bool {
        let Some(now) = self.now.as_mut().filter(|now| now.is_going()) else {
            return false;
        };
        now.end(state);
        self.waiting = None;
        if let Some(booth) = booth {
            booth.stop();
        }
        true
    }

    /// 文書が `document` に替わっていたら、止める。曲の境界を待っていて、曲が止まったなら (`is_playing` でない)、鳴らさずに終える:
    /// 声は、境界が来るまで、いつまでも待つ。
    pub fn keep_to(
        &mut self,
        booth: Option<&mut Booth>,
        document: Generation,
        is_playing: bool,
    ) -> bool {
        let over = (self.now.as_ref())
            .is_some_and(|now| now.document != document || (!is_playing && now.is_waiting()));
        over && self.stop(booth)
    }

    /// 曲の境界を待っている音が、そこでの曲のテンポ `tempo` にもう合っていなければ、作り直す。間に合う境界から鳴る。`changed` なら、人が曲を変えた。
    ///
    /// 鳴り始めた音は切らない。見てから止めるまでのあいだに鳴り始めるかもしれないので、まだ待っているかは見ずに、やめさせられたか ([`Booth::withdraw`]) で決める。
    ///
    /// 変えていないのに何度も作り直すのは、作るあいだに境界が過ぎて、次の境界のテンポがまた違うとき。[`MOST_REMADE`] でやめて、合わないまま鳴らす。
    pub fn refit(&mut self, booth: Option<&mut Booth>, tempo: &Tempo, changed: bool) -> bool {
        let (Some(now), Some(booth)) = (self.now.as_ref().filter(|now| now.is_going()), booth)
        else {
            return false;
        };
        let due = now.dial.as_ref().and_then(|(dial, _)| dial.due());
        let song = now.again.as_ref().and_then(Play::song);
        let (Some(again), Some(song)) = (&now.again, song) else {
            return false;
        };
        let place = due.unwrap_or(song.place);
        let is_own = matches!(now.tempo, Some(PreviewTempo::Own { .. }));
        let remade = if changed { 0 } else { now.remade };
        let wanted = tempo.at(place);
        if is_own || wanted == song.tempo || remade >= MOST_REMADE {
            return false;
        }
        // まだ声に渡していないものは、鳴り始めない。
        if now.dial.is_some() && now.held.is_none() && !booth.withdraw() {
            return false;
        }
        let play = again.again(Beside {
            tempo: wanted,
            place,
            ..song
        });
        let (how, document) = ((now.over, now.follow), now.document);
        let begun = self.start(booth, play, how, document).is_ok();
        if let Some(now) = self.now.as_mut().filter(|_| begun) {
            now.remade = remade.saturating_add(1);
        }
        begun
    }

    /// 設定を変える。返すのは、設定か状態が変わったか。
    ///
    /// # Errors
    ///
    /// 変えるものがない、大きさが範囲の外。何も変えていない。
    pub fn set(
        &mut self,
        booth: Option<&mut Booth>,
        change: PreviewChange,
    ) -> Result<bool, AudioRefusal> {
        let refuse = |reason, message: &str| {
            Err(AudioRefusal {
                reason,
                message: message.to_owned(),
            })
        };
        if change == PreviewChange::default() {
            return refuse(
                AudioRefusalReason::EmptyChange,
                "sound-play-set needs something to change: --level, --on-choosing or \
                 --follow-tempo",
            );
        }
        let wanted = change.applied_to(self.settings);
        if !PreviewSettings::LEVELS.contains(&wanted.level_db) {
            return refuse(
                AudioRefusalReason::BadLevel,
                "the level of a preview is a whole number of dB from -70 to 0",
            );
        }
        let changed = wanted != self.settings;
        self.settings = wanted;
        let going = self.now.as_mut().filter(|now| now.is_going());
        let dial = going.and_then(|now| now.dial.as_mut());
        // まだ渡していない音には、渡すときの設定が効く。
        if dial.is_some_and(|(dial, _)| dial.set_level(level(wanted)).is_err()) {
            self.end(booth, PreviewState::TooLoud);
            return Ok(true);
        }
        Ok(changed)
    }

    /// 刻み。時刻 `now` に、声と、読むスレッドを見る。待っている境界は、`meter` で数えて言う。
    pub fn tick(&mut self, booth: Option<&mut Booth>, now: Duration, meter: &Meter) -> bool {
        if self.reading.as_mut().is_some_and(|vigil| vigil.look(now)) {
            let refusal = aoto_app::refusal(&aoto_app::Error::NotAnswering);
            return self.end(booth, PreviewState::Failed { refusal });
        }
        let Some(now) = self.now.as_mut().filter(|now| now.is_going()) else {
            return false;
        };
        let Some((dial, _)) = &now.dial else {
            return false;
        };
        let state = match dial.look().phase {
            Phase::Waiting => match dial.due().filter(|_| now.beat.is_some()) {
                Some(beat) => PreviewState::Waiting {
                    at: BarBeatTick::of(beat, meter),
                },
                None => return false,
            },
            Phase::Playing => PreviewState::Playing,
            Phase::Over => match now.outcome.take() {
                Some(Outcome::TooLoud) => PreviewState::TooLoud,
                Some(Outcome::Failed(refusal)) => PreviewState::Failed { refusal },
                Some(Outcome::Done) | None => PreviewState::Ended,
            },
        };
        let changed = state != now.state;
        if matches!(state, PreviewState::Playing | PreviewState::Waiting { .. }) {
            now.state = state;
        } else {
            now.end(state);
        }
        changed
    }

    /// 読むスレッドが、`turn` を読み始めようとしている。
    fn begin(&mut self, booth: Option<&mut Booth>, rate: SampleRate, turn: u32) -> Begin {
        let now = self.now.as_mut();
        let now = now.filter(|now| now.turn == turn && now.state == PreviewState::Reading);
        let (Some(now), Some(booth)) = (now, booth) else {
            return Begin::Gone;
        };
        booth.reclaim();
        if booth.lent() >= LENT {
            return Begin::Wait;
        }
        let (feeder, reel, dial) = booth.reel(level(self.settings), now.over);
        if now.beat.is_some() {
            now.held = Some(reel);
        } else if booth.play(now.document, reel).is_err() {
            return Begin::Wait;
        }
        now.dial = Some((dial, rate));
        self.reading = Some(Vigil::over(now.pulse.clone()));
        Begin::Go(Box::new(Pourer {
            feeder,
            rate,
            shift: None,
            out: Vec::new(),
            pulse: now.pulse.clone(),
            follow: now.follow,
        }))
    }

    /// 読むスレッドが、`turn` をどの速さで鳴らすかを決めた。はじめの拍は `lead` フレームめで、そこが境界に来るように、その分だけ前から鳴らす。まだ 1 つも鳴っていない。曲の境界を待つなら、ここで声に渡す:
    /// テンポの分かる音は、起動と同じ境界を、分からない音 (1 つだけの打音など) は、次の拍を待つ。
    fn paced(&mut self, booth: Option<&mut Booth>, turn: u32, (tempo, lead): (PreviewTempo, u64)) {
        let Some(now) = self.now.as_mut().filter(|now| now.turn == turn) else {
            return;
        };
        now.tempo = Some(tempo);
        let call = now.beat.map(|beat| match tempo {
            PreviewTempo::Followed { .. } => Call {
                grid: beat.grid(),
                ahead: lead,
            },
            PreviewTempo::Own { .. } => Call::from(Grid::Quarter),
        });
        now.hand_over(booth, call);
    }

    /// 読むスレッドが、`turn` から返った。
    fn read_ended(&mut self, booth: Option<&mut Booth>, turn: u32, outcome: Outcome) {
        self.reading = None;
        if let Some(now) = self.now.as_mut().filter(|now| now.turn == turn) {
            now.outcome = Some(outcome);
            // 速さが決まる前に読めなくなった。声に渡せば、ほかの音と同じに、刻みがわけを言って終える。
            now.hand_over(booth, None);
        }
    }
}

/// 読んだ音を、出力のレートにして、声の列に入れる。
struct Pourer {
    feeder: Feeder,
    rate: SampleRate,
    shift: Option<Shift>,
    /// 出力のレートにした、これから入れる音。
    out: Vec<[f32; 2]>,
    pulse: Pulse,
    /// 曲のテンポに合わせる。
    follow: bool,
}

impl Listener for Pourer {
    fn start(&mut self, rate: u32) -> bool {
        self.shift = Some(Shift::new(rate, self.rate));
        true
    }

    fn hear(&mut self, frames: &[[f32; 2]]) -> bool {
        if let Some(shift) = &mut self.shift {
            shift.push(frames, &mut self.out);
        }
        self.pour()
    }
}

impl Pourer {
    /// 用意した音を、すべて列に入れる。いっぱいか、声がまだ大きさを下げきっていなければ、読まずに休む。返すのは、続けるか。
    fn pour(&mut self) -> bool {
        let mut rest = self.out.as_slice();
        loop {
            let poured = self.feeder.pour(rest);
            rest = rest.get(poured.frames..).unwrap_or_default();
            if poured.too_loud {
                return false;
            }
            if rest.is_empty() {
                break;
            }
            if self.pulse.is_cancelled() {
                return false;
            }
            self.pulse.rest();
            std::thread::sleep(REST);
        }
        self.out.clear();
        true
    }

    /// 読むのが `read` で終わった。残りを列に入れ、どう終わったかを決める。
    fn conclude(&mut self, read: Result<bool, Refusal>) -> Outcome {
        let poured = match read {
            Ok(true) => {
                if let Some(shift) = self.shift.take() {
                    shift.finish(&mut self.out);
                }
                self.pour()
            }
            Ok(false) => false,
            Err(refusal) => return Outcome::Failed(refusal),
        };
        if poured || self.pulse.is_cancelled() {
            Outcome::Done
        } else {
            Outcome::TooLoud
        }
    }
}

impl Controller {
    fn begin_preview(&mut self, turn: u32) -> Begin {
        let rate = self.rate();
        let (previews, booth) = self.previews();
        previews.begin(booth, rate, turn)
    }

    fn next_preview(&mut self) -> Option<Errand> {
        self.previews().0.next()
    }

    fn preview_paced(&mut self, turn: u32, pace: (PreviewTempo, u64)) {
        let (previews, booth) = self.previews();
        previews.paced(booth, turn, pace);
    }

    fn preview_read(&mut self, turn: u32, outcome: Outcome) {
        let (previews, booth) = self.previews();
        previews.read_ended(booth, turn, outcome);
    }
}

fn locked(audio: &Mutex<Controller>) -> MutexGuard<'_, Controller> {
    audio.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 頼まれた音 1 つを、終わりまで読む。もう最後の頼みでなければ、開きもしない。`audio` の錠は、読んでいるあいだは持たない。
pub fn preview_through(audio: &Mutex<Controller>, errand: Errand) {
    let Errand { turn, play } = errand;
    let mut pourer = loop {
        let begun = locked(audio).begin_preview(turn);
        match begun {
            Begin::Go(pourer) => break pourer,
            Begin::Wait => std::thread::sleep(PAUSE),
            Begin::Gone => return,
        }
    };
    let song = play.song().filter(|_| pourer.follow);
    let read = match song {
        Some(song) => {
            let rate = pourer.rate;
            let mut told = |tempo, lead| locked(audio).preview_paced(turn, (tempo, lead));
            play.run_in_time((song, rate), &mut told, &mut *pourer)
        }
        None => play.run(&mut *pourer),
    };
    let outcome = pourer.conclude(read);
    let whole = matches!(outcome, Outcome::Done);
    // 声が終わったと見えたときには、わけも分かっているように、列を閉じる前に伝える。
    locked(audio).preview_read(turn, outcome);
    if whole {
        pourer.feeder.finish();
    }
}

/// 試し聞きの頼みが残っていれば、1 つ読む。
pub fn read_next(audio: &Mutex<Controller>) {
    let errand = locked(audio).next_preview();
    if let Some(errand) = errand {
        preview_through(audio, errand);
    }
}

#[path = "previews_tests.rs"]
#[cfg(test)]
mod previews_tests;
