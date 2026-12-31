//! 録音 1 回の始まりから終わりまで。持ち主は、この [`Life`] ひとつ。
//!
//! ```text
//!            record_start            テープが終わった ([`Recorded`])          仕事が終わった
//!  Idle ─────────────────▶ Taping ─────────────────────────────▶ Publishing ─────────────▶ Idle (placed / kept)
//!                             └ 1 フレームもない・別の文書になった・終える ──────────────▶ Idle (nothing / kept)
//! ```
//!
//! - デバイスを持つ側 ([`crate::Sound`]) は、入力を開け閉めし、エンジンに頼みを渡すだけで、録音がどこまで進んだかを決めない。
//!   書くスレッド ([`Scribe`]) も、[`Scribing`] を進めて、終わったら [`Recorded`] を [`crate::App::execute`] に渡すだけ。
//! - `Taping` の中の細かい進み (入力を開いている・境を待っている・録っている・残りを書いている) は、`aoto_recording::Line` が持ち、
//!   ここから読む。前には戻らない。
//! - `Publishing` は、テイクを取り戻す依頼 ([`aoto_ipc::Request::TakeRecover`]) と、まったく同じ仕事。ほかの仕事が進んでいれば、
//!   終わるのを待つ (録音は、頼まれたときに断れない)。待っているあいだも、どの依頼のあとにも試す。
//! - 入れられなかったテイクは、置き場に残す。何が起きても、ここからは消さない。
//! - 録音がどう終わったか ([`TakeResult`]) は、行き先まで決まったときに 1 度だけ、テイクの名前で覚える ([`Recordings::result`])。
//!   待っている人は「いまの状態」から推し量らず、名前で尋ねる ([`aoto_ipc::Request::TakeStatus`])。だから、すぐ次の録音が始まっても、
//!   別の録音の結果を自分のものと取り違えない。
//! - 終える道は、どれも [`crate::App::leave`] を通る。通ったあとは、録音も、テイクを入れる仕事も始まらない。
//!
//! [`Recorded`] は、仕事の [`crate::Finished`] と同じく、写せず、`execute` が使い切る。
//!
//! ```compile_fail,E0382
//! fn twice(app: &mut aoto_app::App, recorded: aoto_app::Recorded) {
//!     let _ = app.execute(recorded);
//!     let _ = app.execute(recorded);
//! }
//! ```

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{SendError, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aoto_core::{tidy_name, ClipId, SceneId, TakeEnd, TakeGap, TakeSummary, TakeTurn, TrackId};
use aoto_file::takes::{About, Listing, Stored, TakeError, TakeState, Takes, Writing};
use aoto_ipc::{
    AudioRefusalReason, DocumentId, JobId, KeptReason, RecordState, Recording, StoredTake,
    StoredTakeState, TakeFate, TakeList, TakeResult, UnreadableTake,
};
use aoto_recording::{Husk, Line, Outcome, Reel, Sink, Stage, Tape};

use crate::error::Error;
use crate::jobs::Disk;
use crate::InputEnd;

/// 終わった録音の結果を、いくつまで覚えておくか。
const REMEMBERED: usize = 16;

/// ちょうど 0 だけが届いたとき。本物のマイクは、ちょうど 0 を出し続けない。
const SILENT: &str = "every sample from the input was exactly zero. If the input is not muted, macOS may be keeping \
                      the microphone from aoto: look in System Settings > Privacy & Security > Microphone";

/// 録音を書く先。アプリ本体が、スレッドを 1 つ持ってつなぐ ([`crate::App::with_scribe`])。
///
/// 受け取ったものを、短い間隔 (10 ミリ秒ほど) で [`Scribing::step`] し、終わったら、[`Scribing::finish`] が返すものを、同じ
/// `App` の [`crate::App::execute`] に渡す。[`Scribe::start`] は `execute` の中から呼ばれるので、待たず、`App` に戻らない。
pub trait Scribe: Send {
    /// 録音を渡す。
    ///
    /// # Errors
    ///
    /// 渡せないとき (スレッドがもうない) は、そのまま返す。録音は始まらなかったことになる。
    fn start(&mut self, scribing: Scribing) -> Result<(), Box<Scribing>>;
}

/// 書く側 (もう片方の口) に渡すだけ ([`crate::Worker`] と同じ)。口が閉じていたら、書きかけを返す。
impl Scribe for Sender<Scribing> {
    fn start(&mut self, scribing: Scribing) -> Result<(), Box<Scribing>> {
        self.send(scribing)
            .map_err(|SendError(scribing)| Box::new(scribing))
    }
}

/// テイクの書く先。最初の音が来てから作る: 始まらなかった録音は、何も残さない。
struct Spool {
    takes: Takes,
    files: Disk,
    name: String,
    about: About,
    writing: Option<Writing<Disk>>,
}

impl Spool {
    fn writing(&mut self) -> Result<&mut Writing<Disk>, TakeError> {
        let writing = match self.writing.take() {
            Some(writing) => writing,
            None => self
                .takes
                .begin(Disk::clone(&self.files), &self.name, &self.about)?,
        };
        Ok(self.writing.insert(writing))
    }
}

impl Sink for Spool {
    type Error = TakeError;

    fn samples(&mut self, samples: &[f32]) -> Result<(), TakeError> {
        self.writing()?.samples(samples)
    }

    fn gap(&mut self, gap: &TakeGap) -> Result<(), TakeError> {
        self.writing()?.gap(gap)
    }

    fn checkpoint(&mut self) -> Result<(), TakeError> {
        self.writing()?.checkpoint()
    }

    fn durable(&self) -> u64 {
        self.writing.as_ref().map_or(0, Writing::durable)
    }

    fn finish(
        &mut self,
        summary: &TakeSummary,
        turns: &[TakeTurn],
        gaps: &[TakeGap],
    ) -> Result<(), TakeError> {
        self.writing
            .take()
            .map_or(Ok(()), |writing| writing.finish(summary, turns, gaps))
    }
}

/// 進んでいる録音の、書く部分。`App` を借りていないので、ほかのスレッドで進められる。
#[must_use = "終わるまで step し、finish が返したものを App::execute に渡すまで、録音は終わらない"]
pub struct Scribing {
    take: String,
    tape: Tape<Spool>,
    broke: bool,
}

impl Scribing {
    /// 届いているものを書く。`now` は、進むだけの時計。返すのは、終わったか。
    ///
    /// 中で panic しても、そこで終わった録音になる (届いたところまでのテイクが残る)。
    pub fn step(&mut self, now: Duration) -> bool {
        if !self.broke {
            let tape = &mut self.tape;
            match catch_unwind(AssertUnwindSafe(|| tape.step(now))) {
                Ok(stage) => return stage == Stage::Over,
                Err(_) => self.broke = true,
            }
        }
        true
    }

    /// 終える。
    ///
    /// 中で panic しても、[`Scribing::step`] と同じく、そこで終わった録音になる: 終わったことがアプリに届かないと、
    /// アプリは録音中だと思ったままで、次の録音を断り続ける。
    pub fn finish(self) -> Recorded {
        // 書く先 (テイクの持ち主) は、ここで手放す: このあとは、アプリの層がテイクに触れる。
        let (outcome, husk, spool) = self.tape.finish();
        let whole = let_go(spool) && !self.broke;
        Recorded {
            take: self.take,
            outcome: outcome.filter(|_| whole),
            husk,
        }
    }
}

/// `value` を捨てる。返すのは、壊れずに (panic せずに) 捨てられたか。
fn let_go<T>(value: T) -> bool {
    catch_unwind(AssertUnwindSafe(|| drop(value))).is_ok()
}

/// 終わった録音。[`crate::App::execute`] に渡すと、クリップになる (か、テイクとして残る)。
#[must_use = "App::execute に渡すまで、録音は終わらない"]
pub struct Recorded {
    pub(crate) take: String,
    /// 書くスレッドが途中で壊れたら `None`。
    pub(crate) outcome: Option<Outcome>,
    pub(crate) husk: Husk,
}

/// クリップを置くところ。並びが変わっても、同じスロットを指す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Aim {
    pub(crate) document: DocumentId,
    pub(crate) track: TrackId,
    pub(crate) scene: SceneId,
}

