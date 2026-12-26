//! ワープを入れたオーディオクリップの音: 音を短い切れ端に分け、もとの高さのまま、テンポに合う場所に置き直す。
//!
//! # 切れ端
//!
//! 切れ端は、ファイルを、高さ (transpose) だけで決まる速さで読む。テンポとのずれは、別の場所から読み直して (つなぎ) 直す。つなぎは 2 種類:
//!
//! - **打音の頭とループの折り返し** ([`Anchor`])。拍の上の決まった場所。頭は、[`ONSET_SECONDS`] で前の音から移り、頭のフレームがちょうどその拍に
//!   来る。そこから先の音は、もとのファイルのまま: 打音は、伸びも、ぼけも、2 度鳴りもしない。
//! - **そのあいだ**。[`GRAIN_SECONDS`] ごとに見て、ずれが [`DRIFT_SECONDS`] を超えたか、次の頭を先に鳴らしてしまいそうなときだけ、
//!   波の形の似た場所 ([`super::guide`]) へ、[`JOIN_SECONDS`] で移る。
//!
//! 鳴っている切れ端は、いつも 2 つまで。大きさは、似ている度合いから求めた倍率でそろえる。
//!
//! # どこから鳴らしても
//!
//! 切れ端の並びは、頭と折り返しのたびに、まったく新しく始まる: そのあとの音は、前に何が鳴っていたかによらない。だから、途中から
//! 鳴らす (頭出し、途中への起動) ときは、いちばん近い頭か折り返しから、音を書かずにたどる。たどるのは、つなぎ [`REPLAYED`] 回ぶんまで:
//! それより長く頭のない音 (伸びる和音など) では、手前で狙いどおりの場所から始める。そのときの音は、頭から鳴らしたものと、
//! 次の頭か折り返しまで、読む場所が最大で [`SEARCH_SECONDS`] + [`DRIFT_SECONDS`] ずつ違うことがある (大きさは同じ)。その先は、まったく同じ。
//!
//! # 時計
//!
//! 拍は「テンポが変わってからのフレーム数 × 1 フレームの拍」で求め、足し込まない。だから、ブロックの切り方でも、同じ中身の計画への
//! 取り替えでも、出力は変わらない。テンポが変わったら、そこから数え直し、次の頭の時刻を求め直すだけ ([`Stretcher::retempo`])。
//!
//! # 数の理由
//!
//! 長さは、試作で、太鼓・正弦波・和音・雑音を 0.5〜2 倍に伸び縮みさせて選んだ (表は `docs/architecture.md`)。

use aoto_core::SampleRate;

use super::guide::{Aim, Guide, Match};
use super::kernel::{Kernel, Kernels};
use super::map::Map;
use super::sampler::{step_of, Cycle, Envelope, Patch, Seam, EDGE_SECONDS, ONE};
use crate::chain::Frame;

/// つなぐかどうかを見る間隔 (秒)。
const GRAIN_SECONDS: f64 = 0.03;
/// 似た場所へ移る時間 (秒)。ループの折り返しで重ねる時間の上限にもなる。
const JOIN_SECONDS: f64 = 0.015;
/// 打音の頭へ移る時間 (秒)。
const ONSET_SECONDS: f64 = 0.001;
/// 似た場所を探す範囲 (秒。前後それぞれ)。
const SEARCH_SECONDS: f64 = 0.025;
/// これよりずれたら、つなぐ (秒)。
const DRIFT_SECONDS: f64 = 0.005;
/// つなぐ先は、前の頭からこれだけ離す (秒): 頭をもう 1 度鳴らさない。
const AWAY_SECONDS: f64 = 0.003;
/// 途中から鳴らすときに、たどり直すつなぎの数の上限。1 つのブロックで全部するので、全トラックが同時に頭出しをしても締め切りに
/// 間に合う数にする。たどれるのは 150 ms まで: 120 BPM の 16 分音符の間隔が入る。
const REPLAYED: i64 = 4;

