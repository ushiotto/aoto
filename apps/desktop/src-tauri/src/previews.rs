//! 試し聞きの、制御側 ([`Previews`]) と、読む側 ([`preview_through`])。声そのものは [`aoto_engine::preview`]。
//!
//! ```text
//! sound_play ─▶ Previews::play ─ Errand (番号と Play) ─▶ 読むスレッド ─ begin ─▶ 番号がまだ最後なら、声に渡して読み始める
//!                    ▲                                        └─ Pourer: レートを合わせ、ピークを見て、列に入れる
//!                    └──────── read_ended (どう終わったか) ──────────┘
//! ```
//!
//! - **鳴るのは、最後の頼みだけ。** どの頼みにも番号があり、読むスレッドは、読み始める前に [`Previews::begin`] で、まだ最後の頼みかを尋ねる。
//!   続けて頼まれて、声に渡せる場所が空いていなければ、空くまで待つ: 最後の頼みは、黙って消えない。
//! - **止めるのは、読むスレッドを待たない。** 番号を替え、声を下げきらせるだけ。
//! - **読むスレッドは 1 本。** 答えないディスクで止まったら ([`aoto_app::Vigil`])、返るまで次の頼みを断る。もう 1 本は起こさない。
//! - **0 dBFS の手前で止めるのは、読む側** ([`Pourer`])。声もコールバックも、大きさを判断しない。大きさを上げて、もう列に入れた音が
//!   超えることになったら、制御側が止める ([`Previews::set`])。どちらが先でも見落とさないように、読む側はピークを書いてから
//!   大きさを読み、制御側は大きさを書いてからピークを読む。
//! - どう終わったかを状態に出すのは、声が終わってから: 手前で止めた音も、そこまでは鳴っている。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use aoto_app::{Listener, Play, Pulse, Vigil};
use aoto_core::{Generation, SampleRate};
use aoto_engine::preview::{Booth, Dial, Feeder, Level, Phase, Shift, LENT};
use aoto_ipc::{
    AudioRefusal, AudioRefusalReason, Preview, PreviewChange, PreviewMeter, PreviewSettings,
    PreviewSound, PreviewState, Refusal,
};

use crate::audio_control::Controller;

/// 列がいっぱいのとき、次に見るまでの時間。列は 2 秒ぶんあるので、空く前に起きれば足りる。
const REST: Duration = Duration::from_millis(10);
/// 声に渡せる場所が空くのを待つとき、次に見るまでの時間。コールバック 1 回で空く。
const PAUSE: Duration = Duration::from_millis(2);

/// 読むスレッドへの頼み。
pub struct Errand {
    turn: u32,
    play: Play,
}

/// 読む側が見つけたピークと、いまの大きさ。
#[derive(Debug)]
struct Gauge {
    /// ここまでに読んだピーク (`f32` のビット)。
    peak: AtomicU32,
    /// 大きさの倍率 (`f64` のビット)。
    gain: AtomicU64,
    /// 0 dBFS を超えても、止めない。
    over: bool,
}

impl Gauge {
    fn new(level: Level, over: bool) -> Self {
        Self {
            peak: AtomicU32::new(0),
            gain: AtomicU64::new(gain(level).to_bits()),
            over,
        }
    }

    fn peak(&self) -> f32 {
        f32::from_bits(self.peak.load(Ordering::SeqCst))
    }

    fn is_too_loud(&self, value: f32) -> bool {
        let gain = f64::from_bits(self.gain.load(Ordering::SeqCst));
        !self.over && f64::from(value) * gain > 1.0
    }

    /// 頭から何フレームを鳴らしてよいか。
    fn admit(&self, frames: &[[f32; 2]]) -> usize {
        let largest = frames.iter().copied().map(size).fold(0.0, f32::max);
        // 書くのは、読むスレッド 1 つだけ。
        self.peak
            .store(self.peak().max(largest).to_bits(), Ordering::SeqCst);
        if !self.is_too_loud(largest) {
            return frames.len();
        }
        let loud = |frame: &[f32; 2]| self.is_too_loud(size(*frame));
        frames.iter().position(loud).unwrap_or(frames.len())
    }

    /// 大きさを替える。返すのは、もう読んだ音が、それで 0 dBFS を超えるか。
    fn set(&self, level: Level) -> bool {
        self.gain.store(gain(level).to_bits(), Ordering::SeqCst);
        self.is_too_loud(self.peak())
    }
}

fn size([left, right]: [f32; 2]) -> f32 {
    left.abs().max(right.abs())
}

fn gain(level: Level) -> f64 {
    10_f64.powf(level.db() / 20.0)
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
    gauge: Arc<Gauge>,
    /// 声に渡してからの数と、そのレート。
    dial: Option<(Dial, SampleRate)>,
    outcome: Option<Outcome>,
}

impl Now {
    /// 鳴っているか、これから鳴る。
    fn is_going(&self) -> bool {
        matches!(self.state, PreviewState::Reading | PreviewState::Playing)
    }

    fn gaps(&self) -> u32 {
        self.dial.as_ref().map_or(0, |(dial, _)| dial.look().gaps)
    }

