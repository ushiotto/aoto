//! バウンスで、もとのクリップがトラックの音量・パン・センドを動かしていた線を、新しいトラックの線に書き直す ([`crate::bounces`])。
//!
//! 曲では、配置の線は、その配置が鳴っているあいだだけ、曲の線より先に効く。新しいトラックの配置は 1 つなので、配置の線と、すき間の曲の線 (なければ
//! つまみ) を、1 本の曲の線につなぐ。替わるところは飛び: 前の線を 1 tick 手前で切り、次の線を頭から始める。
//!
//! もとのトラックは、すき間で鳴りやむと休み、次の配置の音を、そのときの値から始める。書いた音は、すき間でも (無音が) 鳴り続けているので、値が
//! 飛べば、つまみと同じ時間で追う。だから、すき間のあとの配置の頭での飛びは、手前の無音の中へ早める ([`Rests::hurried`]): 音の頭が、前の値で
//! 鳴らない。クリップが回っている途中の無音では、もとも休まないので、飛びは動かさない。
//!
//! 同じにならないところが 2 つ残る。1 つは、早めた点で 4,096 点を超える線: 早めずに書くので、すき間のあとの音の頭の 5 ミリ秒が、前の値から
//! 始まる。もう 1 つは、値がつながったまま配置が替わるところで、もとは 5 ミリ秒かけて追い直し、線の傾きに少し遅れる。書いた線は、遅れずに
//! 線どおりに鳴る。
//!
//! 値の目盛りは、どれもまっすぐ (音量は dB のまま)。

use aoto_core::{
    Automated, Beats, Clip, Envelope, EnvelopePoint, MixParam, ParamValue, Placement, PointShape,
    Track, MAX_ENVELOPE_POINTS,
};

use crate::song_pace::SongPace;

/// 値が飛んでから追いつくまでより、少し長い時間 (秒の逆数)。ストリップの値の追い方は 5 ミリ秒。
const AHEAD_PER_SECOND: u64 = 160;

/// 書いた音の、ちょうど 0 が続くところ。フレームは、書いた音の頭から。
#[derive(Debug, Clone, Default)]
pub(crate) struct Rests {
    rate: u32,
    /// 鳴らした曲の進み方。
    pace: Option<SongPace>,
    /// 始まりと、終わりの次。1 ミリ秒より長いものだけ。
    spans: Vec<(u64, u64)>,
    /// 読んだフレーム数と、いま続いている 0 の数。
    read: u64,
    run: u64,
}

impl Rests {
    pub(crate) fn new(rate: u32, pace: SongPace) -> Self {
        Self {
            rate,
            pace: Some(pace),
            ..Self::default()
        }
    }

    /// 書いた音の続き (ステレオ interleaved)。
    pub(crate) fn add(&mut self, samples: &[f32]) {
        for frame in samples.as_chunks::<2>().0 {
            if frame.iter().all(|x| *x == 0.0) {
                self.run += 1;
            } else {
                self.close();
            }
            self.read += 1;
        }
    }

    /// 続いていた 0 を、ここで終わりにする。
    pub(crate) fn close(&mut self) {
        let run = std::mem::take(&mut self.run);
        if run > u64::from(self.rate / 1_000) {
            self.spans.push((self.read - run, self.read));
        }
    }

    fn ahead(&self) -> u64 {
        u64::from(self.rate) / AHEAD_PER_SECOND + 1
    }