/// このエンジンのレートでの、長さ (フレーム)。
#[derive(Debug, Clone, Copy)]
struct Lengths {
    grain: i64,
    join: i64,
    onset: i64,
    search: i64,
    drift: i64,
    away: i64,
    edge: i64,
}

fn round(value: f64) -> i64 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "`as` は、大きすぎる数を端に寄せる"
    )]
    let whole = value.round() as i64;
    whole
}

impl Lengths {
    fn at(rate: SampleRate) -> Self {
        let frames = |seconds: f64| round(seconds * f64::from(rate.hz())).max(1);
        Self {
            grain: frames(GRAIN_SECONDS),
            join: frames(JOIN_SECONDS),
            onset: frames(ONSET_SECONDS),
            search: frames(SEARCH_SECONDS),
            drift: frames(DRIFT_SECONDS),
            away: frames(AWAY_SECONDS),
            edge: frames(EDGE_SECONDS),
        }
    }
}

/// 拍の時計。`now` は、テンポが変わってからのフレーム数。
#[derive(Debug, Clone, Copy)]
struct Clock {
    base: f64,
    pace: f64,
    now: i64,
}

impl Clock {
    fn beat(&self, frame: i64) -> f64 {
        self.base + frame as f64 * self.pace
    }

    /// `beat` にいちばん近いフレーム。
    fn frame(&self, beat: f64) -> i64 {
        round((beat - self.base) / self.pace)
    }
}

/// くり返す区間: 頭の拍と、1 周の拍数。
#[derive(Debug, Clone, Copy)]
struct Round {
    cycle: Cycle,
    from: f64,
    around: f64,
}

/// 次の、決まった場所のつなぎ: フレーム `at` に、位置 `to` が来る。
#[derive(Debug, Clone, Copy)]
struct Anchor {
    at: i64,
    to: i64,
    over: i64,
    /// 折り返しなら、その先の周。
    lap: Option<f64>,
}

/// 移っていく途中の、前の切れ端。
#[derive(Debug, Clone, Copy)]
struct Leaving {
    at: i64,
    done: i64,
    over: i64,
    like: f64,
}

/// 切れ端で鳴らす発音。
#[derive(Debug, Clone)]
pub(super) struct Stretcher {
    patch: Patch,
    map: Map,
    kernel: &'static Kernel,
    rate: SampleRate,
    lengths: Lengths,
    /// 1 フレームに読む量 (位置の単位)。
    step: i64,
    clock: Clock,
    /// 鳴り始めた拍と、鳴り始めてからのフレーム数。
    began: f64,
    gone: i64,
    round: Option<Round>,
    /// 何周めか (折り返す前は 0)。整数。
    lap: f64,
    /// いま読んでいる位置。
    at: i64,
    leaving: Option<Leaving>,
    /// 前の頭 (か、鳴り始めか、折り返し) の位置。
    behind: i64,
    next: Option<Anchor>,
    /// 次に、つなぐかどうかを見るまでのフレーム数。
    check: i64,
    /// くり返さない音の、終わりのフレーム。
    end: i64,
    rise: f64,
    fall: f64,
    /// 重ねずに折り返したあと、開ききるまでのフレーム数。
    shut: i64,
    envelope: Envelope,
    /// 消えていくところ。もう、つながない。
    coasting: bool,
}