    /// もう鳴らさない。読んでいれば、やめさせる。
    fn end(&mut self, state: PreviewState) {
        self.state = state;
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
    errands: Option<Sender<Errand>>,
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

    /// 頼みを、これから、返した口に流す ([`keep_previewing`])。
    pub fn connect(&mut self) -> Receiver<Errand> {
        let (errands, received) = std::sync::mpsc::channel();
        self.errands = Some(errands);
        received
    }

    pub const fn settings(&self) -> PreviewSettings {
        self.settings
    }

    pub fn status(&self) -> Preview {
        Preview {
            settings: self.settings,
            sound: self.now.as_ref().map(|now| PreviewSound {
                turn: now.turn,
                path: now.path.clone(),
                state: now.state.clone(),
                peak_db: decibels(now.gauge.peak()),
                gaps: now.gaps(),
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
            peak_db: decibels(now.gauge.peak()),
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
        let turn = self.turn.wrapping_add(1);
        let now = Now {
            turn,
            path: play.path().to_owned(),
            document,
            state: PreviewState::Reading,
            pulse: play.pulse(),
            gauge: Arc::new(Gauge::new(level(self.settings), over)),
            dial: None,
            outcome: None,
        };
        let errand = Errand { turn, play };
        let errands = self.errands.as_ref();
        if errands.is_none_or(|errands| errands.send(errand).is_err()) {
            return Err(AudioRefusal::needs_app());
        }
        self.stop(Some(booth));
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
        if let Some(booth) = booth {
            booth.stop();
        }
        true
    }

    /// 文書が `document` に替わっていたら、止める。
    pub fn keep_to(&mut self, booth: Option<&mut Booth>, document: Generation) -> bool {
        let other = (self.now.as_ref()).is_some_and(|now| now.document != document);
        other && self.stop(booth)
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
                "sound-play-set needs something to change: --level or --on-choosing",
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
        let level = level(wanted);
        let going = self.now.as_ref().filter(|now| now.is_going());
        if going.is_some_and(|now| now.gauge.set(level)) {
            // 下げきるあいだも上げないように、声には、新しい大きさを渡さない (次の音を渡すときに渡す)。
            self.end(booth, PreviewState::TooLoud);
            return Ok(true);
        }
        if let Some(booth) = booth {
            booth.set_level(level);
        }
        Ok(changed)
    }

    /// 刻み。時刻 `now` に、声と、読むスレッドを見る。
    pub fn tick(&mut self, booth: Option<&mut Booth>, now: Duration) -> bool {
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
            Phase::Waiting => return false,
            Phase::Playing => PreviewState::Playing,
            Phase::Over => match now.outcome.take() {
                Some(Outcome::TooLoud) => PreviewState::TooLoud,
                Some(Outcome::Failed(refusal)) => PreviewState::Failed { refusal },
                Some(Outcome::Done) | None => PreviewState::Ended,
            },
        };
        let changed = state != now.state;
        now.state = state;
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
        booth.set_level(level(self.settings));
        let (feeder, reel, dial) = booth.reel();
        if booth.play(now.document, reel).is_err() {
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
            gauge: Arc::clone(&now.gauge),
        }))
    }

    /// 読むスレッドが、`turn` から返った。
    fn read_ended(&mut self, turn: u32, outcome: Outcome) {
        self.reading = None;
        if let Some(now) = self.now.as_mut().filter(|now| now.turn == turn) {
            now.outcome = Some(outcome);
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
    gauge: Arc<Gauge>,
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
    /// 用意した音を、すべて列に入れる。列がいっぱいなら、読まずに休む。返すのは、続けるか。
    fn pour(&mut self) -> bool {
        let fits = self.gauge.admit(&self.out);
        let mut rest = self.out.get(..fits).unwrap_or_default();
        loop {
            let poured = self.feeder.pour(rest);
            rest = rest.get(poured..).unwrap_or_default();
            if rest.is_empty() {
                break;
            }
            if self.pulse.is_cancelled() {
                return false;
            }
            self.pulse.rest();
            std::thread::sleep(REST);
        }
        let all = fits == self.out.len();
        self.out.clear();
        all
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

    fn preview_read(&mut self, turn: u32, outcome: Outcome) {
        self.previews().0.read_ended(turn, outcome);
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
    let read = play.run(&mut *pourer);
    let outcome = pourer.conclude(read);
    let whole = matches!(outcome, Outcome::Done);
    // 声が終わったと見えたときには、わけも分かっているように、列を閉じる前に伝える。
    locked(audio).preview_read(turn, outcome);
    if whole {
        pourer.feeder.finish();
    }
}

/// 試し聞きの音を読むスレッドを起こす。アプリが終わるまで、頼まれた音を 1 つずつ読む。
pub fn keep_previewing(audio: Arc<Mutex<Controller>>, errands: Receiver<Errand>) {
    std::thread::spawn(move || {
        for errand in errands {
            preview_through(&audio, errand);
        }
    });
}

#[path = "previews_tests.rs"]
#[cfg(test)]
mod previews_tests;
