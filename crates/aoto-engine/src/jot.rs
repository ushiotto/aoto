//! 弾いた鍵を書き取る: 頼まれているあいだに、名指したトラックで鳴った鍵が、どの拍で始まり、どの拍で離れたか。
//!
//! 音も文書も変えない。ノートにするのは制御側で、ここは、起きたことを起きた拍で言うだけ。
//!
//! - **拍は、鍵が鳴り始めたフレームの頭の拍。** 曲と鍵は同じ遅れを通って出るので、並べて鳴らし直せば、聞こえたとおりになる。
//!   指を動かしてから鳴るまでの遅れ (バッファと、出力の遅れ) は、入っていない。
//! - **見るのは 1 か所。** エンジンは、フレームで起きること (弾いた音、計画の取り替え、折り返し、起動) をすべて済ませてから、音を書く前に
//!   ここを呼ぶ。印は、そのトラックで押さえている鍵の、前に見たときとの違い。だから、鍵がなぜ離れたか (指、ペダル、アームを外した、
//!   すべて止める) を知らなくてよい。
//! - **押したフレームのうちに離した鍵** は、その比べ方では見えない。ワンショットの音はそれでも最後まで鳴るので、弾いた瞬間に控えておき
//!   ([`Jotter::hear`])、押して離した印を同じ拍に出す。
//! - **新しいクリップに録るとき** ([`JotOrder::into`] が `None`) の始まりと終わりは、音の録音とまったく同じ ([`crate::record`] を使う)。
//!   拍は、曲の拍。
//! - **鳴っているクリップに重ねるとき** は、起動したそのクリップが鳴っているあいだだけ。拍は、クリップの頭から進んだ長さで、曲のループでは
//!   戻らない。クリップの長さが変わるか、頭からやり直したら、周が替わる ([`Jotted::Turned`])。頼まれたら、すぐに終わる。
//! - **始まる前に押した鍵。** 始まるときにまだ鳴っていれば、そこで始まったことになる。もう離していたら、始まりの [`EARLY`] 前までに
//!   押したものだけを、[`Jotted::Early`] で言う。
//!
//! 確保しない。頼まれていなければ、エンジンは分岐のほかに何もしない。

use std::time::Duration;

use aoto_core::{
    BeatPosition, Beats, ClipId, ClipOrigin, Generation, SampleFrame, SampleRate, TakeEnd, TrackId,
};

use crate::launch::Lane;
use crate::live::{Strike, Tap, KEYS, TAPS};
use crate::plan::{RenderPlan, TrackPlan};
use crate::record::{AskedAt, At, RecordOrder, Recorder, Standing};
use crate::timeline::Timeline;
use crate::transport::Applied;
use crate::Engine;

/// 始まりより、これだけ前までに押して離した鍵も録る。パッドで押した起動を境界に数える幅と同じ。
pub const EARLY: Duration = Duration::from_nanos(crate::launch::LATE_TOLERANCE_NS);

/// 1 度の `render` で出せる印の数。弾いた音の列 (512) がいっぱいのブロックで、いちばん短いループを回りながらでも足りる。
/// 足りなくなったら、最後の 1 つは終わりの印 ([`TakeEnd::Crowded`]): 黙って落とすことはない。
pub const MAX_JOTS: usize = 4096;

/// 見る鍵の場所の数: 押さえている鍵と、聞くために鳴らしたパッド。
const PLACES: usize = KEYS + TAPS;

/// 書き取る頼み。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JotOrder {
    /// いつ始めて、いつ終えるか。重ねるときは、文書と世代だけを使う。
    pub when: RecordOrder,
    pub track: TrackId,
    /// 重ねるクリップ。
    pub into: Option<ClipId>,
}