impl Stretcher {
    /// 鳴り始めてから `age` フレームめのところから鳴らす。`edge` でなければ、選んだフェードのほかに、ひとりでには立ち上げない。
    pub(super) fn at(
        patch: &Patch,
        map: &Map,
        kernels: &'static Kernels,
        (rate, pace): (SampleRate, f64),
        (age, edge): (u64, bool),
    ) -> Option<Self> {
        let age = i64::try_from(age).unwrap_or(i64::MAX);
        let beat = |at: u64| map.beat_at(patch.frame_of(at.cast_signed()));
        let began = beat(patch.skip);
        let round = patch.cycle.map(|cycle| Round {
            cycle,
            from: beat(cycle.start),
            around: beat(cycle.end) - beat(cycle.start),
        });
        let clock = Clock {
            base: began,
            pace,
            now: 0,
        };
        let end = match round {
            Some(_) => i64::MAX,
            None => clock.frame(beat(patch.length)).max(1),
        };
        let whole = end as f64;
        let head = if edge { patch.head } else { 0.0 };
        let mut voice = Self {
            lengths: Lengths::at(rate),
            step: step_of(patch.speed).cast_signed(),
            kernel: kernels.at(patch.speed)?,
            rise: head.min(whole / 4.0).max(patch.fade_in.min(whole)),
            fall: patch.tail.min(whole / 4.0).max(patch.fade_out.min(whole)),
            envelope: Envelope::at(patch, 0),
            patch: patch.clone(),
            map: map.clone(),
            rate,
            clock,
            began,
            gone: age,
            round,
            lap: 0.0,
            at: patch.skip.cast_signed(),
            leaving: None,
            behind: patch.skip.cast_signed(),
            next: None,
            check: 0,
            end,
            shut: 0,
            coasting: false,
        };
        voice.arrive(age);
        Some(voice)
    }

    /// フレーム `age` の状態にする: その前の、いちばん近い頭か折り返しから、音を書かずにたどる。
    fn arrive(&mut self, age: i64) {
        if age >= self.end {
            self.clock.now = age;
            return;
        }
        let mut origin = 0;
        if let Some(Round {
            cycle,
            from,
            around,
        }) = self.round
        {
            // 丸めで 1 フレーム手前になる周は、まだ折り返していない。
            let laps = ((self.clock.beat(age) - from) / around + 1e-9).floor();
            for lap in [laps, laps - 1.0] {
                let at = self.clock.frame(from + around * lap);
                if lap >= 1.0 && at <= age {
                    (self.lap, origin) = (lap, at);
                    self.behind = cycle.start.cast_signed();
                    self.shut = self.dip();
                    break;
                }
            }
        }
        let (at, ideal) = (age, self.ideal(age));
        let onsets = self.patch.sample().onsets();
        let heard = onsets.partition_point(|onset| self.patch.place(*onset) <= ideal);
        // 頭のフレームは、いちばん近いフレームに丸めるので、ちょうど着くところの頭は、まだ先のことがある。
        for onset in onsets.iter().take(heard).rev().take(2) {
            let place = self.patch.place(*onset);
            let frame = self.clock.frame(self.beat_of(place));
            if place > self.behind && frame <= at && frame >= origin + self.lengths.onset {
                self.behind = place;
                self.shut = 0;
                origin = frame;
                break;
            }
        }
        self.at = self.behind;
        self.clock.now = origin;
        self.check = self.lengths.grain;
        let checks = (age - origin) / self.lengths.grain;
        if checks > REPLAYED {
            self.clock.now += (checks - REPLAYED) * self.lengths.grain;
            self.at = self.ideal(self.clock.now);
            self.shut = 0;
        }
        self.look_ahead((origin + self.lengths.onset).max(self.clock.now));
        let mut left = age - self.clock.now;
        while left > 0 {
            let run = self.settle().min(left);
            self.advance(run);
            left -= run;
        }
    }

    /// 重ねずに折り返すループの、片側の長さ (フレーム)。
    fn dip(&self) -> i64 {
        let dips = |round: &Round| round.cycle.seam == Seam::Dip;
        self.round.filter(dips).map_or(0, |_| self.lengths.edge)
    }

    /// いまの周で、位置 `at` が来る拍。
    fn beat_of(&self, at: i64) -> f64 {
        let around = self.round.map_or(0.0, |round| round.around);
        self.map.beat_at(self.patch.frame_of(at)) + around * self.lap
    }

