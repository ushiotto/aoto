//! 演奏を曲に録る: エンジンの印 ([`aoto_engine::marks`]) から、曲のどこに何を並べるかを決める。
//!
//! ここは計算だけで、文書にも時計にも触らない。
//!
//! - **曲を鳴らしているだけのところには、何も書かない。** 書くのは、起動したクリップが鳴っていた区間と、止めてあった区間 (空ける)。
//! - **同じ拍を 2 度通ったら、あとが残る。** ループの折り返しで戻ったら、前の周のものは、いまの周が通ったところだけ置き換わる。
//!   曲に戻していたところは、書かなかったのと同じ: 前の周に書いたものも、そのまま残る。
//! - **`offset` は、クリップの頭からどれだけ進んでいるか。** 折り返しをまたいで鳴り続けると、頭は曲の頭より前になりうる。

use std::collections::{BTreeMap, BTreeSet};

use aoto_core::{
    Beats, Clip, ClipId, Performed, PerformedClip, PerformedStretch, Project, TakeEnd, TrackId,
};
use aoto_engine::marks::{Marked, Played, PlayedMark};
use aoto_ipc::{PerformedNow, PerformedSpan, PerformedTrack};

/// 書く区間 1 つに、置くもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Laid {
    /// 空ける。
    Rest,
    /// `clip` の、頭から `offset` だけ進んだところから。
    Clip { clip: ClipId, offset: Beats },
}

/// 曲の `[start, end)` に `what` を置く。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stretch {
    pub start: Beats,
    pub end: Beats,
    pub what: Laid,
}

/// トラックが、いま鳴らしているもの。`since` から先は、まだ書いていない。
#[derive(Debug, Clone, Copy)]
struct Sounding {
    since: Beats,
    now: Played,
}

/// 録っている演奏。印を順に聞く。
#[derive(Debug, Clone, Default)]
pub struct Performance {
    began: Option<Beats>,
    ended: Option<(Beats, TakeEnd)>,
    now: BTreeMap<TrackId, Sounding>,
    laid: BTreeMap<TrackId, Vec<Stretch>>,
    /// 鳴ったクリップの、はじめに見たときの写し。`None` は、まだ見ていない。
    copies: BTreeMap<ClipId, Option<Box<Clip>>>,
}

impl Performance {
    /// 鳴ったクリップを、いまの文書から写しておく。あとで消されても、並べられるように。印を聞くたびに、すぐあとで呼ぶ。
    pub fn keep_copies(&mut self, project: &Project) {
        let missing = self.copies.iter_mut().filter(|(_, own)| own.is_none());
        for (id, copy) in missing {
            let mut slots = project
                .tracks
                .iter()
                .flat_map(|own| own.clips.iter().flatten());
            *copy = slots.find(|own| own.id == *id).cloned().map(Box::new);
        }
    }

    /// 曲に並べる編集の中身。`project` にまだあるクリップは、写しを付けない。
    #[must_use]
    pub fn performed(&self, project: &Project) -> Vec<Performed> {
        let slots = project
            .tracks
            .iter()
            .flat_map(|own| own.clips.iter().flatten());
        let there: BTreeSet<ClipId> = slots.map(|own| own.id).collect();
        let clip = |id: ClipId, offset| PerformedClip {
            id,
            offset,
            kept: (self.copies.get(&id).cloned().flatten()).filter(|_| !there.contains(&id)),
        };
        let stretch = |own: &Stretch| PerformedStretch {
            start: own.start,
            end: own.end,
            clip: match own.what {
                Laid::Rest => None,
                Laid::Clip { clip: id, offset } => Some(clip(id, offset)),
            },
        };
        let each = self.laid.iter().map(|(track, all)| Performed {
            track: *track,
            stretches: all.iter().map(stretch).collect(),
        });
        each.collect()
    }

    /// 印を 1 つ聞く。終わりの印より後ろのものは、ない。
    pub fn hear(&mut self, mark: &PlayedMark) {
        match mark.what {
            Marked::Began => self.began = Some(mark.beat),
            Marked::Source { track, now } => {
                self.close(track, mark.beat);
                if let Played::Clip { clip, .. } = now {
                    self.copies.entry(clip).or_default();
                }
                let since = mark.beat;
                self.now.insert(track, Sounding { since, now });
            }
            Marked::Wrapped { end } => {
                self.close_all(end);
                let by = Beats::from_ticks(end.ticks().saturating_sub(mark.beat.ticks()));
                for own in self.now.values_mut() {
                    own.since = mark.beat;
                    if let Played::Clip { origin, .. } = &mut own.now {
                        *origin = origin.moved_back(by);
                    }
                }
            }
            Marked::Ended(why) => {
                self.close_all(mark.beat);
                self.now.clear();
                self.ended = Some((mark.beat, why));
            }
        }
    }