/// 起きたこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jotted {
    /// ここから書き取る。`lap` は、重ねているクリップの長さ。押さえている鍵は、すぐあとに [`Jotted::Struck`] で出る。
    Opened { lap: Option<Beats> },
    /// 途切れずに次の周に入った。前の周は `closed` で終わった。押さえている鍵は、そのまま鳴っている。
    Turned { closed: Beats, lap: Option<Beats> },
    /// 周が終わった。押さえている鍵も、ここまで。`whole` なら、ループかパンチの終わりまで来た。
    Closed { whole: bool },
    /// 鍵 `key` が鳴り始めた。`key` は、鍵を押すたびに違う。
    Struck { key: u64, pitch: u8, velocity: u8 },
    /// 鍵 `key` が離れた (ペダルで伸びていたなら、ペダルが離した)。鳴り始めたのと同じ拍のこともある。
    Let { key: u64 },
    /// 始まる少し前に押して、もう離した鍵。鳴っていた長さは `length`。
    Early {
        pitch: u8,
        velocity: u8,
        length: Beats,
    },
    /// ベンドが鍵に効いた。書き取るものには入らない。1 度だけ出る。
    Bent,
    /// ここで終わった。これより後の印はない。周が開いたままなら ([`Jotted::Closed`] が出ていない)、それもこの拍まで。
    Ended(TakeEnd),
}

/// 印 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Jot {
    /// 出力の流れのフレーム (エンジンが書いた数)。
    pub frame: SampleFrame,
    /// 曲の拍か、重ねているクリップの頭から進んだ長さ。
    pub at: Beats,
    pub what: Jotted,
}

/// いま鳴っている鍵 1 つ。`place` は、[`PLACES`] より小さい。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Down {
    pub(crate) place: usize,
    pub(crate) tag: u64,
    pub(crate) pitch: u8,
    pub(crate) velocity: u8,
    pub(crate) bent: bool,
}

impl From<&Strike> for Down {
    fn from(strike: &Strike) -> Self {
        Self {
            place: strike.index,
            tag: strike.tag,
            pitch: strike.pitch,
            velocity: strike.velocity,
            bent: false,
        }
    }
}

impl From<&Tap> for Down {
    fn from(tap: &Tap) -> Self {
        Self {
            place: tap.index,
            tag: tap.tag,
            pitch: tap.struck.0,
            velocity: tap.struck.1,
            bent: false,
        }
    }
}

/// 前に見たときに鳴っていた鍵。
#[derive(Debug, Clone, Copy)]
struct Seen {
    tag: u64,
    pitch: u8,
    velocity: u8,
    since: SampleFrame,
}

/// 始まる前に離した鍵。
#[derive(Debug, Clone, Copy)]
struct Past {
    key: Seen,
    frames: u64,
}

/// 重ねているクリップの、いまの周。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Lap {
    origin: ClipOrigin,
    length: Beats,
}

/// 見ているフレーム。
#[derive(Clone, Copy)]
pub(crate) struct Look<'a> {
    pub(crate) frame: SampleFrame,
    pub(crate) document: Generation,
    pub(crate) applied: Applied,
    /// 曲が動いていれば、時計と、録音の境を決めるもの。
    pub(crate) rolling: Option<(&'a Timeline, At<'a>)>,
    /// 書き取るトラック。
    pub(crate) track: Option<(&'a TrackPlan, &'a Lane)>,
}

/// 書き取るもの。エンジンに 1 つ。
#[derive(Debug)]
pub(crate) struct Jotter {
    order: Option<JotOrder>,
    /// 新しいクリップに録るときの、境。
    recorder: Recorder,
    /// 重ねているクリップの周。まだ始めていなければ、ない。
    lap: Option<Lap>,
    /// いま、書き取る区間の中か。
    open: bool,
    stopping: bool,
    bent: bool,
    seen: [Option<Seen>; PLACES],
    past: [Option<Past>; KEYS],
    /// 前に見てから弾いた鍵。置き場は、最初に [`MAX_JOTS`] 個を確保する。
    fresh: Vec<Down>,
    /// 次に `past` のどこへ書くか。
    turn: usize,
    /// [`EARLY`] のフレーム数。
    early: u64,
    /// 最後の `render` の印。置き場は、最初に [`MAX_JOTS`] 個を確保する。
    jots: Vec<Jot>,
}