    /// いまの周で、フレーム `frame` に来るはずの位置。
    fn ideal(&self, frame: i64) -> i64 {
        let around = self.round.map_or(0.0, |round| round.around);
        let beat = self.clock.beat(frame) - around * self.lap;
        round((self.map.frame_at(beat) - self.patch.frame_of(0)) * ONE as f64)
    }

    /// フレーム `after` 以降の、次の頭か折り返しを求める。
    fn look_ahead(&mut self, after: i64) {
        let limit = match self.round {
            Some(round) => round.cycle.end.cast_signed(),
            None => self.patch.length.cast_signed(),
        };
        // 1 フレームの余裕は、フレームへの丸めのぶん。確かめるのは、すぐ下。
        let from = (self.ideal(after) - self.step.max(ONE.cast_signed())).max(self.behind);
        let onsets = self.patch.sample().onsets();
        let first = onsets.partition_point(|onset| self.patch.place(*onset) <= from);
        let mut ahead = onsets.iter().skip(first).take(4).map(|onset| {
            let to = self.patch.place(*onset);
            (self.clock.frame(self.beat_of(to)), to)
        });
        let onset = ahead.find(|(at, to)| *at >= after && *to < limit);
        self.next = if let Some((at, to)) = onset {
            Some(Anchor {
                at,
                to,
                over: self.lengths.onset,
                lap: None,
            })
        } else {
            self.round.map(
                |Round {
                     cycle,
                     from,
                     around,
                 }| {
                    // ごく短い周では、間に合わない折り返しを飛ばす。
                    let late = (self.clock.beat(after) - from) / around - 1e-9;
                    let lap = (self.lap + 1.0).max(late.ceil());
                    let over = match cycle.seam {
                        Seam::Cross(fade) => {
                            (fade.cast_signed() / self.step).clamp(1, self.lengths.join)
                        }
                        Seam::Exact => 0,
                        Seam::Dip => self.lengths.edge,
                    };
                    Anchor {
                        at: self.clock.frame(from + around * lap).max(after),
                        to: cycle.start.cast_signed(),
                        over,
                        lap: Some(lap),
                    }
                },
            )
        };
    }

    /// いまのフレームでするべきつなぎをして、次に何かするまでのフレーム数を返す。
    fn settle(&mut self) -> i64 {
        loop {
            let now = self.clock.now;
            let left = (self.end - now).max(1);
            if let Some(leaving) = &self.leaving {
                return (leaving.over - leaving.done).min(left);
            }
            if self.coasting {
                return left;
            }
            if let Some(anchor) = self.next.filter(|anchor| anchor.at - anchor.over <= now) {
                self.join(anchor);
                continue;
            }
            if self.check <= 0 {
                self.check = self.lengths.grain;
                self.mend();
                continue;
            }
            let begin = self.next.map_or(i64::MAX, |next| next.at - next.over - now);
            return begin.min(self.check).min(left);
        }
    }

    /// 決まった場所のつなぎ。
    fn join(&mut self, anchor: Anchor) {
        let now = self.clock.now;
        let left = anchor.at - now;
        // テンポが変わって遅れたら、進んだぶんだけ先から。
        let over = if anchor.over == 0 || left > 0 {
            left.max(0)
        } else {
            self.lengths.onset
        };
        let to = anchor.to - self.step * left;
        self.shut = 0;
        if let Some(lap) = anchor.lap {
            self.lap = lap;
            let dip = self.dip();
            self.shut = if dip > 0 { over + dip } else { 0 };
        }
        if over > 0 && (to != self.at || self.shut > 0) {
            self.leaving = Some(Leaving {
                at: self.at,
                done: 0,
                over,
                like: 1.0,
            });
        }
        self.at = to;
        self.behind = anchor.to;
        self.check = left.max(0) + self.lengths.grain;
        self.look_ahead(anchor.at.max(now + over) + self.lengths.onset);
    }