    /// 拍 `beat` が無音の中か、その終わりなら、聞こえないまま飛びを済ませられる拍。無音が短ければ、その頭: 音のあるところへは出さない
    /// (追いきれないぶんは、音の頭に残る)。
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "負にはならない。大きすぎれば飽和して、どの無音の中でもない"
    )]
    fn earlier(&self, beat: f64) -> Option<f64> {
        let pace = self.pace.as_ref()?;
        let steady = pace.steady().map(|bpm| 60.0 / bpm * f64::from(self.rate));
        let at = match steady {
            Some(per_beat) => (beat * per_beat) as u64,
            None => pace.frame(Beats::from_f64(beat).ok()?, self.rate),
        };
        let next = self.spans.partition_point(|(start, _)| *start < at);
        let (start, end) = self.spans.get(next.checked_sub(1)?)?;
        let before = at.saturating_sub(self.ahead()).max(*start);
        let beats = |per_beat: f64| before as f64 / per_beat;
        (at <= *end).then(|| steady.map_or_else(|| pace.beats(before, self.rate), beats))
    }

    /// 曲の線 `points` の、すき間のあとの配置の頭での飛びを、手前の無音の中へ早めたもの。点の数の上限を超えるなら、早めない (もととの違いが残る)。
    pub(crate) fn hurried(
        &self,
        points: Vec<EnvelopePoint>,
        placed: &[Placement],
    ) -> Vec<EnvelopePoint> {
        let mut own: Vec<EnvelopePoint> = Vec::with_capacity(points.len());
        let mut rest = points.iter().copied().peekable();
        let mut end = Beats::default();
        for placed in placed {
            let start = placed.start.to_f64();
            let after_a_gap = placed.start > std::mem::replace(&mut end, placed.end);
            let early = self.earlier(start).filter(|_| after_a_gap);
            let (Some(early), Some(before), Some(now)) = (
                early,
                tick_before(start).and_then(|beat| at(&points, beat)),
                at(&points, start),
            ) else {
                continue;
            };
            if is_near(before.value, now.value) {
                continue;
            }
            own.extend(std::iter::from_fn(|| rest.next_if(|it| it.beat < early)));
            while rest.next_if(|it| it.beat <= start).is_some() {}
            // 手前の配置も鳴らなければ、その頭の点も、同じ無音の中にある。
            while own.pop_if(|it| it.beat >= early).is_some() {}
            let last = own.last().map(|it| it.beat);
            let until = tick_before(early).filter(|beat| last.is_some_and(|last| last < *beat));
            if let Some(beat) = until {
                stop(&mut own, &points, beat);
            }
            own.push(held(EnvelopePoint { beat: early, ..now }));
            own.push(now);
        }
        own.extend(rest);
        if own.len() <= MAX_ENVELOPE_POINTS {
            own
        } else {
            points
        }
    }
}

const fn held(own: EnvelopePoint) -> EnvelopePoint {
    EnvelopePoint {
        shape: PointShape::Hold,
        ..own
    }
}

/// 線を 1 tick 手前で切ったときの傾きのぶんは、飛びではない。
fn is_near(one: ParamValue, other: ParamValue) -> bool {
    match (one, other) {
        (ParamValue::Number(one), ParamValue::Number(other)) => (one - other).abs() < 1e-3,
        _ => one == other,
    }
}

fn tick_before(beat: f64) -> Option<f64> {
    let ticks = Beats::from_f64(beat).ok()?.ticks();
    Some(Beats::from_ticks(ticks.checked_sub(1)?).to_f64())
}

/// 線を、拍 `from` から `to` の手前まで切り出したもの。`from` に点があり、最後の点は、そのまま保つ。
fn cut(points: &[EnvelopePoint], from: Beats, to: Beats) -> Vec<EnvelopePoint> {
    let (start, end) = (from.to_f64(), to.to_f64());
    let mut own = Vec::new();
    own.extend(at(points, start));
    own.extend(points.iter().filter(|it| it.beat > start && it.beat < end));
    let last = Beats::from_ticks(to.ticks().saturating_sub(1)).to_f64();
    let rises = |it: &EnvelopePoint| matches!(it.shape, PointShape::Line(_)) && it.beat < last;
    if own.last().is_some_and(rises) {
        stop(&mut own, points, last);
    }
    if let Some(last) = own.last_mut() {
        last.shape = PointShape::Hold;
    }
    own
}

/// 線 `points` を途中まで写した `own` を、拍 `beat` で止める。最後の点からの線は、そこまでのぶんだけ曲がる。
fn stop(own: &mut Vec<EnvelopePoint>, points: &[EnvelopePoint], beat: f64) {
    let Some(last) = own.last_mut() else {
        return;
    };
    let next = points.iter().find(|it| it.beat > last.beat);
    if let Some(next) = next {
        let share = (beat - last.beat) / (next.beat - last.beat);
        (last.shape, _) = last.shape.split(share);
    }
    own.extend(at(points, beat).map(held));
}

