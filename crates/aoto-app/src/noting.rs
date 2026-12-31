//! 弾いた鍵の印 ([`aoto_engine::jot`]) から、クリップに入れるノートを作る。計算だけで、文書にも音にも触らない。
//!
//! - **新しいクリップ**: 始まりから終わりまでを、曲の小節に切り上げた長さ。途中で折り返したら (ループ、パンチの 2 度め)、最後に回った
//!   範囲ちょうどの長さで、どの周で弾いたものも重ねる。範囲の外で弾いたものは入らず、数える。
//! - **重ねるとき**: 位置は、弾いたときのクリップの長さで決める。並べるときのクリップより後ろになったものは入らず、数える
//!   (長さを縮めたら、鳴らないところ)。
//! - **クリップの終わりを越えて押さえていた鍵** は、終わりまでと、頭からの 2 つに分ける: エンジンは、クリップの終わりを越えて鳴らさない。
//!   1 周ぶんより長く押さえていたら、クリップいっぱいの 1 つにする。
//! - **格子に寄せる** なら、始まりだけを、いちばん近い線へ。それがクリップの終わりなら、頭へ。長さは変えない。

use std::collections::BTreeMap;

use aoto_core::{Beats, NewNote, QuantizeGrid, TakeEnd};
use aoto_engine::jot::{Jot, Jotted};

/// ノートのいちばん短い長さ。押したフレームのうちに離した鍵も、鳴ったなら残す。
const SHORTEST: Beats = Beats::from_ticks(1);

/// 押さえていたひと続き、`[start, end)`。新しいクリップなら曲の拍、重ねているならクリップの中の位置 (終わりは、越えてよい)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Piece {
    start: Beats,
    end: Beats,
}

/// 鍵 1 つを 1 度押したもの。周をまたいで押さえていたら、周ごとの `pieces`。
#[derive(Debug, Clone, PartialEq)]
struct Press {
    pitch: u8,
    velocity: u8,
    pieces: Vec<Piece>,
    /// まだ押さえているなら、いまの周での始まり。
    since: Option<Beats>,
    /// 押した拍 (折り返す前の、印の拍のまま)。そのあと周が替わったら、0。
    from: Beats,
    /// 離した拍 (折り返す前の、印の拍のまま)。そのあと周が替わったら、もう過ぎている。
    until: Option<Beats>,
}

/// 新しいクリップの範囲。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Home {
    start: Beats,
    /// 折り返していれば、範囲の終わり。
    end: Option<Beats>,
}

/// 書き取っているもの。
#[derive(Debug, Clone, Default)]
pub(crate) struct Noting {
    /// 押した順。
    presses: Vec<Press>,
    /// 押さえている鍵の、`presses` での場所。
    held: BTreeMap<u64, usize>,
    /// もう離した鍵の、`presses` での場所。離した順。
    let_go: Vec<usize>,
    home: Option<Home>,
    /// 重ねているクリップの、いまの長さ。
    lap: Option<Beats>,
    open: bool,
    /// 最後に閉じた拍。
    closed: Option<Beats>,
    bent: bool,
    ended: Option<TakeEnd>,
}

/// クリップに入れるもの。
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Written {
    /// 新しいクリップの長さ (拍)。重ねるなら、いまの長さ。
    pub(crate) beats: f64,
    /// 始まりの順 (同じなら、低い音から)。
    pub(crate) notes: Vec<NewNote>,
    /// 範囲の外で弾いたので、入れなかった数。
    pub(crate) outside: usize,
    /// `notes` の 1 つずつが、どの鍵のものか。
    pub(crate) of: Vec<From>,
}

/// ノートのもとの鍵。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct From {
    /// 何番めに押したか (0 始まり)。
    pub(crate) press: usize,
    /// クリップの終わりで 2 つに分けた、頭からのほうか。
    pub(crate) second: bool,
    /// 格子に寄せて、うしろへ動いたぶん。
    later: Beats,
}