    /// 画面に出す形で、演奏したトラックのすべて。
    #[must_use]
    pub fn tracks(&self) -> Vec<PerformedTrack> {
        let clip_of = |what: Laid| match what {
            Laid::Rest => None,
            Laid::Clip { clip, .. } => Some(clip),
        };
        let now_of = |track: &TrackId| {
            let Sounding { since, now } = self.now.get(track)?;
            let clip = match now {
                Played::Song => return None,
                Played::Stopped => None,
                Played::Clip { clip, .. } => Some(*clip),
            };
            let start = since.to_f64();
            Some(PerformedNow { start, clip })
        };
        let all: BTreeSet<&TrackId> = self.now.keys().chain(self.laid.keys()).collect();
        let each = all.into_iter().map(|track| {
            let laid = self.laid.get(track).into_iter().flatten();
            let spans = laid.map(|own| PerformedSpan {
                start: own.start.to_f64(),
                end: own.end.to_f64(),
                clip: clip_of(own.what),
            });
            PerformedTrack {
                track: *track,
                spans: spans.collect(),
                now: now_of(track),
            }
        });
        each.collect()
    }

    /// 並べるクリップの数。
    #[must_use]
    pub fn clips(&self) -> usize {
        let all = self.laid.values().flatten();
        all.filter(|own| own.what != Laid::Rest).count()
    }

    /// 録り始めた拍。
    #[must_use]
    pub const fn began(&self) -> Option<Beats> {
        self.began
    }

    #[must_use]
    pub const fn ended(&self) -> Option<(Beats, TakeEnd)> {
        self.ended
    }

    /// 曲に並べるもの。トラックごとに、始まりの順で、重ならない。
    #[must_use]
    pub const fn laid(&self) -> &BTreeMap<TrackId, Vec<Stretch>> {
        &self.laid
    }

    fn close_all(&mut self, end: Beats) {
        let tracks: Vec<TrackId> = self.now.keys().copied().collect();
        for track in tracks {
            self.close(track, end);
        }
    }

    /// `track` がいま鳴らしているものを、`end` まで書く。
    fn close(&mut self, track: TrackId, end: Beats) {
        let Some(Sounding { since, now }) = self.now.get(&track).copied() else {
            return;
        };
        let what = match now {
            Played::Song => return,
            Played::Stopped => Laid::Rest,
            Played::Clip { clip, origin, .. } => Laid::Clip {
                clip,
                offset: origin.elapsed(since),
            },
        };
        if since < end {
            let new = Stretch {
                start: since,
                end,
                what,
            };
            put(self.laid.entry(track).or_default(), new);
        }
    }
}

/// `new` を置く。下にあるものは、`new` の範囲だけなくなる。
fn put(laid: &mut Vec<Stretch>, new: Stretch) {
    let mut kept = Vec::with_capacity(laid.len() + 2);
    for own in laid.drain(..) {
        if own.start < new.start {
            let end = own.end.min(new.start);
            kept.push(Stretch { end, ..own });
        }
        if own.end > new.end {
            kept.push(own.starting_at(own.start.max(new.end)));
        }
    }
    kept.push(new);
    kept.sort_by_key(|own| own.start);
    *laid = kept;
}