/// 拍 `beat` での線の値。そこから先の形も、線のもの (途中なら、残りのぶんの曲がり)。
fn at(points: &[EnvelopePoint], beat: f64) -> Option<EnvelopePoint> {
    let next = points.iter().position(|it| it.beat > beat);
    let next = next.unwrap_or(points.len());
    let after = points.get(next);
    let Some(before) = next.checked_sub(1).and_then(|index| points.get(index)) else {
        // 1 つめの点より前は、その値のまま。
        return after.map(|first| EnvelopePoint {
            beat,
            shape: PointShape::Hold,
            ..*first
        });
    };
    let part = after.map(|it| (beat - before.beat) / (it.beat - before.beat));
    let (_, shape) = before.shape.split(part.unwrap_or(0.0));
    let value = match (before.shape, before.value, after.map(|it| it.value)) {
        (PointShape::Line(bend), ParamValue::Number(from), Some(ParamValue::Number(to))) => {
            let part = bend.height(to > from, part.unwrap_or(0.0));
            ParamValue::Number(between(from, to, part))
        }
        (_, value, _) => value,
    };
    Some(EnvelopePoint { beat, value, shape })
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "f32 の 2 つの値のあいだにあるので、あふれない"
)]
fn between(from: f32, to: f32, part: f64) -> f32 {
    (f64::from(from) + (f64::from(to) - f64::from(from)) * part) as f32
}

fn moved(points: Vec<EnvelopePoint>, by: f64) -> impl Iterator<Item = EnvelopePoint> {
    points.into_iter().map(move |own| EnvelopePoint {
        beat: own.beat + by,
        ..own
    })
}

/// 1 周 `period` の線を、`turns` 周ぶん書き並べたもの。1 周なら、そのまま。
pub(crate) fn written_out(
    points: &[EnvelopePoint],
    period: Beats,
    turns: u16,
) -> Vec<EnvelopePoint> {
    if turns == 1 {
        return points.to_vec();
    }
    let end = Beats::from_ticks(period.ticks().saturating_mul(u64::from(turns)));
    looped(points, period, (Beats::default(), end))
}

/// 1 周 `period` の線を、クリップの頭から数えた `from` から `to` まで鳴らしたもの。拍は、クリップの頭から。
fn looped(
    points: &[EnvelopePoint],
    period: Beats,
    (from, to): (Beats, Beats),
) -> Vec<EnvelopePoint> {
    let lap = period.ticks().max(1);
    let mut own = Vec::new();
    let mut now = from.ticks();
    while now < to.ticks() {
        let head = now - now % lap;
        let end = head.saturating_add(lap).min(to.ticks());
        let part = cut(
            points,
            Beats::from_ticks(now - head),
            Beats::from_ticks(end - head),
        );
        own.extend(moved(part, Beats::from_ticks(head).to_f64()));
        now = end;
    }
    own
}

/// クリップの線のうち、鳴るもの。終わりより後ろの点だけの線は、ないのと同じ (つまみか、曲の線のまま)。
pub(crate) fn sounding(clip: &Clip) -> impl Iterator<Item = &Envelope> {
    let lines = clip.envelopes.iter();
    lines.filter(|own| own.sounds_in(clip.length_beats))
}

/// 鳴らした配置 `placed` の線と、`now` (いまのトラック) の曲の線を、1 本ずつにつないだもの。先ごとに 1 本。
/// `now` にもうないセンドのものは、ない。
pub(crate) fn along_the_song(
    placed: &[Placement],
    now: &Track,
) -> Vec<(Automated, Vec<EnvelopePoint>)> {
    let mut targets: Vec<Automated> = Vec::new();
    let of_clips = placed.iter().flat_map(|own| sounding(&own.clip));
    for own in now.lines.iter().chain(of_clips) {
        // マクロが回すのはデバイスの値だけで、ストリップの線にはならない。
        let Ok(target) = own.target.straight() else {
            continue;
        };
        if !targets.contains(&target) {
            targets.push(target);
        }
    }
    let lines = targets.into_iter().filter_map(|target| {
        let knob = knob(now, target)?;
        Some((target, one_line(placed, now, target, knob)))
    });
    lines.collect()
}