/// どこに入れるか。
#[derive(Debug, Clone, Copy)]
pub(crate) enum Into {
    /// 新しいクリップ。長さは `bar` の倍数で、`most` まで。
    New { bar: Beats, most: Beats },
    /// 長さが `length` のクリップに重ねる。
    Over { length: Beats },
}

impl Noting {
    pub(crate) fn hear(&mut self, jot: &Jot) {
        let at = jot.at;
        match jot.what {
            Jotted::Opened { lap } => self.enter(at, lap),
            Jotted::Turned { closed, lap } => {
                self.leave(closed);
                self.enter(at, lap);
                for own in &mut self.presses {
                    (own.from, own.until) = (Beats::ZERO, None);
                }
                self.hold_on(at);
            }
            Jotted::Closed { .. } => self.close(at),
            Jotted::Struck {
                key,
                pitch,
                velocity,
            } => {
                // パンチに 2 度めに入ったときは、押さえたままの鍵が、もう 1 度出る。
                let known = self.held.get(&key).copied();
                let since = Some(at);
                if let Some(own) = known.and_then(|index| self.presses.get_mut(index)) {
                    own.since = since;
                } else {
                    self.held.insert(key, self.presses.len());
                    self.presses.push(Press {
                        pitch,
                        velocity,
                        pieces: Vec::new(),
                        since,
                        from: at,
                        until: None,
                    });
                }
            }
            Jotted::Let { key } => {
                let index = self.held.remove(&key);
                if let Some(own) = index.and_then(|index| self.presses.get_mut(index)) {
                    own.let_go(at, self.lap);
                }
                self.let_go.extend(index);
            }
            Jotted::Early {
                pitch,
                velocity,
                length,
            } => {
                let mut own = Press {
                    pitch,
                    velocity,
                    pieces: Vec::new(),
                    since: Some(at),
                    from: at,
                    until: None,
                };
                own.let_go(at.saturating_add(length), self.lap);
                self.let_go.push(self.presses.len());
                self.presses.push(own);
            }
            Jotted::Bent => self.bent = true,
            Jotted::Ended(why) => {
                if self.open {
                    self.close(at);
                }
                self.held.clear();
                self.ended = Some(why);
            }
        }
    }

    /// 押した数。
    pub(crate) fn count(&self) -> usize {
        self.presses.len()
    }

    /// もう離した鍵の数。
    pub(crate) fn released(&self) -> usize {
        self.presses.len() - self.held.len()
    }

    /// 手で弾いた音が、置くところでも、もう終わっているか。終わっていれば、クリップから鳴らしても、同じ 1 度を 2 度は鳴らさない:
    /// 格子に寄せて、うしろへ動いたものも、弾いた周では鳴らない。`now` は、いまの印の拍。
    pub(crate) fn is_over(&self, of: From, now: Beats) -> bool {
        let press = self.presses.get(of.press);
        press.is_some_and(|own| {
            let until = own.until.map(|until| until.saturating_add(of.later));
            own.since.is_none() && until.is_none_or(|until| until <= now)
        })
    }

    /// 離した鍵のうち `added` でないものが、`by` までに、また鳴る番になりうるか。番は、押してから 1 周より前には来ない (格子が
    /// 前へ寄せるのは、間隔の半分まで)。置くところを決めずに、鍵を見るだけで分かる。
    pub(crate) fn may_come_round(
        &self,
        by: Beats,
        grid: Option<QuantizeGrid>,
        added: impl Fn(usize) -> bool,
    ) -> bool {
        let early = grid.and_then(|grid| Beats::from_f64(grid.beats() / 2.0).ok());
        let by = by.saturating_add(early.unwrap_or(Beats::ZERO));
        let lap = self.lap.unwrap_or(Beats::ZERO);
        let mut waiting = self.presses.iter().enumerate();
        waiting.any(|(press, own)| {
            own.since.is_none() && own.from.saturating_add(lap) <= by && !added(press)
        })
    }