impl Jotter {
    pub(crate) fn new(rate: SampleRate) -> Self {
        let early = EARLY.as_nanos() * u128::from(rate.hz()) / 1_000_000_000;
        Self {
            order: None,
            recorder: Recorder::new(),
            lap: None,
            open: false,
            stopping: false,
            bent: false,
            seen: [None; PLACES],
            past: [None; KEYS],
            fresh: Vec::with_capacity(MAX_JOTS),
            turn: 0,
            early: u64::try_from(early).unwrap_or(u64::MAX),
            jots: Vec::with_capacity(MAX_JOTS),
        }
    }

    pub(crate) fn begin(&mut self, order: JotOrder) {
        self.order = Some(order);
        self.recorder.begin(order.when);
        self.lap = None;
        (self.open, self.stopping, self.bent) = (false, false, false);
        self.seen = [None; PLACES];
        self.past = [None; KEYS];
        self.fresh.clear();
        self.turn = 0;
    }

    pub(crate) const fn stop(&mut self) {
        self.stopping = true;
        self.recorder.stop();
    }

    /// 頼みを忘れる。印は出さない: 受け取る側が、もういない。
    pub(crate) const fn cancel(&mut self) {
        self.order = None;
        self.recorder.cancel();
    }

    pub(crate) const fn is_active(&self) -> bool {
        self.order.is_some()
    }

    /// 書き取っているトラック。
    pub(crate) fn track(&self) -> Option<TrackId> {
        self.order.map(|order| order.track)
    }

    /// 新しいクリップに録るときの、境。重ねるときは、起動と折り返しのほかに境がない。
    pub(crate) fn boundaries(&self) -> Option<&Recorder> {
        let order = self.order.as_ref()?;
        order.into.is_none().then_some(&self.recorder)
    }

    /// 書き取る区間の中なら、曲の位置 `position` にあたる、印の拍。
    pub(crate) fn beat_at(&self, position: Beats) -> Option<Beats> {
        let own = || {
            self.lap
                .map_or(position, |lap| lap.origin.elapsed(position))
        };
        (self.is_active() && self.open).then(own)
    }

    /// `track` で、鍵 `down` をいま弾いた。
    pub(crate) fn hear(&mut self, track: TrackId, down: Down) {
        if self.track() != Some(track) {
            return;
        }
        // 決めた数を超えて足すと、確保してしまう。いっぱいなら、次に見たときに終わる。
        if self.fresh.len() < MAX_JOTS {
            self.fresh.push(down);
        }
    }

    pub(crate) fn forget_jots(&mut self) {
        self.jots.clear();
    }

    pub(crate) fn jots(&self) -> &[Jot] {
        &self.jots
    }

    fn push(&mut self, frame: SampleFrame, at: Beats, what: Jotted) {
        if self.order.is_none() {
            return;
        }
        let ends = matches!(what, Jotted::Ended(_));
        // 決めた数を超えて足すと、確保してしまう。最後の 1 つは、終わりのために空けてある。
        let full = self.jots.len() + 1 >= MAX_JOTS && !ends;
        let what = if full {
            Jotted::Ended(TakeEnd::Crowded)
        } else {
            what
        };
        self.jots.push(Jot { frame, at, what });
        if ends || full {
            self.cancel();
        }
    }

    /// `at` で終わる。書き取っている途中なら、周もそこで閉じる。
    fn end(&mut self, why: TakeEnd, frame: SampleFrame, at: Beats) {
        if self.open {
            self.open = false;
            self.push(frame, at, Jotted::Closed { whole: false });
        }
        self.push(frame, at, Jotted::Ended(why));
    }