/// 録音中の、変わらないこと。
#[derive(Debug, Clone)]
pub(crate) struct Taping {
    pub(crate) take: String,
    pub(crate) aim: Aim,
    /// 頼まれたときの、トラックとシーンの名前。
    pub(crate) names: [String; 2],
    pub(crate) line: Line,
    sample_rate: u32,
    channels: u16,
}

#[derive(Debug, Clone)]
pub(crate) struct Publishing {
    pub(crate) taping: Taping,
    /// 進めている仕事。まだ始められていなければ `None`。
    pub(crate) job: Option<JobId>,
    /// どう終わったか。行き先が決まったら、書き込んで覚える。
    result: TakeResult,
}

/// 録音の、いまの段階 (モジュールの説明の図)。
#[derive(Debug, Clone)]
pub(crate) enum Life {
    Idle,
    Taping(Taping),
    Publishing(Box<Publishing>),
}

/// 録音の世話。
pub(crate) struct Recordings {
    pub(crate) life: Life,
    /// 終わった録音の結果。新しいものが後ろ。
    results: VecDeque<TakeResult>,
    /// 書く先。なければ、録音できない。
    pub(crate) scribe: Option<Box<dyn Scribe>>,
    /// テイクの置き場。最初に要るときに開く。
    pub(crate) takes: Option<Takes>,
    /// 次のテイクの名前。
    next: DocumentId,
}