    /// 重ねているクリップの、鳴っていたときの長さ。
    pub(crate) const fn lap(&self) -> Option<Beats> {
        self.lap
    }

    /// 新しいクリップが、長さの上限に届く拍。折り返したら、範囲の長さで決まるので、ない。
    pub(crate) fn limit(&self) -> Option<Beats> {
        let home = self
            .home
            .filter(|own| self.lap.is_none() && own.end.is_none())?;
        let most = Beats::from_f64(aoto_core::MAX_CLIP_BEATS).ok()?;
        self.open.then(|| home.start.saturating_add(most))
    }

    /// 録り始めた、曲の拍 (重ねて録るなら、クリップの頭から進んだ長さ)。
    pub(crate) fn began(&self) -> Option<Beats> {
        self.home.map(|own| own.start)
    }

    pub(crate) const fn has_begun(&self) -> bool {
        self.home.is_some()
    }

    pub(crate) const fn bent(&self) -> bool {
        self.bent
    }

    pub(crate) const fn ended(&self) -> Option<TakeEnd> {
        self.ended
    }

    /// クリップに入れるもの。まだ押さえている鍵は、最後に閉じたところまで (終わりの印を聞いてから呼ぶ)。
    pub(crate) fn written(&self, into: Into, grid: Option<QuantizeGrid>) -> Written {
        let (start, length, splits) = match into {
            Into::Over { length } => (Beats::ZERO, length, true),
            Into::New { bar, most } => {
                let Some(home) = self.home else {
                    return Written::default();
                };
                let end = home.end.or(self.closed).unwrap_or(home.start);
                let own = end.checked_sub(home.start).unwrap_or(Beats::ZERO);
                let bar = bar.ticks().max(1);
                let whole = own.ticks().div_ceil(bar).max(1).saturating_mul(bar);
                let length = if home.end.is_some() {
                    own
                } else {
                    Beats::from_ticks(whole)
                };
                (home.start, length.min(most), home.end.is_some())
            }
        };
        let folds = matches!(into, Into::Over { .. });
        let mut written = Written {
            beats: length.to_f64(),
            ..Written::default()
        };
        let mut notes = Vec::new();
        for (press, own) in self.presses.iter().enumerate() {
            let Some((at, held)) = own.inside(start, length, folds) else {
                written.outside += 1;
                continue;
            };
            notes.extend(own.placed((press, at, held), (length, splits), grid));
        }
        notes.sort_by_key(|(at, pitch, ..)| (*at, *pitch));
        written.of = notes.iter().map(|own| own.4).collect();
        written.notes = notes.into_iter().map(note_of).collect();
        written
    }

    /// 離した順の、`seen` 番めから先の鍵。離した鍵は、もう変わらない。
    pub(crate) fn let_go_since(&self, seen: usize) -> &[usize] {
        self.let_go.get(seen..).unwrap_or(&[])
    }

    /// 長さ `length` のクリップに重ねるなら、`press` 番めの鍵が入るところ ([`written`](Self::written) と同じ)。
    pub(crate) fn written_alone(
        &self,
        press: usize,
        length: Beats,
        grid: Option<QuantizeGrid>,
    ) -> Vec<NewNote> {
        let own = self.presses.get(press);
        let found = own.and_then(|own| Some((own, own.inside(Beats::ZERO, length, true)?)));
        found.map_or_default(|(own, (at, held))| {
            let placed = own.placed((press, at, held), (length, true), grid);
            placed.map(note_of).collect()
        })
    }

    fn enter(&mut self, at: Beats, lap: Option<Beats>) {
        // 2 度めに入った: 前に閉じたところまでが、1 周。
        let end = self.closed;
        self.home = Some(Home { start: at, end });
        self.lap = lap;
        self.open = true;
    }