    /// `render` の頭で、計画を当てる前に。`next` は、新しい計画があれば、その文書と世代。`lost` なら、もう鳴らせない。
    pub(crate) fn adopt(
        &mut self,
        next: Option<(Generation, Applied)>,
        lost: bool,
        (frame, position): (SampleFrame, Beats),
    ) {
        let Some(order) = &mut self.order else {
            return;
        };
        if order.into.is_none() {
            // 遅れは使わない: 曲と鍵は、同じだけ遅れる。
            if lost {
                self.recorder.end(TakeEnd::OutputLost, frame, position, 0);
            } else if let Some(next) = next {
                self.recorder.adopt(next, frame, position, 0);
            }
            self.hear_edge();
            return;
        }
        let asked = &mut order.when;
        let standing = next.map(|(document, applied)| {
            let own = AskedAt::from(*asked);
            (own.standing(document, applied), applied)
        });
        let at = self
            .lap
            .map_or(Beats::ZERO, |lap| lap.origin.elapsed(position));
        if lost {
            self.end(TakeEnd::OutputLost, frame, at);
        } else if self.stopping {
            self.end(TakeEnd::Asked, frame, at);
        } else {
            match standing {
                // まだ始めていなければ、動かした先から録る。
                Some((Standing::Past(TakeEnd::Moved), applied)) if self.lap.is_none() => {
                    asked.seeks = applied.seeks;
                }
                Some((Standing::Past(why), _)) => self.end(why, frame, at),
                Some((Standing::Early | Standing::Now, _)) | None => {}
            }
        }
    }

    /// 録音の境が出ていれば、印にする。返すのは、いま始まったか。
    fn hear_edge(&mut self) -> bool {
        let Some(edge) = self.recorder.take_edge() else {
            return false;
        };
        let frame = edge.frame;
        match (edge.closed, edge.opened) {
            (Some(closed), Some(at)) => self.push(frame, at, Jotted::Turned { closed, lap: None }),
            (Some(at), None) => {
                self.open = false;
                self.push(
                    frame,
                    at,
                    Jotted::Closed {
                        whole: edge.complete,
                    },
                );
            }
            (None, Some(at)) => {
                self.open = true;
                self.push(frame, at, Jotted::Opened { lap: None });
            }
            (None, None) => {}
        }
        if let Some(why) = edge.end {
            let at = edge.closed.unwrap_or(Beats::ZERO);
            self.push(frame, at, Jotted::Ended(why));
        }
        edge.closed.is_none() && edge.opened.is_some()
    }

    /// 重ねるクリップの、いまの周を見る。返すのは、いま始まったか。
    fn follow_clip(&mut self, look: &Look<'_>, into: ClipId) -> bool {
        let Some((_, at)) = &look.rolling else {
            return false;
        };
        if let (Some(lap), Some(range)) = (&mut self.lap, at.wrapped) {
            lap.origin = lap.origin.moved_back(Beats::from_ticks(
                range.end().ticks() - range.start().ticks(),
            ));
        }
        let found = look.track.and_then(|(track, lane)| {
            lane.source.active()?;
            let (clip, origin) = lane.sounding(track)?;
            let length = Beats::from_ticks(clip.length);
            (clip.id() == into).then_some(Lap { origin, length })
        });
        let before = self.lap;
        let since = |lap: Lap| lap.origin.elapsed(at.position);
        match (before, found) {
            (None, Some(now)) => {
                self.lap = found;
                self.open = true;
                let lap = Some(now.length);
                self.push(look.frame, since(now), Jotted::Opened { lap });
                return true;
            }
            (Some(before), Some(now)) if before != now => {
                self.lap = found;
                let turned = Jotted::Turned {
                    closed: since(before),
                    lap: Some(now.length),
                };
                self.push(look.frame, since(now), turned);
            }
            (Some(before), None) => self.end(TakeEnd::ClipLeft, look.frame, since(before)),
            (Some(_), Some(_)) | (None, None) => {}
        }
        false
    }