impl Recordings {
    pub(crate) fn new() -> Self {
        Self {
            life: Life::Idle,
            results: VecDeque::new(),
            scribe: None,
            takes: None,
            next: DocumentId::fresh(),
        }
    }

    /// `reel` を、`aim` のための録音にする。書くスレッドには、まだ渡していない。
    pub(crate) fn thread(
        &mut self,
        reel: Reel,
        (takes, files): (Takes, Disk),
        aim: Aim,
        about: impl FnOnce(u32, u16, u64) -> About,
    ) -> (Taping, Scribing) {
        let take = self.next.to_string();
        self.next = self.next.next();
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX));
        let (sample_rate, channels) = (reel.sample_rate(), reel.channels());
        let about = about(sample_rate, channels, now);
        let taping = Taping {
            take: take.clone(),
            aim,
            names: [about.track_name.clone(), about.scene_name.clone()],
            line: reel.line(),
            sample_rate,
            channels,
        };
        let spool = Spool {
            takes,
            files,
            name: take.clone(),
            about,
            writing: None,
        };
        let scribing = Scribing {
            take,
            tape: reel.tape(spool),
            broke: false,
        };
        (taping, scribing)
    }

    /// 進んでいる録音 (書いている途中か、入れている途中) のテイク。
    pub(crate) fn live(&self) -> Option<&Taping> {
        match &self.life {
            Life::Idle => None,
            Life::Taping(taping) => Some(taping),
            Life::Publishing(publishing) => Some(&publishing.taping),
        }
    }

    /// `take` は、いまここで書いている・入れている途中か。
    pub(crate) fn is_live(&self, take: &str) -> bool {
        self.live().is_some_and(|live| live.take == take)
    }

    pub(crate) fn shown(&self) -> Option<Recording> {
        let taping = self.live()?;
        let state = match (&self.life, taping.line.stage()) {
            (Life::Publishing(_), _) => RecordState::Publishing,
            (_, Stage::Opening) => RecordState::Opening,
            (_, Stage::Waiting) => RecordState::Waiting,
            (_, Stage::Recording) => RecordState::Recording,
            (_, Stage::Finishing | Stage::Over) => RecordState::Finishing,
        };
        Some(Recording {
            take: taping.take.clone(),
            state,
            document: taping.aim.document,
            track: taping.aim.track,
            scene: taping.aim.scene,
            sample_rate: taping.sample_rate,
            channels: taping.channels,
            frames: taping.line.frames(),
        })
    }

    /// 録音 `take` の結果。まだ終わっていないか、もう覚えていなければ `None`。
    pub(crate) fn result(&self, take: &str) -> Option<&TakeResult> {
        self.results.iter().find(|result| result.take == take)
    }

    /// 最後に終わった録音の結果。
    pub(crate) fn newest(&self) -> Option<&TakeResult> {
        self.results.back()
    }

    fn remember(&mut self, result: TakeResult) {
        if self.results.len() >= REMEMBERED {
            self.results.pop_front();
        }
        self.results.push_back(result);
    }

    /// `take` は捨てられた。
    pub(crate) fn forget(&mut self, take: &str) {
        self.results.retain(|result| result.take != take);
    }

    /// 録音 `taping` が終わった。録れたものがあれば、入れるところへ進む (行き先が決まるまで、結果は覚えない)。
    /// なければ、これが結果。
    pub(crate) fn ended(&mut self, taping: Taping, outcome: Option<Outcome>, input: InputEnd) {
        let mut result = TakeResult {
            take: taping.take.clone(),
            fate: TakeFate::Nothing,
            frames: 0,
            sample_rate: taping.sample_rate,
            summary: None,
            gaps: Vec::new(),
            xruns: input.xruns,
            trouble: None,
            silence: None,
            refusal: input.refusal,
        };
        match outcome {
            Some(Outcome::Nothing) => {}
            Some(Outcome::Take(taken)) => {
                result.frames = taken.frames;
                result.silence = taken.summary.silent.then(|| SILENT.to_owned());
                result.summary = Some(taken.summary);
                result.gaps = taken.gaps;
                result.trouble = taken.trouble;
            }
            None => {
                result.frames = taping.line.frames();
                result.trouble = Some("the recording stopped because of a bug in aoto".to_owned());
            }
        }
        if result.frames == 0 {
            self.life = Life::Idle;
            self.remember(result);
            return;
        }
        // 「始まらないまま、出力が止まった」は、録れたものがあれば、当てはまらない。
        (result.refusal).take_if(|refusal| refusal.reason == AudioRefusalReason::NotPlaying);
        self.life = Life::Publishing(Box::new(Publishing {
            taping,
            job: None,
            result,
        }));
    }

    /// `take` がクリップになった。録音のすぐあとでも、あとから取り戻したのでも。
    pub(crate) fn placed(&mut self, take: &str, clip: ClipId) {
        self.settle(take, TakeFate::Placed { clip });
    }

    /// `take` はクリップにならず、置き場に残る。
    pub(crate) fn kept(
        &mut self,
        take: &str,
        reason: KeptReason,
        [track, scene]: [String; 2],
        why: String,
    ) {
        let next = format!(
            "The recording is kept: `aoto --live take-recover {take} <TRACK> <SCENE>` puts it \
             into an empty slot, `aoto --live take-discard {take}` throws it away"
        );
        let fate = TakeFate::Kept {
            reason,
            track,
            scene,
            why,
            next,
        };
        self.settle(take, fate);
    }

    /// 行き先が決まった。覚えた結果が変わるのは、残したテイクが、あとからクリップになったときだけ。
    fn settle(&mut self, take: &str, fate: TakeFate) {
        if let Life::Publishing(publishing) = &mut self.life {
            if publishing.taping.take == take {
                let result = TakeResult {
                    fate,
                    ..publishing.result.clone()
                };
                self.life = Life::Idle;
                self.remember(result);
                return;
            }
        }
        let known = self.results.iter_mut().find(|result| result.take == take);
        if let Some(result) = known.filter(|it| matches!(it.fate, TakeFate::Kept { .. })) {
            result.fate = fate;
        }
    }

    /// 進んでいる録音を、曲から切り離す。まだ始まっていなければ、始めずに終わる。
    pub(crate) fn cut(&self, why: TakeEnd) {
        if let Life::Taping(taping) = &self.life {
            taping.line.cut(why);
        }
    }

    /// まだ始まっていない録音を、始めずに終える。始まっていたら、何もしない (終わりは、エンジンが境で決める)。
    pub(crate) fn cut_before_it_begins(&self, why: TakeEnd) {
        if let Life::Taping(taping) = &self.life {
            if taping.line.stage() < Stage::Recording {
                taping.line.cut(why);
            }
        }
    }

    pub(crate) fn listed(&self, listing: Listing) -> TakeList {
        let bytes = listing.bytes();
        let shown = |take: Stored| StoredTake {
            state: match take.state {
                TakeState::Writing if self.is_live(&take.name) => StoredTakeState::Recording,
                TakeState::Writing => StoredTakeState::Interrupted,
                TakeState::Finished => StoredTakeState::Finished,
                TakeState::Published => StoredTakeState::Published,
                TakeState::Abandoned => StoredTakeState::Abandoned,
            },
            take: take.name,
            path: (take.about.path).map(|path| path.to_string_lossy().into_owned()),
            track_name: take.about.track_name,
            scene_name: take.about.scene_name,
            started_ms: take.about.started_ms,
            sample_rate: take.about.sample_rate,
            channels: take.about.channels,
            frames: take.frames,
            gaps: take.gaps,
            unexplained: take.unexplained,
            summary: take.finished.as_ref().map(|finished| finished.summary),
            laps: (take.finished).map_or_else(Vec::new, |finished| finished.turns),
            bytes: take.bytes,
        };
        let unreadable = listing.unreadable.into_iter().map(|take| UnreadableTake {
            take: take.name,
            problem: take.problem,
            bytes: take.bytes,
        });
        TakeList {
            takes: listing.takes.into_iter().map(shown).collect(),
            unreadable: unreadable.collect(),
            bytes,
        }
    }
}