    /// いまの周を `at` で終える。鍵は、まだ押さえている。
    fn leave(&mut self, at: Beats) {
        for index in self.held.values() {
            if let Some(own) = self.presses.get_mut(*index) {
                own.let_go(at, self.lap);
            }
        }
        self.closed = Some(at);
    }

    fn hold_on(&mut self, at: Beats) {
        for index in self.held.values() {
            if let Some(own) = self.presses.get_mut(*index) {
                own.since = Some(at);
            }
        }
    }

    fn close(&mut self, at: Beats) {
        self.leave(at);
        self.open = false;
    }
}

/// 置くところの決まったノート 1 つ: 位置、音程、長さ、強さ、もとの鍵。
type Placed = (Beats, u8, Beats, u8, From);

impl Press {
    /// 位置 `at` から `held` のあいだ鳴っていた、`press` 番めの鍵を、長さ `length` のクリップに置く。`splits` なら、終わりを越えたぶんは、
    /// 頭からの 2 つめ。ほかの鍵には、よらない。
    fn placed(
        &self,
        (press, at, held): (usize, Beats, Beats),
        (length, splits): (Beats, bool),
        grid: Option<QuantizeGrid>,
    ) -> impl Iterator<Item = Placed> {
        let line = grid.map_or(at, |grid| nearest(at, grid));
        let later = line.checked_sub(at).unwrap_or(Beats::ZERO);
        let (pitch, velocity) = (self.pitch, self.velocity);
        let note = move |at: Beats, held: Beats, second: bool| {
            let of = From {
                press,
                second,
                later,
            };
            (at, pitch, held, velocity, of)
        };
        // クリップの終わりから先の線は、頭。
        let at = if line < length { line } else { Beats::ZERO };
        let rest = length.checked_sub(at).unwrap_or(Beats::ZERO);
        let (first, second) = if held >= length {
            (note(Beats::ZERO, length, false), None)
        } else {
            let over = held.checked_sub(rest).filter(|own| *own > Beats::ZERO);
            let over = over.filter(|_| splits);
            let first = note(at, held.min(rest), false);
            (first, over.map(|over| note(Beats::ZERO, over, true)))
        };
        std::iter::once(first).chain(second)
    }

    fn let_go(&mut self, end: Beats, lap: Option<Beats>) {
        if let Some(start) = self.since.take() {
            self.until = Some(end);
            let length = end.checked_sub(start).unwrap_or(Beats::ZERO).max(SHORTEST);
            let lap = lap.map(Beats::ticks).filter(|lap| *lap > 0);
            let start = lap.map_or(start, |lap| Beats::from_ticks(start.ticks() % lap));
            let end = start.saturating_add(length);
            self.pieces.push(Piece { start, end });
        }
    }

    /// 範囲 `[start, start + length)` に入るぶん: 頭からの位置と、合わせた長さ。`folds` なら、範囲を越えたぶんは次の周のもの。
    fn inside(&self, start: Beats, length: Beats, folds: bool) -> Option<(Beats, Beats)> {
        let end = start.saturating_add(length);
        let mut found = None;
        for piece in &self.pieces {
            let to = if folds { piece.end } else { piece.end.min(end) };
            let from = piece.start.max(start);
            if let Some(held) = to.checked_sub(from).filter(|own| *own > Beats::ZERO) {
                if from < end {
                    let (_, all) = found.get_or_insert((from, Beats::ZERO));
                    *all = all.saturating_add(held);
                }
            }
        }
        let (from, all) = found?;
        Some((from.checked_sub(start)?, all))
    }
}

fn note_of((at, pitch, held, velocity, _): Placed) -> NewNote {
    NewNote {
        pitch,
        start: at.to_f64(),
        length: held.to_f64(),
        velocity,
    }
}