/// `target` のつまみの値。ストリップのものでないか、もうなければ `None`。
fn knob(own: &Track, target: Automated) -> Option<f32> {
    match target {
        Automated::DeviceParam { .. } => None,
        Automated::TrackMix {
            param: MixParam::VolumeDb,
        } => Some(own.strip.volume_db),
        Automated::TrackMix {
            param: MixParam::Pan,
        } => Some(own.strip.pan),
        Automated::SendLevel { to } => {
            let send = own.sends.iter().find(|send| send.to == to);
            send.map(|send| send.level_db)
        }
    }
}

fn one_line(placed: &[Placement], now: &Track, target: Automated, knob: f32) -> Vec<EnvelopePoint> {
    let under = now.lines.iter().find(|own| own.target == target.into());
    let resting = |from: Beats| EnvelopePoint {
        beat: from.to_f64(),
        value: ParamValue::Number(knob),
        shape: PointShape::Hold,
    };
    let mut all = Vec::new();
    let mut from = Beats::default();
    for placed in placed {
        let line = sounding(&placed.clip).find(|own| own.target == target.into());
        let Some(line) = line else {
            continue;
        };
        if placed.start > from {
            match under {
                Some(under) => all.extend(cut(&under.points, from, placed.start)),
                None => all.push(resting(from)),
            }
        }
        let length = placed.end.ticks().saturating_sub(placed.start.ticks());
        let reach = placed.offset.ticks().saturating_add(length);
        let part = looped(
            &line.points,
            placed.clip.period(),
            (placed.offset, Beats::from_ticks(reach)),
        );
        all.extend(moved(part, placed.start.to_f64() - placed.offset.to_f64()));
        from = placed.end;
    }
    match under {
        Some(under) if all.is_empty() => under.points.to_vec(),
        Some(under) => {
            let start = from.to_f64();
            all.extend(at(&under.points, start));
            all.extend(under.points.iter().filter(|own| own.beat > start));
            all
        }
        None => {
            all.push(resting(from));
            all
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use aoto_core::{Bend, Bpm, Command, Session, Tempo, TempoChange, TempoMap};
    use proptest::prelude::*;

    use super::*;

    fn point(beat: f64, value: f32) -> EnvelopePoint {
        EnvelopePoint {
            beat,
            value: ParamValue::Number(value),
            shape: PointShape::LINEAR,
        }
    }

    fn steady(bpm: f64) -> SongPace {
        SongPace::off_the_song(&aoto_core::Project::at_tempo(bpm))
    }

    /// 途中でテンポが変わっても、無音のフレームは、その拍に来る。
    #[test]
    fn a_jump_comes_earlier_by_frames_over_a_change_of_tempo() {
        // 120 BPM、8 kHz で 1 拍は 4,000 フレーム。2 拍めから 60 BPM で 8,000。3〜4 拍めが無音。
        let bpm = |own| Bpm::new(own).expect("a tempo");
        let change = TempoChange {
            at: beats(2.0),
            bpm: bpm(60.0),
        };
        let map = TempoMap::new(bpm(120.0), vec![change]).expect("in order");
        let pace = SongPace::new(Tempo::changing(map), 120.0);
        let mut rests = Rests::new(8_000, pace);
        for (frames, value) in [(16_000, 0.5), (8_000, 0.0), (4_000, 0.5)] {
            rests.add(&vec![value; frames * 2]);
        }
        rests.close();
        let hold = |beat, value| held(point(beat, value));
        let line = vec![hold(0.0, 0.0), hold(4.0, -10.0)];
        let own = rests.hurried(line, &[placed(0.0, 3.0), placed(4.0, 5.0)]);
        let early = own
            .iter()
            .find(|own| own.value == ParamValue::Number(-10.0));
        // 追う時間は 51 フレーム: 60 BPM で、その 8,000 分の 1 拍。
        let early = early.expect("a jump").beat;
        assert!((early - (4.0 - 51.0 / 8_000.0)).abs() < 1e-6, "{early}");
    }

    fn beats(beats: f64) -> Beats {
        Beats::from_f64(beats).expect("beats")
    }

    /// 周は頭に点を持ち、終わりは次の周とつながらない。終わりの 1 tick 手前に点があっても。
    #[test]
    fn a_lap_never_runs_into_the_next() {
        let period = beats(2.0);
        let last = Beats::from_ticks(period.ticks() - 1).to_f64();
        for line in [
            vec![point(0.0, 0.0), point(last, -3.0), point(3.0, -9.0)],
            vec![point(0.0, 0.0), point(1.0, -3.0), point(3.0, -9.0)],
            vec![point(0.5, 0.0), point(1.0, -3.0)],
        ] {
            let lap = cut(&line, Beats::default(), period);
            let (Some(first), Some(end)) = (lap.first(), lap.last()) else {
                panic!("an empty lap")
            };
            assert_eq!(first.beat, 0.0, "{line:?}");
            assert!(matches!(end.shape, PointShape::Hold), "{line:?}");
            assert!(end.beat < 2.0, "{line:?}");
            assert_eq!(written_out(&line, period, 3).len(), lap.len() * 3);
        }
    }

    fn placed(start: f64, end: f64) -> Placement {
        let mut own = Session::demo();
        let command = Command::ArrangeAdd {
            track: 1.into(),
            scene: 1.into(),
            start: start.into(),
            length: Some(end - start),
        };
        own.dispatch(&command).expect("a placement");
        own.project().tracks[0].song[0].clone()
    }

    /// すき間のあとの配置の頭での飛びは、無音の中へ。すき間でも鳴っているとき、すき間がないとき、飛ばないときは、そのまま。
    #[test]
    fn a_jump_at_the_start_of_a_placement_comes_a_little_earlier() {
        // 1 拍が 1 秒、1,000 フレーム。1.5〜2 拍めと、5.5〜6 拍めが無音。
        let mut rests = Rests::new(1_000, steady(60.0));
        for (frames, value) in [(1_500, 0.5), (500, 0.0), (3_500, 0.5), (500, 0.0)] {
            rests.add(&vec![value; frames * 2]);
        }
        rests.close();
        let hold = |beat, value| held(point(beat, value));
        let song = [
            placed(0.0, 1.0),
            placed(2.0, 3.0),
            placed(3.0, 4.0),
            placed(5.0, 5.2),
        ];
        let line = vec![
            point(0.0, 0.0),
            hold(1.0, -10.0),
            point(2.0, -20.0),
            hold(3.0, 5.0),
            hold(5.0, 0.0),
        ];
        let own = rests.hurried(line.clone(), &song);
        let beats: Vec<f64> = own.iter().map(|own| (own.beat * 1_000.0).round()).collect();
        assert_eq!(
            beats,
            [0.0, 1_000.0, 1_993.0, 1_993.0, 2_000.0, 3_000.0, 5_000.0]
        );
        let value = |beat| at(&own, beat).map(|own| own.value);
        assert_eq!(value(1.994), Some(ParamValue::Number(-20.0)));
        assert_eq!(value(1.99), Some(ParamValue::Number(-10.0)));
        let still = [placed(0.0, 2.0), placed(2.0, 3.0)];
        assert_eq!(rests.hurried(line, &still).len(), 5);
        let slope = vec![point(0.0, 0.0), point(4.0, -20.0)];
        assert_eq!(rests.hurried(slope.clone(), &song), slope);
    }

    /// 追う時間より短い無音なら、その頭まで。1 つの無音に飛びが 2 つあれば、あとの値へ、1 度で移る。飛びの前の形は変わらない。
    #[test]
    fn a_short_silence_takes_what_fits_and_two_jumps_become_one() {
        let value = |line: &[EnvelopePoint], beat| match at(line, beat).map(|own| own.value) {
            Some(ParamValue::Number(value)) => value,
            _ => panic!("a number"),
        };
        let hold = |beat, value| held(point(beat, value));
        // 無音は 1.997〜2 拍めだけ。
        let mut rests = Rests::new(1_000, steady(60.0));
        for (frames, value) in [(1_997, 0.5), (3, 0.0), (500, 0.5)] {
            rests.add(&vec![value; frames * 2]);
        }
        let song = [placed(0.0, 1.9), placed(2.0, 3.0)];
        let line = [
            hold(0.0, 4.0),
            point(1.0, 0.0),
            hold(1.999_9, -10.0),
            hold(2.0, 5.0),
        ];
        let own = rests.hurried(line.to_vec(), &song);
        for beat in [0.5, 1.0, 1.5, 1.996] {
            let gap = (value(&own, beat) - value(&line, beat)).abs();
            assert!(gap < 1e-3, "{beat}: {gap}");
        }
        assert_eq!((value(&own, 1.998), value(&own, 2.0)), (5.0, 5.0));

        // 1.2 拍めの飛び (前の配置の終わり) と 2 拍めの飛びは、同じ無音の中。
        let mut rests = Rests::new(1_000, steady(60.0));
        for (frames, value) in [(1_100, 0.5), (900, 0.0), (500, 0.5)] {
            rests.add(&vec![value; frames * 2]);
        }
        let song = [placed(0.0, 1.2), placed(2.0, 3.0)];
        let line = [
            hold(0.0, 4.0),
            hold(1.2, 0.0),
            point(2.0, 5.0),
            hold(2.5, 9.0),
        ];
        let own = rests.hurried(line.to_vec(), &song);
        let values = [1.0, 1.5, 1.995, 2.0, 2.25].map(|beat| value(&own, beat));
        assert_eq!(values, [4.0, 0.0, 5.0, 5.0, 7.0]);
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(5_000))]

        /// 曲がった線も、切り出したところは、どの拍でも元のまま。切るたびに、値を `f32` に丸めるぶんだけ違いうる。
        #[test]
        fn a_piece_of_a_curve_is_the_same_curve(
            own in prop::collection::vec((1u32..40, -60.0..6.0f32, -1.0..=1.0f64, any::<bool>()), 1..6),
            (from, long) in (0u32..160, 1u32..120),
            places in prop::collection::vec(0.0..1.0f64, 1..20),
        ) {
            let mut beat = 0.0;
            let line: Vec<EnvelopePoint> = own.iter().map(|(gap, value, bend, hold)| {
                let bend = Bend::new(*bend).expect("a bend");
                let shape = if *hold { PointShape::Hold } else { PointShape::Line(bend) };
                let own = EnvelopePoint { beat, value: ParamValue::Number(*value), shape };
                beat += f64::from(*gap) / 16.0;
                own
            }).collect();
            let (from, to) = (f64::from(from) / 16.0, f64::from(from + long) / 16.0);
            let piece = cut(&line, beats(from), beats(to));
            for place in places {
                let beat = from + (to - from) * place * 0.999_999;
                let number = |line: &[EnvelopePoint]| {
                    let own = at(line, beat).and_then(|own| own.value.number());
                    f64::from(own.expect("a number"))
                };
                let (own, there) = (number(&piece), slow(&line, beat));
                prop_assert!((own - there).abs() <= 60.0 * 4.0 / 16_777_216.0, "{beat}: {own} is not {there}\n{piece:?}\n{line:?}");
            }
        }
    }

    /// 鳴らない短い配置のすぐあとにも配置があれば、2 つの飛びは同じ無音に入る。点は、拍の順のまま。
    #[test]
    fn a_silent_placement_right_before_another_leaves_the_points_in_order() {
        let hold = |beat, value| held(point(beat, value));
        // 960 BPM では、いちばん短い配置 (1/16 拍) は、値が追いつく時間 (0.1 拍) より短い。1 拍が 1,000 フレーム。
        let mut rests = Rests::new(16_000, steady(960.0));
        for (frames, value) in [(500, 0.5), (570, 0.0), (500, 0.5)] {
            rests.add(&vec![value; frames * 2]);
        }
        let song = [placed(0.0, 0.5), placed(1.0, 1.0625), placed(1.07, 2.0)];
        let line = [hold(0.0, 4.0), hold(1.0, 0.0), hold(1.07, 5.0)];
        let own = rests.hurried(line.to_vec(), &song);
        assert!(
            own.windows(2).all(|pair| pair[0].beat < pair[1].beat),
            "{own:?}"
        );
        let value = |beat| at(&own, beat).map(|own| own.value);
        assert_eq!(value(0.4), Some(ParamValue::Number(4.0)));
        assert_eq!(value(1.07), Some(ParamValue::Number(5.0)));
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(5_000))]

        /// 近い配置がいくつ、1 本の曲がった線の途中から始まっても、音のあるところの値は元のまま。早めるのは、無音の中だけ。
        #[test]
        fn jumps_close_together_on_one_curve_keep_what_is_heard(
            own in prop::collection::vec((1u64..400, -60.0..6.0f32, -1.0..=1.0f64, any::<bool>()), 1..8),
            placements in prop::collection::vec(
                (0u64..150, 60u64..200, any::<bool>(), prop::option::of((-60.0..6.0f32, -1.0..=1.0f64))),
                1..8,
            ),
        ) {
            // 960 BPM で、1 フレームが 960 分の 1 拍。値が追いつく時間は 97 フレームで、いちばん短い配置は 60 フレーム。
            let ticks = |frame: u64| frame * (aoto_core::TICKS_PER_BEAT / 960);
            let beat = |tick: u64| Beats::from_ticks(tick).to_f64();
            let bent = |bend: f64| PointShape::Line(Bend::new(bend).expect("a bend"));
            let mut line = BTreeMap::new();
            let mut frame = 0;
            for (gap, value, bend, hold) in own {
                line.insert(ticks(frame), (value, if hold { PointShape::Hold } else { bent(bend) }));
                frame += gap;
            }
            // 鳴らない配置もある。飛びは、配置の頭にある ([`one_line`] が書く線のように)。
            let mut rests = Rests::new(15_360, steady(960.0));
            let one = placed(0.0, 1.0);
            let (mut now, mut song, mut heard) = (0, Vec::new(), Vec::new());
            for (gap, long, sounds, jump) in placements {
                let (start, end) = (now + gap, now + gap + long);
                let (from, to) = (Beats::from_ticks(ticks(start)), Beats::from_ticks(ticks(end)));
                song.push(Placement { start: from, end: to, ..one.clone() });
                if let Some((value, bend)) = jump {
                    if let Some(before) = ticks(start).checked_sub(1) {
                        line.entry(before).or_insert((-value, PointShape::Hold));
                    }
                    line.insert(ticks(start), (value, bent(bend)));
                }
                for frame in now..end {
                    let sounds = sounds && frame >= start;
                    rests.add(&[if sounds { 0.5 } else { 0.0 }; 2]);
                    heard.extend(sounds.then_some(frame));
                }
                now = end;
            }
            rests.close();
            let line = line.into_iter().map(|(tick, (value, shape))| EnvelopePoint { shape, ..point(beat(tick), value) });
            let line: Vec<EnvelopePoint> = line.collect();
            let hurried = rests.hurried(line.clone(), &song);
            prop_assert!(hurried.windows(2).all(|pair| pair[0].beat < pair[1].beat), "{hurried:?}\n{line:?}");
            for frame in heard {
                let there = slow(&line, beat(ticks(frame)));
                let own = slow(&hurried, beat(ticks(frame)));
                prop_assert!((own - there).abs() <= 60.0 * 8.0 / 16_777_216.0, "{frame}: {own} is not {there}\n{hurried:?}\n{line:?}");
            }
        }
    }

    /// 線の定義そのもの。
    fn slow(line: &[EnvelopePoint], beat: f64) -> f64 {
        let number = |own: &EnvelopePoint| f64::from(own.value.number().expect("a number"));
        let Some(from) = line.iter().rposition(|own| own.beat <= beat) else {
            return number(&line[0]);
        };
        let (own, next) = (&line[from], line.get(from + 1));
        let (PointShape::Line(bend), Some(next)) = (own.shape, next) else {
            return number(own);
        };
        let (a, b) = (number(own), number(next));
        let part = (beat - own.beat) / (next.beat - own.beat);
        a + (b - a) * aoto_cases::bent(bend.get(), b > a, part)
    }

    /// 途中から始まる配置は、線も途中から。
    #[test]
    fn a_line_can_begin_and_end_on_the_way() {
        let line = [point(0.0, 0.0), point(2.0, -20.0)];
        let own = looped(&line, beats(2.0), (beats(1.0), beats(3.0)));
        let shown: Vec<(f64, f32)> = own
            .iter()
            .map(|own| match own.value {
                ParamValue::Number(value) => ((own.beat * 100.0).round() / 100.0, value.round()),
                _ => panic!("a number"),
            })
            .collect();
        assert_eq!(
            shown,
            [(1.0, -10.0), (2.0, -20.0), (2.0, 0.0), (3.0, -10.0)]
        );
        assert!(own.windows(2).all(|pair| pair[0].beat < pair[1].beat));
    }
}