    /// 次に書くフレームで起きることが、すべて済んだ。境と、鳴っている鍵の違いに、印を付ける。
    pub(crate) fn look(&mut self, look: &Look<'_>, held: impl Iterator<Item = Down>) {
        let Some(order) = self.order else {
            return;
        };
        let begins = match order.into {
            None => {
                if self.recorder.is_given_up() {
                    let at = look.rolling.as_ref();
                    let at = at.map_or(Beats::ZERO, |(_, at)| at.position);
                    self.recorder.end(TakeEnd::Asked, look.frame, at, 0);
                }
                if let Some((_, at)) = &look.rolling {
                    self.recorder.due(at, look.document, look.applied);
                }
                self.hear_edge()
            }
            Some(into) => {
                let asked = AskedAt::from(order.when);
                let now = asked.standing(look.document, look.applied) == Standing::Now;
                now && self.follow_clip(look, into)
            }
        };
        let at = match (&look.rolling, self.lap) {
            (Some((_, at)), Some(lap)) => lap.origin.elapsed(at.position),
            (Some((_, at)), None) => at.position,
            (None, _) => Beats::ZERO,
        };
        // 境の印と同じフレームでは、境の拍から。フレームの頭の拍は、境の拍より、多くて 1 フレームぶん手前にある。
        let last = self.jots.last();
        let edge = last.filter(|own| own.frame == look.frame).map(|own| own.at);
        let at = edge.map_or(at, |edge| edge.max(at));
        let mut now: [Option<Down>; PLACES] = [None; PLACES];
        for down in held {
            if let Some(place) = now.get_mut(down.place) {
                *place = Some(down);
            }
        }
        self.let_go(&now, (look.frame, at), begins);
        if begins {
            self.tell_early(look, at);
        }
        self.tell_fleeting(&now, (look.frame, at));
        self.strike(&now, (look.frame, at), begins);
    }

    /// 弾いたフレームのうちに離した鍵。
    fn tell_fleeting(&mut self, now: &[Option<Down>; PLACES], (frame, at): (SampleFrame, Beats)) {
        if self.fresh.len() >= MAX_JOTS {
            self.end(TakeEnd::Crowded, frame, at);
        }
        for index in 0..self.fresh.len() {
            let Some(down) = self.fresh.get(index).copied() else {
                continue;
            };
            let held = now.get(down.place).copied().flatten();
            if held.is_some_and(|held| held.tag == down.tag) {
                continue;
            }
            let (key, pitch, velocity) = (down.tag, down.pitch, down.velocity);
            if self.open {
                let struck = Jotted::Struck {
                    key,
                    pitch,
                    velocity,
                };
                self.push(frame, at, struck);
                self.push(frame, at, Jotted::Let { key });
            } else {
                let seen = Seen {
                    tag: key,
                    pitch,
                    velocity,
                    since: frame,
                };
                self.remember(seen, frame);
            }
        }
        self.fresh.clear();
    }

    /// 始まる少し前に押して、もう離した鍵。
    fn tell_early(&mut self, look: &Look<'_>, at: Beats) {
        let Some((timeline, _)) = look.rolling else {
            return;
        };
        let from = timeline.beats_at(look.frame);
        for step in 0..KEYS {
            // 古いものから。
            let place = self.past.get_mut((self.turn + step) % KEYS);
            let Some(Past { key, frames }) = place.and_then(Option::take) else {
                continue;
            };
            let ago = look.frame.frames_since(key.since).unwrap_or(0);
            if ago > self.early {
                continue;
            }
            let until = timeline.beats_at(look.frame.saturating_add(frames));
            let early = Jotted::Early {
                pitch: key.pitch,
                velocity: key.velocity,
                length: until.checked_sub(from).unwrap_or(Beats::ZERO),
            };
            self.push(look.frame, at, early);
        }
    }

    /// 前に見たときに鳴っていて、もう鳴っていない鍵。`begins` なら、いま始まったところなので、始まる前に離した鍵になる。
    fn let_go(
        &mut self,
        now: &[Option<Down>; PLACES],
        (frame, at): (SampleFrame, Beats),
        begins: bool,
    ) {
        for (place, now) in now.iter().enumerate() {
            let Some(seen) = self.seen.get_mut(place) else {
                continue;
            };
            let gone = seen.take_if(|own| now.is_none_or(|now| now.tag != own.tag));
            match gone {
                Some(gone) if self.open && !begins => {
                    self.push(frame, at, Jotted::Let { key: gone.tag });
                }
                Some(gone) => self.remember(gone, frame),
                None => {}
            }
        }
    }