/// `at` に、いちばん近い線。
fn nearest(at: Beats, grid: QuantizeGrid) -> Beats {
    let step = Beats::from_f64(grid.beats()).map_or(1, Beats::ticks).max(1);
    Beats::from_ticks((at.ticks() + step / 2) / step * step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aoto_core::SampleFrame;

    fn beats(at: f64) -> Beats {
        Beats::from_f64(at).expect("beats")
    }

    fn heard(jots: &[(f64, Jotted)]) -> Noting {
        let mut own = Noting::default();
        for (at, what) in jots {
            own.hear(&Jot {
                frame: SampleFrame::ZERO,
                at: beats(*at),
                what: *what,
            });
        }
        own
    }

    const OPEN: Jotted = Jotted::Opened { lap: None };
    const SHUT: Jotted = Jotted::Closed { whole: false };
    const DONE: Jotted = Jotted::Ended(TakeEnd::Asked);

    fn on(pitch: u8) -> Jotted {
        Jotted::Struck {
            key: pitch.into(),
            pitch,
            velocity: 100,
        }
    }

    fn off(pitch: u8) -> Jotted {
        Jotted::Let { key: pitch.into() }
    }

    fn turn(closed: f64) -> Jotted {
        Jotted::Turned {
            closed: beats(closed),
            lap: None,
        }
    }

    /// 4 拍の小節の、新しいクリップ。
    fn new(own: &Noting, grid: Option<QuantizeGrid>) -> (f64, Vec<(u8, f64, f64)>, usize) {
        let into = Into::New {
            bar: beats(4.0),
            most: beats(1_024.0),
        };
        plain(own.written(into, grid))
    }

    fn plain(own: Written) -> (f64, Vec<(u8, f64, f64)>, usize) {
        let notes = own.notes.iter();
        let notes = notes
            .map(|own| (own.pitch, own.start, own.length))
            .collect();
        (own.beats, notes, own.outside)
    }

    #[test]
    fn a_new_clip_is_whole_bars_from_where_it_began() {
        let own = heard(&[
            (8.0, OPEN),
            (8.5, on(60)),
            (9.0, on(64)),
            (9.25, off(60)),
            (12.5, SHUT),
            (12.5, DONE),
        ]);
        let notes = vec![(60, 0.5, 0.75), (64, 1.0, 3.5)];
        assert_eq!(new(&own, None), (8.0, notes, 0));
        assert_eq!((own.count(), own.ended()), (2, Some(TakeEnd::Asked)));
        // ちょうど小節なら、増えない。
        let own = heard(&[(0.0, OPEN), (4.0, SHUT), (4.0, DONE)]);
        assert_eq!(new(&own, None), (4.0, vec![], 0));
        assert_eq!(new(&heard(&[(0.0, DONE)]), None), (0.0, vec![], 0));
    }

    /// どの周で弾いたものも重なり、継ぎ目を越えたものは 2 つに分かれ、範囲より前のものは入らない。
    #[test]
    fn laps_are_piled_into_the_range_of_the_loop() {
        let own = heard(&[
            (2.0, OPEN),
            (2.5, on(50)),
            (3.0, off(50)),
            (3.5, on(51)),
            (4.5, off(51)),
            (7.5, on(60)),
            (4.0, turn(8.0)),
            (4.25, off(60)),
            (5.0, on(60)),
            (5.5, off(60)),
            (4.0, turn(8.0)),
            (6.0, SHUT),
            (6.0, DONE),
        ]);
        let notes = vec![
            (51, 0.0, 0.5),
            (60, 0.0, 0.25),
            (60, 1.0, 0.5),
            (60, 3.5, 0.5),
        ];
        assert_eq!(new(&own, None), (4.0, notes, 1));
    }

    #[test]
    fn a_key_held_a_whole_lap_is_one_note_of_the_whole_clip() {
        for (up, expected) in [
            (1.0, vec![(60, 0.0, 1.0), (60, 1.5, 2.5)]),
            (1.5, vec![(60, 0.0, 4.0)]),
            (2.0, vec![(60, 0.0, 4.0)]),
        ] {
            let own = heard(&[
                (0.0, OPEN),
                (1.5, on(60)),
                (0.0, turn(4.0)),
                (up, off(60)),
                (4.0, DONE),
            ]);
            assert_eq!(new(&own, None), (4.0, expected, 0), "{up}");
        }
    }

    /// パンチに 2 度めに入ったら、範囲ちょうどの長さ。押さえたままの鍵は、まるごと 1 つ。
    #[test]
    fn passes_of_a_punch_are_piled_too() {
        let own = heard(&[
            (1.0, OPEN),
            (2.0, on(60)),
            (4.0, Jotted::Closed { whole: true }),
            (1.0, OPEN),
            (1.0, on(60)),
            (4.0, Jotted::Closed { whole: true }),
            (4.0, DONE),
        ]);
        assert_eq!(new(&own, None), (3.0, vec![(60, 0.0, 3.0)], 0));
        assert_eq!(own.count(), 1);
    }

    #[test]
    fn an_overdub_is_folded_into_the_clip() {
        let own = heard(&[
            (
                3.0,
                Jotted::Opened {
                    lap: Some(beats(2.0)),
                },
            ),
            (3.5, on(60)),
            (4.5, off(60)),
            (5.0, on(61)),
            (
                6.0,
                Jotted::Turned {
                    closed: beats(6.0),
                    lap: Some(beats(3.0)),
                },
            ),
            (8.0, off(61)),
            (8.5, on(62)),
            (8.75, off(62)),
            (9.0, SHUT),
            (9.0, DONE),
        ]);
        let into = |length| Into::Over {
            length: beats(length),
        };
        // 61 は、長さが変わったあとも、頭から押さえ続けて、合わせて 3 拍。
        let (beats_now, found, outside) = plain(own.written(into(3.0), None));
        // 1.5 からの 1 拍は、いまの長さ (3 拍) の中に収まる。
        assert_eq!((beats_now, outside), (3.0, 0));
        assert_eq!(found, vec![(61, 0.0, 3.0), (60, 1.5, 1.0), (62, 2.5, 0.25)]);
        // 並べる前に縮めたら、後ろになったものは入らない。
        let (_, found, outside) = plain(own.written(into(2.0), None));
        assert_eq!(found, vec![(60, 0.0, 0.5), (61, 0.0, 2.0), (60, 1.5, 0.5)]);
        assert_eq!(outside, 1);
    }

    /// 始まりだけを、近い線へ。終わりに近いものは頭へ、始まる前に押したものは頭のまま。
    #[test]
    fn quantising_moves_the_start_and_the_end_of_the_clip_is_its_head() {
        let early = Jotted::Early {
            pitch: 40,
            velocity: 100,
            length: beats(0.1),
        };
        let own = heard(&[
            (0.0, OPEN),
            (0.0, early),
            (1.1, on(60)),
            (1.3, off(60)),
            (3.9, on(61)),
            (3.95, off(61)),
            (0.0, turn(4.0)),
            (4.0, DONE),
        ]);
        let notes: Vec<_> = new(&own, Some(QuantizeGrid::Sixteenth)).1;
        let starts: Vec<_> = notes.iter().map(|own| (own.0, own.1)).collect();
        assert_eq!(starts, vec![(40, 0.0), (61, 0.0), (60, 1.0)]);
        assert!((notes[2].2 - 0.2).abs() < 1e-6);
    }

    /// 押したフレームのうちに離した鍵も、長さのあるノートになる。
    #[test]
    fn the_shortest_press_is_still_a_note() {
        let own = heard(&[
            (0.0, OPEN),
            (1.0, on(60)),
            (1.0, off(60)),
            (2.0, SHUT),
            (2.0, DONE),
        ]);
        let (_, notes, _) = new(&own, None);
        assert_eq!(notes, vec![(60, 1.0, SHORTEST.to_f64())]);
    }
}
