//! 演奏の印: 頼まれているあいだに、どのトラックの音の出所が、どのフレームのどの拍で替わったか。
//!
//! 制御側に戻る報告 ([`crate::Launches`]) は「いま何が鳴っているか」だけで、読むあいだに来て去ったクリップは残らない。演奏を曲に録るには、
//! 替わったことの 1 つずつが要る。
//!
//! - **見るのは 1 か所。** エンジンは、フレームで起きること (計画の取り替え、折り返し、起動、フォローアクション) をすべて済ませてから、
//!   音を書く前に 1 度だけここを呼ぶ。印は、前に見たときとの違い。だから、何が替えたかを知らなくてよく、足し忘れもない。
//!   途切れずに回り続けることも、曲の配置の境を越えることも、違いではない。
//! - **はじめは、どのトラックも曲を鳴らしていたものとする。** 録り始めたときに起動したものが鳴っている (か、止めてある) トラックは、
//!   最初の印になる。曲を鳴らしているだけのトラックには、印が付かない。鳴らしたまま消えたトラックは、曲に戻ったことになる。
//! - **曲を鳴らしているトラックを、曲に戻したとき** も、印を付ける ([`Marked::Returned`])。鳴るものは替わらないが、手の持っていた値を、曲の線が
//!   取り返す。
//! - **拍は、境界の拍ちょうど。** フレームの頭の拍は、境界の拍より、多くて 1 フレームぶん手前にある。
//! - **折り返し** は、印 1 つ ([`Marked::Wrapped`])。クリップは自分の時計で続くので、そのトラックの印は出ない: 頭が、範囲の長さだけ前へ動く。
//! - **終わり** は、曲を止めた・位置を動かした・別の文書になった・頼まれた、のうち、はじめに起きたフレーム。
//!
//! 確保しない。頼まれていなければ、エンジンは分岐のほかに何もしない。

use aoto_core::{
    BeatPosition, Beats, ClipId, ClipOrigin, SampleFrame, SampleRate, TakeEnd, TrackId,
};
use aoto_core::{Bpm, Generation, TempoClock, MAX_BPM, MAX_TRACKS, MIN_FOLLOW, MIN_SCENE_FOLLOW};

use crate::launch::{Lane, Source};
use crate::plan::{RenderPlan, TrackPlan};
use crate::record::{AskedAt, Standing};
use crate::transport::Applied;
use crate::Engine;

/// 1 度の `render` の長さとして見込むフレーム数。アプリは、これより長いブロックを分けて書く。
pub const MARKED_FRAMES: usize = 4096;

/// 1 度の `render` で出せる印の数。いちばん悪い場合から決まる:
///
/// - すべてのトラックが、いちばん速いテンポで、いちばん短い間隔のフォローアクションで替わり続け、ループも同じ間隔で折り返す。
/// - いちばん短い間隔で行が移り、そのたびに、すべてのトラックが替わる ([`crate::row`])。
/// - どのトラックでも、待っていた依頼が 1 つと、受け取ったばかりの計画の依頼が 1 つ起きる。その計画で、前のトラックがすべて消える。
///
/// 足りなくなったら (もっと長いブロック)、最後の 1 つは終わりの印 ([`TakeEnd::Crowded`]): 黙って落とすことはない。
#[must_use]
pub fn most_marks(rate: SampleRate) -> usize {
    // 端数は切り捨て: 短く見れば、多めに数える。8 kHz でも 120 フレーム。
    let clock = TempoClock::constant(Bpm::clamped(MAX_BPM), rate);
    let times = |every| {
        let shortest = usize::try_from(clock.frame_at(every).get()).unwrap_or(MARKED_FRAMES);
        MARKED_FRAMES.div_ceil(shortest.max(1)) + 1
    };
    let rows = MAX_TRACKS * times(MIN_SCENE_FOLLOW);
    // 始まりと終わりの印。
    (MAX_TRACKS + 1) * times(MIN_FOLLOW) + rows + 3 * MAX_TRACKS + 2
}

/// トラックが鳴らしているもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Played {
    /// 曲。配置のすき間でも。
    Song,
    /// 止めてある。
    Stopped,
    /// 起動したクリップ。`origin` は、クリップの頭があった (はずの) 拍。`launch` は起動の世代で、同じクリップの起動し直しを見分ける。
    Clip {
        clip: ClipId,
        origin: ClipOrigin,
        launch: u64,
    },
}

/// 起きたこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marked {
    /// ここから録っている。
    Began,
    /// トラック `track` が、ここから `now` を鳴らす。トラックが消えたら、[`Played::Song`]。
    Source { track: TrackId, now: Played },
    /// 曲を鳴らしているトラック `track` が、ここで、もう 1 度曲に戻った。
    Returned { track: TrackId },
    /// 拍 `end` で折り返して、印の拍 (ループの頭) に戻った。
    Wrapped { end: Beats },
    /// ここで終わった。これより後の印はない。
    Ended(TakeEnd),
}