    /// 新しく鳴り始めた鍵。`begins` なら、押さえている鍵は、どれも、いま始まったことになる。
    fn strike(
        &mut self,
        now: &[Option<Down>; PLACES],
        (frame, at): (SampleFrame, Beats),
        begins: bool,
    ) {
        for (place, down) in now.iter().enumerate() {
            let (Some(seen), Some(down)) = (self.seen.get_mut(place), down) else {
                continue;
            };
            let new = seen.is_none();
            if new {
                *seen = Some(Seen {
                    tag: down.tag,
                    pitch: down.pitch,
                    velocity: down.velocity,
                    since: frame,
                });
            }
            if !self.open {
                continue;
            }
            if new || begins {
                let struck = Jotted::Struck {
                    key: down.tag,
                    pitch: down.pitch,
                    velocity: down.velocity,
                };
                self.push(frame, at, struck);
            }
            if down.bent && !self.bent {
                self.bent = true;
                self.push(frame, at, Jotted::Bent);
            }
        }
    }

    fn remember(&mut self, key: Seen, now: SampleFrame) {
        let frames = now.frames_since(key.since).unwrap_or(0);
        if let Some(place) = self.past.get_mut(self.turn % KEYS) {
            *place = Some(Past { key, frames });
        }
        self.turn = (self.turn + 1) % KEYS;
    }
}

impl Engine {
    /// 弾いた鍵の印を頼む。次の `render` から、終わりの印まで。前の頼みが終わっていなければ、それは印なしで忘れられる。
    pub fn jot_down(&mut self, order: JotOrder) {
        self.jotter.begin(order);
    }

    /// 頼んだ印を終える: 新しいクリップに録っているなら次の境界で、重ねているなら次の `render` の頭で。
    pub const fn stop_jotting(&mut self) {
        self.jotter.stop();
    }

    /// 頼まれた印を、終わりの印を出さずにやめる: 受け取る側が、もういない。
    pub const fn cancel_jotting(&mut self) {
        self.jotter.cancel();
    }

    /// 最後の `render` のあいだの、弾いた鍵の印 (起きた順)。
    #[must_use]
    pub fn jots(&self) -> &[Jot] {
        self.jotter.jots()
    }

    /// 書き取っている最中なら、次に書くフレームの頭の、印の拍。
    #[must_use]
    pub fn jotting_at(&self) -> Option<Beats> {
        let position = self.transport.position_at(self.frame)?;
        self.jotter.beat_at(position.beats())
    }

    /// `render` の頭で、計画を当てる前に: 計画が、曲を止める・動かす・別の文書にするものなら、ここで終わる。
    pub(crate) fn jot_adopting(&mut self, plan: &RenderPlan, changed: bool) {
        let position = self.transport.position_at(self.frame);
        let position = position.map_or(Beats::ZERO, BeatPosition::beats);
        let next = changed.then(|| (plan.generation(), Applied::of(plan.transport())));
        let lost = plan.sample_rate() != self.rate;
        self.jotter.adopt(next, lost, (self.frame, position));
    }

    /// 次に書くフレームで起きることが、すべて済んだ。書き取るトラックの、境と鍵に印を付ける。
    pub(crate) fn jot(&mut self, plan: &RenderPlan, wrapped: Option<(Beats, Beats)>) {
        let wanted = self.jotter.track();
        let slots = &self.slots;
        let tracks = plan.tracks().iter().zip(&slots.route);
        let found = tracks
            .into_iter()
            .find(|(track, _)| Some(track.id) == wanted);
        let hand = found.and_then(|(_, slot)| slots.hands.get(*slot).copied());
        let look = Look {
            frame: self.frame,
            document: plan.generation(),
            applied: self.transport.applied(),
            rolling: (self.transport.timeline())
                .map(|timeline| (timeline, self.record_at(plan, timeline, wrapped))),
            track: found.and_then(|(track, slot)| Some((track, slots.lanes.get(*slot)?))),
        };
        let keys = slots.fingers.held_by(hand.unwrap_or_default());
        let keys = keys.map(|(strike, bend)| Down {
            bent: bend.to_bits() != 1.0_f64.to_bits(),
            ..Down::from(&strike)
        });
        let taps = self.presses.held().filter(|tap| Some(tap.track) == wanted);
        let taps = taps.map(Down::from);
        self.jotter.look(&look, keys.chain(taps));
    }
}