    /// ずれていれば、似た場所へ移る。
    fn mend(&mut self) {
        let Lengths {
            grain,
            join,
            onset,
            search,
            drift,
            away,
            ..
        } = self.lengths;
        let now = self.clock.now;
        // 先に鳴らしてはいけない位置と、それが来るフレーム。
        let (barrier, begin, due) = match self.next {
            Some(Anchor {
                at, to, over, lap, ..
            }) => {
                let ends = self.round.filter(|_| lap.is_some());
                let to = ends.map_or(to, |round| round.cycle.end.cast_signed());
                (to, at - over, at)
            }
            None => (self.patch.length.cast_signed(), self.end, self.end),
        };
        if now + join > begin {
            return;
        }
        let ahead = self.step * (grain + join + onset).min(due - now);
        let ideal = self.ideal(now);
        let early = self.at + ahead > barrier + ONE.cast_signed();
        if !early && (self.at - ideal).abs() <= drift * self.step {
            return;
        }
        let around = (ideal - search * self.step, ideal + search * self.step);
        // 高く読むほど、次の頭までに読む音は長い: 間に合うように、探す範囲より手前まで戻ることがある。
        let high = around.1.min(barrier - ahead);
        let low = around.0.min(high - search * self.step);
        let low = low.max(self.behind + away * self.step);
        let range = if low <= high { (low, high) } else { around };
        let aim = Aim {
            from: self.at,
            to: ideal.clamp(range.0, range.1),
            range,
            over: join * self.step,
        };
        let guide = Guide::new(self.patch.sample(), self.patch.origin());
        let Match { at, like } = guide.nearest(&aim, self.patch.speed, self.rate);
        self.leaving = Some(Leaving {
            at: self.at,
            done: 0,
            over: join,
            like,
        });
        self.at = at;
    }

    /// 音を書かずに `frames` フレーム進む ([`Self::settle`] が返した数まで)。
    fn advance(&mut self, frames: i64) {
        self.clock.now += frames;
        self.check -= frames;
        self.shut = (self.shut - frames).max(0);
        self.at += self.step * frames;
        if let Some(leaving) = &mut self.leaving {
            leaving.at += self.step * frames;
            leaving.done += frames;
            if leaving.done >= leaving.over {
                self.leaving = None;
            }
        }
    }

    /// 1 フレームに進む拍が `pace` に変わった。鳴っている切れ端は、そのまま続く。
    pub(super) fn retempo(&mut self, pace: f64) {
        let now = self.clock.now;
        let beat = self.clock.beat(now);
        self.clock = Clock {
            base: beat,
            pace,
            now: 0,
        };
        if self.round.is_none() {
            let left = (self.end - now) as f64;
            self.end = self
                .clock
                .frame(self.beat_of(self.patch.length.cast_signed()));
            let still = self.end as f64;
            // 消え始めていれば、いまの大きさから、新しい終わりへ。
            self.fall = if left < self.fall {
                self.fall * still / left
            } else {
                self.fall.min(still)
            };
        }
        let busy = self.leaving.map_or(0, |it| it.over - it.done);
        self.look_ahead(busy + 1);
    }

    /// 鳴り始めてからの拍数。
    pub(super) fn elapsed(&self) -> f64 {
        self.clock.beat(self.clock.now) - self.began
    }

    /// いま読んでいるところの、`patch` での位置。
    pub(super) const fn position_in(&self, patch: &Patch) -> i64 {
        self.at + ((self.patch.origin() - patch.origin()) << 32)
    }

    pub(super) fn done(&self) -> bool {
        self.clock.now >= self.end || self.envelope.is_done()
    }

    /// あと何フレーム鳴るか (くり返していれば、いちばん大きい数)。
    pub(super) fn frames_left(&self) -> u32 {
        let left = self.end.saturating_sub(self.clock.now).max(0);
        let left = u32::try_from(left).unwrap_or(u32::MAX);
        self.envelope.frames_left().map_or(left, |it| it.min(left))
    }