/// 印 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayedMark {
    /// 出力の流れのフレーム (エンジンが書いた数)。
    pub frame: SampleFrame,
    pub beat: Beats,
    pub what: Marked,
}

/// 見ているフレーム。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sight {
    pub(crate) frame: SampleFrame,
    /// フレームの頭の拍と、次のフレームの頭の拍。
    pub(crate) position: Beats,
    pub(crate) next: Beats,
    /// このフレームで折り返したなら、ループの頭と、範囲の長さ。
    pub(crate) wrapped: Option<(Beats, Beats)>,
}

/// エンジンの置き場 1 つに、前に見たときにいたトラックと、鳴っていたもの。
#[derive(Debug, Clone, Copy)]
struct Seat {
    track: Option<TrackId>,
    played: Played,
    /// 曲に戻した依頼の世代。曲を鳴らしていなければ `None`。
    song: Option<u64>,
    /// いま見ているフレームにも、いるか。
    here: bool,
}

impl Seat {
    const EMPTY: Self = Self {
        track: None,
        played: Played::Song,
        song: None,
        here: false,
    };
}

/// 印を付けるもの。エンジンに 1 つ。
#[derive(Debug)]
pub(crate) struct Marker {
    order: Option<AskedAt>,
    begun: bool,
    stopping: bool,
    /// 前に見たときに鳴っていたもの (エンジンの置き場の並び)。
    seen: Vec<Seat>,
    /// 最後の `render` の印。置き場は、最初に [`most_marks`] 個を確保する。
    marks: Vec<PlayedMark>,
    most: usize,
}

impl Marker {
    pub(crate) fn new(rate: SampleRate) -> Self {
        let most = most_marks(rate);
        Self {
            order: None,
            begun: false,
            stopping: false,
            seen: vec![Seat::EMPTY; MAX_TRACKS],
            marks: Vec::with_capacity(most),
            most,
        }
    }

    pub(crate) fn begin(&mut self, order: AskedAt) {
        self.order = Some(order);
        (self.begun, self.stopping) = (false, false);
        self.seen.fill(Seat::EMPTY);
    }

    pub(crate) const fn stop(&mut self) {
        self.stopping = true;
    }

    /// 頼みを忘れる。印は出さない: 受け取る側が、もういない。
    pub(crate) const fn cancel(&mut self) {
        self.order = None;
    }

    /// 頼まれていて、まだ終わっていないか。
    pub(crate) const fn is_active(&self) -> bool {
        self.order.is_some()
    }

    pub(crate) fn forget_marks(&mut self) {
        self.marks.clear();
    }

    pub(crate) fn marks(&self) -> &[PlayedMark] {
        &self.marks
    }

    fn push(&mut self, mark: PlayedMark) {
        if self.order.is_none() {
            return;
        }
        let ends = matches!(mark.what, Marked::Ended(_));
        // 決めた数を超えて足すと、確保してしまう。最後の 1 つは、終わりのために空けてある。
        let full = self.marks.len() + 1 >= self.most && !ends;
        let what = if full {
            Marked::Ended(TakeEnd::Crowded)
        } else {
            mark.what
        };
        self.marks.push(PlayedMark { what, ..mark });
        if ends || full {
            self.order = None;
        }
    }

    pub(crate) fn end(&mut self, why: TakeEnd, frame: SampleFrame, beat: Beats) {
        self.push(PlayedMark {
            frame,
            beat,
            what: Marked::Ended(why),
        });
    }

    /// 計画を受け取った。それが、頼まれたあとで曲を止めた・動かした・替えたものなら、そこで終わる。
    pub(crate) fn adopt(
        &mut self,
        (document, applied): (Generation, Applied),
        frame: SampleFrame,
        beat: Beats,
    ) {
        let Some(order) = &mut self.order else {
            return;
        };
        match order.standing(document, applied) {
            // まだ始めていなければ、動かした先から録る。
            Standing::Past(TakeEnd::Moved) if !self.begun => order.seeks = applied.seeks,
            Standing::Past(why) => self.end(why, frame, beat),
            Standing::Early | Standing::Now => {}
        }
    }

    /// やめるよう頼まれていれば、終わる。曲が動いていなくても。
    pub(crate) fn give_up(&mut self, frame: SampleFrame, beat: Beats) {
        if self.stopping {
            self.end(TakeEnd::Asked, frame, beat);
        }
    }