/// テイクの、クリップにする区間。全部なら `None`。`lap` は、頼まれた周の番号。なければ、終えたときに選んだ周 ([`TakeTurn::pick`])。
pub(crate) fn picked(take: &Stored, lap: Option<u32>) -> Result<Option<TakeTurn>, Error> {
    let finished = take.finished.as_ref();
    let turn = match lap {
        None => finished.and_then(|finished| finished.summary.clip),
        Some(lap) => {
            let laps = finished.map_or(&[][..], |finished| &finished.turns);
            let found = laps
                .iter()
                .find(|turn| turn.number == lap && turn.frames > 0);
            Some(*found.ok_or_else(|| Error::NoSuchLap {
                take: take.name.clone(),
                lap,
                laps: u32::try_from(laps.len()).unwrap_or(u32::MAX),
            })?)
        }
    };
    Ok(turn.filter(|turn| turn.frames > 0 && turn.frames < take.frames))
}

/// 取り込む音の名前。トラックの名前から作る。
pub(crate) fn sound_name(track: &str) -> String {
    let safe = tidy_name(&track.replace(['/', '\\'], "-"), "");
    let safe = if safe.is_empty() { "Take" } else { &*safe };
    // 名前の上限に収まるよう、文字の境目で切る。拡張子は残す。
    format!("{}.wav", safe.chars().take(60).collect::<String>())
}