    /// 自分のほかに読んでいる、前の切れ端の数 (0 か 1)。
    pub(super) const fn joining(&self) -> u64 {
        if self.leaving.is_some() {
            1
        } else {
            0
        }
    }

    /// これから消えていく。いまの切れ端のまま、もう、つながない。
    pub(super) const fn coast(&mut self) {
        self.coasting = true;
    }

    /// 止める: リリースの長さで消える。
    pub(super) fn stop(&mut self) {
        self.coast();
        self.envelope.release(self.patch.release);
    }

    /// 次の `out.len()` フレームを `out` に足す。鳴り終わったら、そこでやめる。足したフレーム数を返す。
    pub(super) fn render(&mut self, out: &mut [Frame]) -> usize {
        let whole = out.len();
        let mut rest = out;
        while !rest.is_empty() && !self.done() {
            let run = usize::try_from(self.settle()).unwrap_or(1);
            let run = run.min(rest.len());
            let (part, later) = std::mem::take(&mut rest)
                .split_at_mut_checked(run)
                .unwrap_or_default();
            let sounded = self.write(part);
            self.advance(sounded.cast_signed() as i64);
            rest = later;
            if sounded < run {
                return whole - rest.len() - (run - sounded);
            }
        }
        whole - rest.len()
    }

    /// `out` の長さのあいだ、つなぎは始まりも終わりもしない。
    fn write(&mut self, out: &mut [Frame]) -> usize {
        let frames = out.len().cast_signed() as i64;
        let (now, mut at) = (self.clock.now, self.at);
        let calm = |at: i64| self.patch.is_calm(self.kernel, at, at + self.step * frames);
        let (here, there) = (calm(at), self.leaving.is_some_and(|it| calm(it.at)));
        let read = |at: i64, calm: bool| {
            if calm {
                self.patch.read(self.kernel, at)
            } else {
                self.patch.read_inside(self.kernel, at)
            }
        };
        let amp = self.patch.gain;
        let shaped = (self.gone as f64) < self.rise
            || ((self.end - now - frames) as f64) < self.fall
            || self.shut > 0
            || self.envelope.is_moving();
        if self.leaving.is_none() && !shaped {
            for [left, right] in out {
                let [l, r] = read(at, here);
                *left += l * amp;
                *right += r * amp;
                at += self.step;
            }
            self.gone += frames;
            return usize::try_from(frames).unwrap_or(0);
        }
        let mut envelope = self.envelope;
        let edge = self.lengths.edge;
        let mut count = 0;
        for [left, right] in out.iter_mut() {
            if envelope.is_done() {
                break;
            }
            let part = |far: f64, over: f64| if far < over { far / over } else { 1.0 };
            let frame = now + count;
            let gain = amp
                * envelope.tick(&self.patch)
                * part((self.gone + count) as f64, self.rise)
                * part((self.end - frame) as f64, self.fall);
            let shut = (self.shut - count).max(0);
            let open = 1.0 - shut.min(edge) as f64 / edge as f64;
            let [mut l, mut r] = read(at + self.step * count, here).map(|it| it * open);
            if let Some(leaving) = &self.leaving {
                let come = (leaving.done + count + 1) as f64 / (leaving.over + 1) as f64;
                let go = 1.0 - come;
                let [a, b] = read(leaving.at + self.step * count, there);
                // 似ていない音どうしは、混ぜると小さくなる。そのぶんを戻す。
                let power = come * come + go * go + 2.0 * come * go * leaving.like;
                let scale = 1.0 / power.sqrt();
                l = (l * come + a * go) * scale;
                r = (r * come + b * go) * scale;
            }
            *left += l * gain;
            *right += r * gain;
            count += 1;
        }
        self.envelope = envelope;
        self.gone += count;
        usize::try_from(count).unwrap_or(0)
    }
}