    /// 曲が動いているフレームで起きることが、すべて済んだ。前に見たときと違うものに、印を付ける。
    pub(crate) fn look<'a>(
        &mut self,
        at: &Sight,
        (document, applied): (Generation, Applied),
        tracks: impl Iterator<Item = (&'a TrackPlan, &'a Lane, usize)>,
    ) {
        let now = self.order.map(|order| order.standing(document, applied));
        if now != Some(Standing::Now) {
            return;
        }
        let mark = |beat, what| PlayedMark {
            frame: at.frame,
            beat,
            what,
        };
        if !self.begun {
            self.begun = true;
            self.push(mark(at.position, Marked::Began));
        } else if let Some((start, by)) = at.wrapped {
            let end = Beats::from_ticks(start.ticks().saturating_add(by.ticks()));
            self.push(mark(start, Marked::Wrapped { end }));
            for own in &mut self.seen {
                if let Played::Clip { origin, .. } = &mut own.played {
                    *origin = origin.moved_back(by);
                }
            }
        }
        for own in &mut self.seen {
            own.here = false;
        }
        for (track, lane, slot) in tracks {
            let now = played(track, lane);
            let own = Seat {
                track: Some(track.id),
                played: now,
                song: match lane.source {
                    Source::Song { launch } => Some(launch),
                    Source::Session(_) | Source::Stopped => None,
                },
                here: true,
            };
            let Some(seat) = self.seen.get_mut(slot) else {
                continue;
            };
            let before = std::mem::replace(seat, own);
            // 置き場は、消えたトラックのものを使い回す。
            let same = before.track == Some(track.id);
            if !same {
                self.leave(before, at);
            }
            let returned = same && before.song.is_some() && before.song != own.song;
            let what = if now != (if same { before.played } else { Played::Song }) {
                Marked::Source {
                    track: track.id,
                    now,
                }
            } else if returned {
                Marked::Returned { track: track.id }
            } else {
                continue;
            };
            let within = (at.position..at.next).contains(&lane.since);
            self.push(mark(if within { lane.since } else { at.position }, what));
        }
        for slot in 0..self.seen.len() {
            let gone = self.seen.get_mut(slot).filter(|own| !own.here);
            if let Some(gone) = gone.map(|own| std::mem::replace(own, Seat::EMPTY)) {
                self.leave(gone, at);
            }
        }
    }

    /// トラックが消えた。元に戻されたときは、曲から始まる ([`Played::Song`])。
    fn leave(&mut self, gone: Seat, at: &Sight) {
        if let Some(track) = gone.track.filter(|_| gone.played != Played::Song) {
            let now = Played::Song;
            self.push(PlayedMark {
                frame: at.frame,
                beat: at.position,
                what: Marked::Source { track, now },
            });
        }
    }
}

fn played(track: &TrackPlan, lane: &Lane) -> Played {
    match lane.source {
        Source::Song { .. } => Played::Song,
        Source::Stopped => Played::Stopped,
        Source::Session(active) => {
            lane.sounding(track)
                .map_or(Played::Stopped, |(clip, origin)| Played::Clip {
                    clip: clip.id(),
                    origin,
                    launch: active.launch,
                })
        }
    }
}

impl Engine {
    /// 演奏の印を頼む ([`crate::marks`])。次の `render` から、終わりの印まで。前の頼みが終わっていなければ、それは印なしで忘れられる。
    pub fn mark_played(&mut self, asked: AskedAt) {
        self.marker.begin(asked);
    }

    /// 頼んだ印を終える: 次の `render` の頭で。
    pub const fn stop_marking(&mut self) {
        self.marker.stop();
    }

    /// 頼まれた印を、終わりの印を出さずにやめる: 受け取る側が、もういない。
    pub const fn cancel_marking(&mut self) {
        self.marker.cancel();
    }

    /// 最後の `render` のあいだの、演奏の印 (起きた順)。
    #[must_use]
    pub fn played_marks(&self) -> &[PlayedMark] {
        self.marker.marks()
    }

    /// `render` の頭で、計画を当てる前に: 終えるよう頼まれたか、計画が、曲を止める・動かす・別の文書にするものなら、ここで終わる。
    pub(crate) fn mark_adopting(&mut self, plan: &RenderPlan, changed: bool) {
        let position = self.transport.position_at(self.frame);
        let position = position.map_or(Beats::ZERO, BeatPosition::beats);
        self.marker.give_up(self.frame, position);
        if plan.sample_rate() != self.rate {
            self.marker.end(TakeEnd::OutputLost, self.frame, position);
        } else if changed {
            let next = (plan.generation(), Applied::of(plan.transport()));
            self.marker.adopt(next, self.frame, position);
        }
    }

    /// 次に書くフレームで起きることが、すべて済んだ。曲が動いていれば、鳴らすものの替わったトラックに印を付ける。
    pub(crate) fn mark(&mut self, plan: &RenderPlan, wrapped: Option<(Beats, Beats)>) {
        let Some(timeline) = self.transport.timeline() else {
            return;
        };
        let at = Sight {
            frame: self.frame,
            position: timeline.beats_at(self.frame),
            next: timeline.beats_at(self.frame.saturating_add(1)),
            wrapped,
        };
        let lanes = &self.slots.lanes;
        let tracks = plan.tracks().iter().zip(&self.slots.route);
        let tracks = tracks.filter_map(|(track, slot)| Some((track, lanes.get(*slot)?, *slot)));
        let now = (plan.generation(), self.transport.applied());
        self.marker.look(&at, now, tracks);
    }
}