#[cfg(test)]
mod tests {
    use aoto_file::takes::Finished;

    use super::*;

    struct Breaks;

    impl Drop for Breaks {
        fn drop(&mut self) {
            panic!("broken on purpose");
        }
    }

    fn lap(number: u32, start: u64, frames: u64) -> TakeTurn {
        TakeTurn {
            number,
            start,
            frames,
            beats: 1.0,
            complete: true,
        }
    }

    /// 頼まれた周の代わりに、テイクの全部を渡さない。長さのない周は、録る側 (`Assembler::turns`) も、短くなったテイクを読む側
    /// (`TakeTurn::cut`) も残さないので、ここに来るのは、よそで書き換えられた記録だけ。
    #[test]
    fn a_lap_without_sound_is_refused_and_not_answered_with_the_whole_take() {
        let turns = vec![lap(1, 0, 100), lap(2, 100, 0), lap(3, 100, 100)];
        let take = Stored {
            name: "a.1".to_owned(),
            state: TakeState::Finished,
            about: About {
                version: 1,
                document: String::new(),
                path: None,
                track: 1,
                track_name: String::new(),
                scene: 1,
                scene_name: String::new(),
                sample_rate: 48_000,
                channels: 1,
                started_ms: 0,
            },
            frames: 200,
            gaps: Vec::new(),
            unexplained: false,
            finished: Some(Finished {
                frames: 200,
                summary: TakeSummary {
                    end: TakeEnd::Asked,
                    turns: 3,
                    clip: turns.last().copied(),
                    timed: true,
                    slip_frames: None,
                    drifted: false,
                    silent: false,
                },
                turns,
                gaps: Vec::new(),
            }),
            published: None,
            bytes: 0,
        };
        let refused = picked(&take, Some(2)).expect_err("no sound");
        assert!(matches!(refused, Error::NoSuchLap { lap: 2, .. }));
        let start = |lap| picked(&take, lap).expect("a lap").map(|lap| lap.start);
        assert_eq!(
            [start(Some(1)), start(Some(3)), start(None)],
            [Some(0), Some(100), Some(100)]
        );
    }

    #[test]
    fn letting_go_of_something_that_breaks_is_told_and_goes_no_further() {
        assert!(!let_go(Breaks));
        assert!(let_go(()));
    }
}