impl Stretch {
    /// 頭を `start` まで削る。中身は、曲の上で動かない。
    fn starting_at(self, start: Beats) -> Self {
        let cut = start.ticks().saturating_sub(self.start.ticks());
        let what = match self.what {
            Laid::Rest => Laid::Rest,
            Laid::Clip { clip, offset } => Laid::Clip {
                clip,
                offset: offset.saturating_add(Beats::from_ticks(cut)),
            },
        };
        Self {
            start,
            what,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aoto_core::{ClipOrigin, SampleFrame};
    use proptest::prelude::*;

    const TRACK: TrackId = TrackId::from_number(1);

    fn at(quarters: u64) -> Beats {
        Beats::from_ticks(quarters * aoto_core::TICKS_PER_BEAT / 4)
    }

    fn clip(id: u64, origin: Beats) -> Played {
        Played::Clip {
            clip: ClipId::from_number(id),
            origin: ClipOrigin::at(origin),
            launch: id,
        }
    }

    fn hear(all: &[(u64, Marked)]) -> Performance {
        let mut own = Performance::default();
        for (beat, what) in all {
            own.hear(&PlayedMark {
                frame: SampleFrame::ZERO,
                beat: at(*beat),
                what: *what,
            });
        }
        own
    }

    fn source(now: Played) -> Marked {
        Marked::Source { track: TRACK, now }
    }

    fn laid(id: u64, start: u64, end: u64, offset: u64) -> Stretch {
        Stretch {
            start: at(start),
            end: at(end),
            what: Laid::Clip {
                clip: ClipId::from_number(id),
                offset: at(offset),
            },
        }
    }

    fn rest(start: u64, end: u64) -> Stretch {
        Stretch {
            start: at(start),
            end: at(end),
            what: Laid::Rest,
        }
    }

    const ENDED: Marked = Marked::Ended(TakeEnd::Asked);

    #[test]
    fn what_sounded_is_laid_where_it_sounded_and_the_song_is_left_alone() {
        let own = hear(&[
            (2, Marked::Began),
            (2, source(clip(1, at(0)))),
            (6, source(clip(2, at(6)))),
            (8, source(Played::Stopped)),
            (9, source(Played::Song)),
            (12, source(clip(1, at(12)))),
            (15, ENDED),
        ]);
        // 録り始める前から鳴っていたクリップは、途中から。
        let expected = [
            laid(1, 2, 6, 2),
            laid(2, 6, 8, 0),
            rest(8, 9),
            laid(1, 12, 15, 0),
        ];
        assert_eq!(own.laid()[&TRACK], expected);
        assert_eq!(own.began(), Some(at(2)));
        assert_eq!(own.ended(), Some((at(15), TakeEnd::Asked)));
    }

    #[test]
    fn a_later_turn_of_the_loop_replaces_only_what_it_passed() {
        let own = hear(&[
            (0, Marked::Began),
            (0, source(clip(1, at(0)))),
            (8, Marked::Wrapped { end: at(8) }),
        ]);
        assert_eq!(own.laid()[&TRACK], [laid(1, 0, 8, 0)]);
        let own = hear(&[
            (0, Marked::Began),
            (0, source(clip(1, at(0)))),
            (0, Marked::Wrapped { end: at(8) }),
            (2, source(clip(2, at(2)))),
            (5, ENDED),
        ]);
        // 2 周めの頭は、8 進んだところ。通っていない 5 から先は、1 周めのまま。
        let expected = [laid(1, 0, 2, 8), laid(2, 2, 5, 0), laid(1, 5, 8, 5)];
        assert_eq!(own.laid()[&TRACK], expected);
    }

    #[test]
    fn what_ends_where_it_began_leaves_nothing() {
        let own = hear(&[
            (4, Marked::Began),
            (4, source(clip(1, at(4)))),
            (4, source(Played::Song)),
            (4, ENDED),
        ]);
        assert!(own.laid().is_empty());
    }

    proptest! {
        /// 1/4 拍ごとに、いちばんあとに通ったときに鳴っていたものと、並べたものが同じ。重ならず、始まりの順。
        #[test]
        fn the_last_pass_over_every_beat_is_what_is_laid(
            steps in prop::collection::vec((1..5_u64, 0..6_u64), 1..40),
            (from, len) in (0..4_u64, 1..10_u64),
        ) {
            let to = from + len;
            let mut truth: BTreeMap<u64, (Option<u64>, u64)> = BTreeMap::new();
            let (mut beat, mut now, mut age) = (from, 5_u64, 0_u64);
            let mut own = hear(&[(beat, Marked::Began)]);
            let mut say = |beat: u64, what| own.hear(&PlayedMark { frame: SampleFrame::ZERO, beat: at(beat), what });
            for (length, next) in steps {
                (now, age) = (next, 0);
                say(beat, source(match now { 4 => Played::Stopped, 5 => Played::Song, id => clip(id, at(beat)) }));
                for _ in 0..length {
                    match now { 4 => { truth.insert(beat, (None, 0)); } 5 => {} id => { truth.insert(beat, (Some(id), age)); } }
                    beat += 1;
                    age += 1;
                    if beat == to {
                        beat = from;
                        say(from, Marked::Wrapped { end: at(to) });
                    }
                }
            }
            let _ = (now, age);
            say(beat, ENDED);
            let none = Vec::new();
            let laid = own.laid().get(&TRACK).unwrap_or(&none);
            prop_assert!(laid.windows(2).all(|pair| pair[0].end <= pair[1].start));
            for beat in from..to {
                let found = laid.iter().find(|own| own.start <= at(beat) && at(beat) < own.end);
                let found = found.map(|own| match own.starting_at(at(beat)).what {
                    Laid::Rest => (None, 0),
                    Laid::Clip { clip, offset } => (Some(clip.get()), offset.ticks() / at(1).ticks()),
                });
                prop_assert_eq!(found, truth.get(&beat).copied());
            }
        }
    }
}
