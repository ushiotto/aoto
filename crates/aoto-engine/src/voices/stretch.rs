//! ワープを入れたオーディオクリップの音: 音を短い切れ端に分け、もとの高さのまま、テンポに合う場所に置き直す。
//!
//! # 切れ端
//!
//! 切れ端 ([`Grain`]) は、ファイルを、高さ (transpose) だけで決まる速さで読む。テンポとのずれは、別の場所から読み直して (つなぎ) 直す。
//! つなぎは 2 種類:
//!
//! - **打音の頭とループの折り返し** ([`Anchor`])。拍の上の決まった場所。頭は、[`ONSET_SECONDS`] で前の音から移り、頭のフレームがちょうどその拍に
//!   来る。そこから先の音は、もとのファイルのまま: 打音は、伸びも、ぼけもしない。
//! - **そのあいだ** ([`Stretcher::mend`])。[`GRAIN_SECONDS`] ごとに見て、ずれが [`DRIFT_SECONDS`] を超えたか、読める音がなくなるときだけ、
//!   波の形の似た場所 ([`super::guide`]) へ移る。
//!
//! # 読んでよい範囲
//!
//! 切れ端は、読んでよい範囲 ([`Reach`]) を、生まれたときから持つ。作るのは [`Stretcher::reach`] だけ。範囲は、区間とループの中で、
//! 前の頭より後ろから、**次の頭の手前まで**。補間のタップも、消えていく切れ端も、範囲の外は無音として読む ([`Patch::read_between`])。だから、
//! 次の打音が拍より先に鳴ることも、前の打音がもう 1 度鳴ることも、ループの外の音が漏れることもない。
//!
//! 範囲の終わりで音が途切れないように、いつまで読めるかを先に数えて、なくなる前に次へつなぐ。高く読むほど、範囲は早く尽きるので、
//! つなぎも短く、多くなる ([`Stretcher::join_frames`])。つなげないほど狭ければ、消して、次の頭を待つ。
//!
//! # 予定の拍
//!
//! 頭へ移り始めても、頭が来るまで、その拍 ([`Anchor::beat`]) を持ち続ける。途中でテンポが変わったら、新しい時刻にちょうど着くように、頭の
//! 手前で待つか、残りの 1 ms ほどを速く読む。時刻がずっと先になったら、もとの音へ戻り、移り直す ([`Stretcher::retempo`])。
//!
//! # どこから鳴らしても
//!
//! 切れ端の並びは、頭と折り返しのたびに、まったく新しく始まる ([`Stretcher::land`]): そのあとの音は、前に何が鳴っていたかによらない。だから、途中から
//! 鳴らす (頭出し、途中への起動) ときは、いちばん近い頭か折り返しから、音を書かずにたどる。たどるのは、つなぎ [`REPLAYED`] 回ぶんまで:
//! それより長く頭のない音 (伸びる和音など) では、狙いどおりの場所から始める。そのときの音は、頭から鳴らしたものと、
//! 次の頭か折り返しまで、読む場所が最大で [`SEARCH_SECONDS`] + [`DRIFT_SECONDS`] ずつ違うことがある (大きさは同じ)。その先は、まったく同じ。
//!
//! # 時計
//!
//! 拍は「テンポが変わってからのフレーム数 × 1 フレームの拍」で求め、足し込まない。だから、ブロックの切り方でも、同じ中身の計画への
//! 取り替えでも、出力は変わらない。テンポが変わったら、そこから数え直す。
//!
//! # 数の理由
//!
//! 長さは、試作で、太鼓・正弦波・和音・雑音を 0.5〜2 倍に伸び縮みさせて選んだ (表は `docs/architecture.md`)。

use aoto_core::SampleRate;

use super::envelope::Envelope;
use super::guide::{Aim, Guide, Match, Then};
use super::kernel::{Kernel, Kernels};
use super::map::{Map, SAME};
use super::regions::Join;
use super::sampler::{step_of, Cycle, Patch, Seam, EDGE_SECONDS, ONE};
use crate::chain::Frame;

/// つなぐかどうかを見る間隔 (秒)。
const GRAIN_SECONDS: f64 = 0.06;
/// 似た場所へ移る時間 (秒)。ループの折り返しで重ねる時間の上限にもなる。
const JOIN_SECONDS: f64 = 0.04;
/// 似た場所を選ぶときに、比べる長さの上限 (秒)。移る長さより短いのは、仕事の量を増やさないため。
const COMPARED_SECONDS: f64 = 0.015;
/// 打音の頭へ移る時間 (秒)。
const ONSET_SECONDS: f64 = 0.001;
/// 似た場所を探す範囲 (秒。前後それぞれ)。
const SEARCH_SECONDS: f64 = 0.025;
/// これよりずれたら、つなぐ (秒)。
const DRIFT_SECONDS: f64 = 0.005;
/// つなぐ先は、前の頭からこれだけ離す (秒。ファイルの中で): 頭をもう 1 度鳴らさない。
const AWAY_SECONDS: f64 = 0.003;
/// 折り返しに重ねる 2 つの音が、これより逆さまでも、これまでとみなす: 大きさを直すのは 6 dB まで。
const UNLIKE: f64 = -0.5;
/// 途中から鳴らすときに、たどり直すつなぎの数の上限。1 つのブロックで全部するので、全トラックが同時に頭出しをしても締め切りに
/// 間に合う数にする。たどれるのは 150 ms まで: 120 BPM の 16 分音符の間隔が入る。
const REPLAYED: i64 = 4;

/// ループの折り返しに重ねる長さを決める値。画面が同じ長さを描くためのもの ([`Stretcher::lap_anchor`] と同じ式で使う)。
#[derive(Debug, Clone, PartialEq)]
pub struct WarpJoin {
    /// 重ねる時間の上限と、これより短ければ重ねない時間 (秒)。
    pub longest: f64,
    pub shortest: f64,
    /// 打音の頭から離す長さ (秒)。
    pub away: f64,
    /// 音の速さとテンポの違い (割合) が、どこでもこれより小さければ、伸び縮みさせない。
    pub same: f64,
    /// 隣りあうマーカーのあいだを、もとの速さで読んだときのずれが、これに満たなければ、そこは伸び縮みさせない (出力のフレーム)。
    pub miss: f64,
    /// 補間の表ごとの、読んでよいいちばん速い速さと、片側に読むフレーム数 (遅いものから)。
    pub reaches: Vec<(f64, usize)>,
}

impl WarpJoin {
    #[must_use]
    pub fn new() -> Self {
        Self {
            longest: JOIN_SECONDS,
            shortest: ONSET_SECONDS,
            away: AWAY_SECONDS,
            same: SAME,
            miss: super::section::MISS,
            reaches: Kernels::shared().reaches().collect(),
        }
    }
}

impl Default for WarpJoin {
    fn default() -> Self {
        Self::new()
    }
}

/// このエンジンのレートでの、長さ (フレーム)。
#[derive(Debug, Clone, Copy)]
struct Lengths {
    grain: i64,
    join: i64,
    compared: i64,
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
            compared: frames(COMPARED_SECONDS),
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

/// 切れ端が読んでよい、区間の頭から数えたフレーム (`low` から `high` の手前まで)。
#[derive(Debug, Clone, Copy)]
struct Reach {
    low: i64,
    high: i64,
}

/// 切れ端: 読んでいる位置と、読んでよい範囲。
#[derive(Debug, Clone, Copy)]
struct Grain {
    at: i64,
    reach: Reach,
}

impl Grain {
    /// 1 フレームに `step` 進むと、あと何フレーム読めるか。
    fn left(&self, step: i64) -> i64 {
        let rest = (self.reach.high << 32) - self.at;
        ((rest + step - 1) / step).max(0)
    }

    /// これから `far` 進むあいだ、補間のタップ (片側 `half`) が、範囲からはみ出さないか。
    const fn is_calm(&self, half: i64, far: i64) -> bool {
        (self.at >> 32) - half >= self.reach.low && ((self.at + far) >> 32) + half < self.reach.high
    }
}

/// 次の、決まった場所のつなぎ: フレーム `at` (拍 `beat` にいちばん近い) に、区間の `to` フレームめが来る。
#[derive(Debug, Clone, Copy)]
struct Anchor {
    beat: f64,
    at: i64,
    to: i64,
    over: i64,
    turn: Turn,
}

/// 決まった場所の種類。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Turn {
    Onset,
    /// ループの折り返し。`lap` は、その先の周。`dip` なら、重ねずに、前後で音量を 0 まで動かす。
    Lap {
        lap: f64,
        dip: bool,
    },
}

/// 頭へ移っていく途中の切れ端。重みは `from` から、`over` フレームかけて 1 へ (`back` なら 0 へ) 動く。
#[derive(Debug, Clone, Copy)]
struct Arrival {
    grain: Grain,
    /// 1 フレームに読む量。いつもは高さで決まる速さ。予定の拍が早まったときだけ、着くように速くなる。
    step: i64,
    /// 予定の拍が遅くなったので、読み進めずに待つフレーム数。
    wait: i64,
    from: f64,
    done: i64,
    over: i64,
    back: bool,
    /// 重ねずに折り返すので、着くまで無音。
    mute: bool,
    /// ループの折り返しに重ねる音が、いまの音とどれだけ似ているか。打音へのつなぎ (1 ms) では、大きさを直さない。
    like: Option<f64>,
}

impl Arrival {
    /// 1 フレームに、いま進む量。
    const fn pace(&self) -> i64 {
        if self.wait > 0 {
            0
        } else {
            self.step
        }
    }

    const fn left(&self) -> i64 {
        self.over - self.done
    }

    /// `ahead` フレーム先の重み。
    fn weight(&self, ahead: i64) -> f64 {
        let part = (self.done + ahead + 1) as f64 / (self.over + 1) as f64;
        if self.back {
            self.from * (1.0 - part)
        } else {
            self.from + (1.0 - self.from) * part
        }
    }
}

impl Arrival {
    /// 読む速さは変えずに、あと `left` フレームで移り終わる。
    fn hasten(&mut self, left: i64) {
        if self.done > 0 {
            self.from = self.weight(-1);
        }
        (self.done, self.over) = (0, left);
    }

    /// 着くのをやめて、`frames` フレームでもとの音へ戻る。頭 (`to` フレームめ) から先は、もう読まない。
    fn give_up(&mut self, to: i64, frames: i64) {
        self.grain.reach.high = self.grain.reach.high.min(to);
        if self.back {
            return;
        }
        let remains = self.left();
        if self.done > 0 {
            self.from = self.weight(-1);
        }
        (self.done, self.over, self.back) = (0, frames, true);
        // 頭まで近すぎれば、手前で待つ。
        self.wait = (frames - remains).max(0);
    }

    /// 着く時刻が変わった。重みは、いまの大きさから続く。
    fn retime(&mut self, next: Anchor, step: i64) {
        let remains = self.left();
        let far = next.at >= next.over + remains;
        if self.back && far {
            return;
        }
        if self.done > 0 {
            self.from = self.weight(-1);
        }
        (self.done, self.back) = (0, far);
        if far {
            // 移り直す時間がある: もとの音へ戻る。頭には着かないうちに消える。
            self.over = remains;
            return;
        }
        self.over = next.at;
        // 遅くなったぶんは、頭の手前で待つ。早くなったら、速く読む。どちらも、頭のフレームは、ちょうど拍の上に来る。
        // もう頭を読むところだったなら、1 歩戻る: 頭そのものの上で待つと、先に、長く鳴ってしまう。
        if next.at > 0 {
            self.grain.at = self.grain.at.min((next.to << 32) - step);
        }
        let rest = ((next.to << 32) - self.grain.at).max(0);
        let run = ((rest + step - 1) / step).min(next.at).max(1);
        self.step = rest / run;
        self.wait = next.at - run;
    }
}

/// 移っていく途中の、前の切れ端。
#[derive(Debug, Clone, Copy)]
struct Leaving {
    grain: Grain,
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
    /// いま読んでいる切れ端。
    grain: Grain,
    leaving: Option<Leaving>,
    /// 次の頭へ移っていく切れ端。`next` は、それが着くまで残る。
    arrival: Option<Arrival>,
    next: Option<Anchor>,
    /// 前の頭 (か、鳴り始めか、折り返し) のフレーム。
    behind: i64,
    /// 読める音が尽きるので消していく、(済んだフレーム数, 長さ)。消え終わったら、次の頭まで無音。
    fading: Option<(i64, i64)>,
    /// 次に、つなぐかどうかを見るまでのフレーム数。
    check: i64,
    /// くり返さない音の、終わりのフレーム。
    end: i64,
    rise: f64,
    fall: f64,
    /// 無音から開ききるまでのフレーム数。
    shut: i64,
    envelope: Envelope,
    /// 消えていくところ。もう、つながない。
    coasting: bool,
    /// 折り返しに重ねる音との、あいだの場所へ、もう移ったか ([`Self::aim`])。
    aimed: bool,
    /// 似た場所を探した回数。
    searched: i64,
}

impl Stretcher {
    /// 鳴り始めてから `age` フレームめのところから鳴らす。`edge` でなければ、選んだフェードのほかに、ひとりでには立ち上げない。
    /// `replays` でなければ、手前のつなぎをたどらず、写しの言うところから始める。
    pub(super) fn at(
        patch: &Patch,
        map: &Map,
        kernels: &'static Kernels,
        (rate, pace): (SampleRate, f64),
        (age, spare, edge): (u64, f64, bool),
        replays: bool,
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
            base: began + spare,
            pace,
            now: 0,
        };
        let end = match round {
            Some(_) => i64::MAX,
            None => clock.frame(beat(patch.length)).max(1),
        };
        let whole = end as f64;
        let head = if edge { patch.head } else { 0.0 };
        let start = patch.skip.cast_signed();
        let mut voice = Self {
            lengths: Lengths::at(rate),
            step: step_of(patch.speed).cast_signed(),
            kernel: kernels.at(patch.speed)?,
            rise: head.min(whole / 4.0).max(patch.fade_in.min(whole)),
            fall: patch.tail.min(whole / 4.0).max(patch.fade_out.min(whole)),
            envelope: Envelope::at(&patch.contour, 0),
            patch: patch.clone(),
            map: map.clone(),
            rate,
            clock,
            began,
            gone: age,
            round,
            lap: 0.0,
            grain: Grain {
                at: start,
                reach: Reach { low: 0, high: 0 },
            },
            leaving: None,
            arrival: None,
            next: None,
            behind: start >> 32,
            fading: None,
            check: 0,
            end,
            shut: 0,
            coasting: false,
            aimed: false,
            searched: 0,
        };
        voice.grain.reach = voice.reach(voice.behind, 0);
        voice.look_ahead();
        voice.arrive(age, replays);
        Some(voice)
    }

    #[cfg(test)]
    pub(super) const fn searched(&self) -> i64 {
        self.searched
    }

    /// フレーム `age` の状態にする: その前の、いちばん近い頭か折り返しから、音を書かずにたどる。
    fn arrive(&mut self, age: i64, replays: bool) {
        if age >= self.end {
            self.clock.now = age;
            return;
        }
        let mut origin = 0;
        let mut last = None;
        if let Some(Round { from, around, .. }) = self.round {
            let laps = ((self.clock.beat(age) - from) / around).floor();
            // 時刻はいちばん近いフレームに丸めるので、拍ではまだでも、もう折り返していることがある。
            for lap in [laps + 1.0, laps, laps - 1.0] {
                let anchor = self.lap_anchor(lap);
                if let Some(anchor) = anchor.filter(|it| lap >= 1.0 && it.at <= age) {
                    (self.lap, origin, last) = (lap, anchor.at, Some(anchor));
                    self.behind = anchor.to;
                    break;
                }
            }
        }
        let ideal = self.ideal(age);
        let onsets = self.patch.sound().onsets();
        let heard = onsets.partition_point(|onset| self.patch.place(*onset) <= ideal);
        for index in (heard.saturating_sub(2)..=heard + 1).rev() {
            let to = onsets
                .get(index)
                .map(|onset| self.patch.place(*onset) >> 32);
            let to = to.filter(|to| (self.behind + 1..self.limit()).contains(to));
            let anchor = to.map(|to| self.onset_anchor(to));
            if let Some(anchor) = anchor.filter(|it| it.at <= age && it.at >= origin) {
                (origin, last) = (anchor.at, Some(anchor));
                break;
            }
        }
        if let Some(anchor) = last {
            self.clock.now = origin;
            self.land(anchor);
        }
        // 頭のすぐ後ろまでは、似た場所を探さずに着くので、いつもたどる: 頭は、ちょうどそのフレームで鳴る。
        let near = if replays {
            (REPLAYED + 1) * self.lengths.grain - 1
        } else {
            self.lengths.onset
        };
        if age - origin <= near {
            let mut left = age - origin;
            while left > 0 && self.searched <= REPLAYED {
                let run = self.settle().min(left);
                self.advance(run);
                left -= run;
            }
            if left == 0 {
                return;
            }
        }
        // 遠すぎる: 狙いどおりの場所から。
        self.clock.now = age;
        (self.leaving, self.arrival, self.fading) = (None, None, None);
        (self.shut, self.check) = (0, 0);
        self.look_ahead();
        if self.join_frames() < self.lengths.onset {
            let gone = age.saturating_sub(origin).saturating_mul(self.step);
            self.grain.at = (self.behind << 32).saturating_add(gone);
        } else {
            let (low, high) = self.landing(self.ideal(age), 1);
            self.grain.at = self.ideal(age).clamp(low, high);
        }
    }

    /// いまの周で鳴らす終わりのフレーム。
    fn limit(&self) -> i64 {
        let end = self.round.map_or(self.patch.length, |it| it.cycle.end);
        (end >> 32).cast_signed()
    }

    /// `from` フレームめを頭とする切れ端が、読んでよい範囲。`low` より手前は読まない。
    fn reach(&self, from: i64, low: i64) -> Reach {
        let onsets = self.patch.sound().onsets();
        let next = onsets.partition_point(|onset| self.patch.place(*onset) >> 32 <= from);
        let next = onsets.get(next).map(|onset| self.patch.place(*onset) >> 32);
        Reach {
            low,
            high: next.unwrap_or(i64::MAX).min(self.limit()),
        }
    }

    /// いまの周で、区間の `to` フレームめの頭が来るところ。
    fn onset_anchor(&self, to: i64) -> Anchor {
        let around = self.round.map_or(0.0, |round| round.around);
        let beat = self.map.beat_at(self.patch.frame_of(to << 32)) + around * self.lap;
        Anchor {
            beat,
            at: self.clock.frame(beat),
            to,
            over: self.lengths.onset,
            turn: Turn::Onset,
        }
    }

    /// `lap` 周めに入るところ。
    fn lap_anchor(&self, lap: f64) -> Option<Anchor> {
        let Round {
            cycle,
            from,
            around,
        } = self.round?;
        let to = (cycle.start >> 32).cast_signed();
        let crossed = match cycle.seam {
            Seam::Cross(_) => {
                let clear = ((to - self.overlap_from(&cycle)) << 32) / self.step;
                clear.min(self.lengths.join).min(self.last_room() / 3)
            }
            Seam::Exact | Seam::Dip => 0,
        };
        // 重ねる音が 1 ms もなければ (短いフェード、頭のすぐ前の打音、高い移調)、重ねずに折り返す。
        let dip = cycle.seam != Seam::Exact && crossed < self.lengths.onset;
        let over = if dip { self.lengths.edge } else { crossed };
        let beat = from + around * lap;
        Some(Anchor {
            beat,
            at: self.clock.frame(beat),
            to,
            over,
            turn: Turn::Lap { lap, dip },
        })
    }

    /// 折り返しのつなぎ方。くり返さなければ `None`。
    pub(super) fn lap_join(&self) -> Option<Join> {
        let Anchor { over, turn, .. } = self.lap_anchor(1.0)?;
        Some(match turn {
            Turn::Lap { dip: true, .. } => Join::Dip,
            _ if over > 0 => Join::Cross(over.unsigned_abs()),
            _ => Join::Exact,
        })
    }

    /// `before` フレームめより手前の、いちばん近い打音。
    fn onset_before(&self, before: i64) -> Option<i64> {
        let onsets = self.patch.sound().onsets();
        let next = onsets.partition_point(|onset| self.patch.place(*onset) >> 32 < before);
        let last = onsets.get(next.checked_sub(1)?)?;
        Some(self.patch.place(*last) >> 32).filter(|last| *last >= 0)
    }

    /// 折り返しに重ねる、ループの頭より手前の音の、いちばん手前。そこに打音があれば、その後ろから: 毎周、もう 1 度鳴らさない。
    fn overlap_from(&self, cycle: &Cycle) -> i64 {
        let start = (cycle.start >> 32).cast_signed();
        let Seam::Cross(fade) = cycle.seam else {
            return start;
        };
        let from = start - (fade >> 32).cast_signed();
        let hit = self.onset_before(start);
        let clear = hit.map_or(from, |hit| hit + self.lengths.away + self.kernel_half());
        clear.clamp(from, start)
    }

    /// ループの終わりの、最後の打音のあとに、つなぎ直しに使える音が、何フレームぶんあるか。前の周によらない。
    fn last_room(&self) -> i64 {
        let start = self.round.map_or(0, |it| it.cycle.start >> 32);
        let hit = self.onset_before(self.limit()).unwrap_or(0);
        let from = hit.max(start.cast_signed()) + self.lengths.away + self.kernel_half();
        ((self.limit() - from) << 32) / self.step
    }

    /// いまの周で、フレーム `frame` に来るはずの位置。
    fn ideal(&self, frame: i64) -> i64 {
        let around = self.round.map_or(0.0, |round| round.around);
        let beat = self.clock.beat(frame) - around * self.lap;
        round((self.map.frame_at(beat) - self.patch.frame_of(0)) * ONE as f64)
    }

    /// 次の頭か折り返しを求める。どちらも、いまのフレームより後。
    fn look_ahead(&mut self) {
        let now = self.clock.now;
        let onsets = self.patch.sound().onsets();
        // いまのフレームに丸まる頭にも、移る: 飛ばすと、そこから先を読めなくなる。
        let from = self.ideal(now).max(self.behind << 32);
        let first = onsets.partition_point(|onset| self.patch.place(*onset) <= from);
        let near = first.saturating_sub(1)..first + 3;
        let ahead = near.filter_map(|index| onsets.get(index));
        let mut ahead = ahead.map(|onset| self.patch.place(*onset) >> 32);
        let onset = ahead.find_map(|to| {
            let anchor = (to > self.behind).then(|| self.onset_anchor(to))?;
            (anchor.at >= now).then_some(anchor)
        });
        let onset = onset.filter(|it| it.to < self.limit());
        self.next = onset.or_else(|| {
            let round = self.round?;
            // ごく短い周では、間に合わない折り返しを飛ばす。
            let late = (self.clock.beat(now) - round.from) / round.around;
            let anchor = self.lap_anchor((self.lap + 1.0).max(late.floor()))?;
            if anchor.at > now {
                return Some(anchor);
            }
            self.lap_anchor((self.lap + 1.0).max(late.floor() + 1.0))
        });
    }

    /// 頭に着いた。ここから先は、前に何が鳴っていたかによらない。
    fn land(&mut self, anchor: Anchor) {
        self.shut = 0;
        if let Turn::Lap { lap, dip } = anchor.turn {
            self.lap = lap;
            self.shut = if dip { self.lengths.edge } else { 0 };
        }
        self.behind = anchor.to;
        // 重ねて折り返す途中でテンポが変わっていれば、重ねてきたところから続ける。
        let eased = self.arrival.filter(|_| self.is_eased(&anchor));
        self.grain = Grain {
            at: eased.map_or(anchor.to << 32, |it| it.grain.at),
            reach: self.reach(anchor.to, self.floor(anchor.turn)),
        };
        (self.leaving, self.arrival, self.fading) = (None, None, None);
        self.aimed = false;
        self.look_ahead();
        self.check = self.next_check();
    }

    /// 頭へ移っていく切れ端が、頭より手前で読んでよいところ: ループのつなぎに重ねる音か、いまの周の、前の頭より後ろ。
    fn floor(&self, turn: Turn) -> i64 {
        let cycle = self.round.map(|round| round.cycle);
        let start = cycle.map_or(0, |cycle| (cycle.start >> 32).cast_signed());
        match turn {
            Turn::Lap { .. } => cycle.map_or(start, |cycle| self.overlap_from(&cycle)),
            Turn::Onset if self.lap > 0.0 => start,
            Turn::Onset => 0,
        }
    }

    /// 前の頭と次の頭のあいだに、つなぎ直しに使える音が、何フレームぶんあるか。
    fn room(&self) -> i64 {
        ((self.grain.reach.high << 32) - self.lowest()) / self.step
    }

    /// つなぐ先の、いちばん手前。
    fn lowest(&self) -> i64 {
        (self.behind + self.lengths.away + self.kernel_half()) << 32
    }

    const fn kernel_half(&self) -> i64 {
        self.kernel.half().cast_signed() as i64
    }

    /// 似た場所へ移る長さ。読める音が短ければ、その 1/3 まで: つなぎ終わったあとに、次のつなぎのぶんが必ず残る。
    fn join_frames(&self) -> i64 {
        self.lengths.join.min(self.room() / 3)
    }

    /// 重ねて折り返す前に、重ねる音とのあいだの場所へ移り始めるフレームと、移り終わるフレーム。
    fn aiming(&self) -> Option<(i64, i64)> {
        let next = self
            .next
            .filter(|_| !self.aimed && self.arrival.is_none())?;
        let crossed = matches!(next.turn, Turn::Lap { dip: false, .. }) && next.over > 0;
        let begin = next.at - next.over;
        let join = self.lengths.join.min(self.last_room() / 3);
        crossed.then_some((begin - join, begin))
    }

    /// 次に決まった場所 (頭か、その前の [`Self::aiming`]。なければ終わり) へ移り始めるフレームと、着くフレーム。
    fn due(&self) -> (i64, i64) {
        let next = self.next.map(|next| (next.at - next.over, next.at));
        let next = self.aiming().or(next);
        next.unwrap_or((self.end, self.end))
    }

    /// つなぐかどうかを、次に見るまでのフレーム数。
    fn next_check(&self) -> i64 {
        let left = self.grain.left(self.step);
        let busy = self.leaving.map_or(1, |it| (it.over - it.done).max(1));
        let (_, due) = self.due();
        if left >= due - self.clock.now {
            return self.lengths.grain.max(busy);
        }
        let join = self.join_frames();
        let tail = if join < self.lengths.onset {
            self.lengths.onset
        } else {
            join
        };
        self.lengths.grain.min(left - tail).max(busy)
    }

    /// 狙う位置 `ideal` のまわりで、移ってよい範囲。移ったあと `over` フレームと、次につなぐまでのぶんは、必ず読める。
    fn landing(&self, ideal: i64, over: i64) -> (i64, i64) {
        let Lengths {
            grain,
            join,
            onset,
            search,
            ..
        } = self.lengths;
        let (_, due) = self.due();
        let rest = due.saturating_sub(self.clock.now);
        let run = (grain + join + onset).min(rest).min(self.room() * 2 / 3);
        let lowest = self.lowest();
        let highest = (self.grain.reach.high << 32) - self.step * run.max(over);
        let highest = highest.max(lowest);
        let far = search * self.step;
        // 狙いが、読めるところより手前でも、似た場所を選べるだけの幅は残す。
        let high = (ideal.max(lowest) + far).min(highest);
        let low = (ideal - far).min(high - far).max(lowest);
        (low, high)
    }

    /// いまのフレームでするべきことをして、次に何かするまでのフレーム数を返す。同じフレームで何度呼んでも、同じ状態になる。
    fn settle(&mut self) -> i64 {
        loop {
            let landed = self.next.filter(|next| match &self.arrival {
                Some(arrival) => arrival.left() <= 0 && !arrival.back,
                None => next.at - next.over <= self.clock.now,
            });
            match (landed, &self.arrival) {
                (Some(anchor), Some(_)) => self.land(anchor),
                (Some(anchor), None) => self.set_out(anchor),
                (None, Some(arrival)) if arrival.left() <= 0 => self.arrival = None,
                (None, _) => break,
            }
        }
        let now = self.clock.now;
        if !self.coasting && self.leaving.is_none() {
            if self.aiming().is_some_and(|(begin, _)| begin <= now) {
                self.aim();
            }
            if self.check <= 0 && self.leaving.is_none() {
                self.mend();
            }
        }
        let left = self.grain.left(self.step);
        if self.coasting && left <= self.lengths.onset {
            self.fade_away();
        }
        let mut run = (self.end - now).max(1);
        match (&self.arrival, self.next) {
            (Some(Arrival { wait: 0, .. }), _) | (None, None) => {}
            (Some(arrival), _) => run = run.min(arrival.wait),
            (None, Some(next)) => run = run.min(next.at - next.over - now),
        }
        if let Some((begin, _)) = self.aiming().filter(|(begin, _)| *begin > now) {
            run = run.min(begin - now);
        }
        if let Some(arrival) = &self.arrival {
            run = run.min(arrival.left());
        }
        if let Some((done, over)) = self.fading.filter(|(done, over)| done < over) {
            run = run.min(over - done);
        }
        if let Some(leaving) = &self.leaving {
            run = run.min(leaving.over - leaving.done);
        }
        if self.coasting {
            run.min((left - self.lengths.onset).max(1))
        } else {
            run.min(self.check.max(1))
        }
    }

    /// 次の頭へ移り始める。
    fn set_out(&mut self, anchor: Anchor) {
        let left = (anchor.at - self.clock.now).max(0);
        let floor = self.floor(anchor.turn);
        let low = match anchor.turn {
            Turn::Onset => floor.max(self.behind + 1),
            Turn::Lap { .. } => floor,
        };
        let at = (anchor.to << 32) - self.step * left;
        let mute = matches!(anchor.turn, Turn::Lap { dip: true, .. });
        let crossed = matches!(anchor.turn, Turn::Lap { dip: false, .. }) && left > 0;
        let like = crossed.then(|| {
            let over = left.min(self.lengths.compared) * self.step;
            let guide = Guide::new(self.patch.sound().whole(), self.patch.origin());
            let like = guide.likeness(self.grain.at, at, over, self.patch.speed);
            like.max(UNLIKE)
        });
        self.arrival = Some(Arrival {
            grain: Grain {
                at,
                reach: self.reach(anchor.to, low),
            },
            step: self.step,
            wait: 0,
            from: 0.0,
            done: 0,
            over: left,
            back: false,
            mute,
            like,
        });
    }

    /// 折り返しに重ねる音との、あいだの場所へ移る。
    ///
    /// 折り返した先は、いつも同じ位置 (どこから鳴らしても、同じ音になるように) なので、いまの音と位相が逆のことがある。そのまま重ねると
    /// 打ち消し合うので、前もって、どちらにも似たところへ移っておく。
    fn aim(&mut self) {
        let now = self.clock.now;
        let Some(next) = self.next else {
            return;
        };
        let over = (next.at - next.over - now).min(self.lengths.join);
        self.aimed = true;
        self.check = self.check.max(1);
        if over < self.lengths.onset || self.fading.is_some() || self.room() < next.at - now {
            return;
        }
        let then = Then {
            from: (next.to << 32) - self.step * next.over,
            ahead: self.step * over,
        };
        self.splice(over, next.at - now, Some(then));
    }

    /// いまの切れ端から、狙った位置のまわりの似た場所へ、`over` フレームで移る。そこから `run` フレームは、必ず読める。
    fn splice(&mut self, over: i64, run: i64, then: Option<Then>) {
        let ideal = self.ideal(self.clock.now);
        let range = self.landing(ideal, run);
        let aim = Aim {
            from: self.grain.at,
            to: ideal.clamp(range.0, range.1),
            range,
            over: over.min(self.lengths.compared) * self.step,
            then,
        };
        let guide = Guide::new(self.patch.sound().whole(), self.patch.origin());
        let Match { at, like } = guide.nearest(&aim, self.patch.speed, self.rate);
        self.searched += 1;
        self.leaving = Some(Leaving {
            grain: self.grain,
            done: 0,
            over,
            like,
        });
        self.grain = Grain {
            at: at.clamp(range.0, range.1),
            reach: self.reach(self.behind, self.behind + self.lengths.away),
        };
        self.check = self.next_check();
    }

    /// 読める音が尽きるなら、尽きるまでに消す。
    fn fade_away(&mut self) {
        if self.fading.is_none() {
            let left = self.grain.left(self.step);
            self.fading = Some((0, left.min(self.lengths.onset)));
        }
    }

    /// ずれているか、読める音が尽きるなら、似た場所へ移る。
    fn mend(&mut self) {
        let Lengths {
            grain,
            onset,
            drift,
            ..
        } = self.lengths;
        let now = self.clock.now;
        let left = self.grain.left(self.step);
        let (begin, due) = self.due();
        let join = self.join_frames();
        let ideal = self.ideal(now);
        if self.fading.is_some() {
            // 消えたあとで、テンポが遅くなって、また間ができた。頭から戻っている途中なら、戻ってから。
            self.check = self.arrival.map_or(grain, |it| it.left().max(1));
            if join >= onset && self.arrival.is_none() && begin - now > 2 * onset {
                let (low, high) = self.landing(ideal, onset);
                self.grain.at = ideal.clamp(low, high);
                (self.fading, self.shut) = (None, self.lengths.edge);
                self.check = self.next_check();
            }
            return;
        }
        let lasts = left >= due - now;
        // 頭へ移っている途中は、つながない。もとの音へ戻っている途中なら、間があるので、つなぐ。
        if join < onset || self.arrival.is_some_and(|it| !it.back) {
            if !lasts && left <= onset {
                self.fade_away();
            }
            self.check = self.next_check();
            return;
        }
        let late = !lasts && left <= join;
        let over = join.min(left).min(begin - now);
        // 重ねる音に合わせてあれば、ずれは、折り返すまで直さない。
        if !late
            && (self.aimed || over < onset || (self.grain.at - ideal).abs() <= drift * self.step)
        {
            self.check = self.next_check();
            return;
        }
        let over = over.max(1);
        self.splice(over, over, None);
    }

    /// 音を書かずに `frames` フレーム進む ([`Self::settle`] が返した数まで)。
    fn advance(&mut self, frames: i64) {
        self.clock.now += frames;
        self.check -= frames;
        self.shut = (self.shut - frames).max(0);
        self.grain.at += self.step * frames;
        if let Some(leaving) = &mut self.leaving {
            leaving.grain.at += self.step * frames;
            leaving.done += frames;
            if leaving.done >= leaving.over {
                self.leaving = None;
            }
        }
        if let Some(arrival) = &mut self.arrival {
            arrival.grain.at += arrival.pace() * frames;
            arrival.done += frames;
            arrival.wait = (arrival.wait - frames).max(0);
        }
        if let Some((done, over)) = &mut self.fading {
            *done = (*done + frames).min(*over);
        }
    }

    /// 1 フレームに進む拍が `pace` に変わった。鳴っている切れ端は、そのまま続く。
    pub(super) fn retempo(&mut self, pace: f64) {
        let now = self.clock.now;
        if now >= self.end {
            // もう終わっている。遅いテンポでは終わりが 1 フレーム先に丸まることがあるが、生き返らせない。
            return;
        }
        let beat = self.clock.beat(now);
        self.clock = Clock {
            base: beat,
            pace,
            now: 0,
        };
        if self.round.is_none() {
            let left = (self.end - now) as f64;
            let last = self.patch.frame_of(self.patch.length.cast_signed());
            self.end = self.clock.frame(self.map.beat_at(last));
            let still = self.end as f64;
            // 消え始めていれば、いまの大きさから、新しい終わりへ。
            self.fall = if left < self.fall {
                self.fall * still / left
            } else {
                self.fall.min(still)
            };
        }
        if let Some(mut next) = self.next {
            next.at = self.clock.frame(next.beat).max(0);
            let eased = self.is_eased(&next);
            if let Some(arrival) = self.arrival.as_mut().filter(|_| eased) {
                // 重ねている 2 つの音の位相をずらさない: 早めに着いて、ずれは、あとのつなぎで直す。
                next.at = next.at.min(arrival.left());
                arrival.hasten(next.at);
                (self.next, self.check) = (Some(next), 0);
                return;
            }
            self.next = Some(next);
        }
        self.aimed = false;
        if let (Some(arrival), Some(next)) = (&mut self.arrival, self.next) {
            arrival.retime(next, self.step);
        }
        self.check = 0;
    }

    /// 立ち上がりと、終わりの消える部分の長さ (出力のフレーム)。くり返すあいだは、終わりに着かない。
    pub(super) fn slopes(&self) -> [f64; 2] {
        [
            self.rise,
            if self.round.is_some() { 0.0 } else { self.fall },
        ]
    }

    /// いま読んでいるところはそのままで、時計だけを `beats` 拍進める。
    pub(super) fn move_clock(&mut self, beats: f64) {
        self.clock.base += beats;
        self.retempo(self.clock.pace);
    }

    /// 鳴り始めてからの拍数。
    pub(super) fn elapsed(&self) -> f64 {
        self.clock.beat(self.clock.now) - self.began
    }

    /// いま読んでいるところの、`patch` での位置。
    pub(super) const fn position_in(&self, patch: &Patch) -> i64 {
        self.grain.at + ((self.patch.origin() - patch.origin()) << 32)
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

    /// 自分のほかに読んでいる切れ端の数 (2 まで。いつもは 1 まで: 2 つになるのは、つないでいる途中でテンポが速くなったときだけ)。
    pub(super) fn joining(&self) -> u64 {
        u64::from(self.leaving.is_some()) + u64::from(self.arrival.is_some())
    }

    /// フレーム `to` に打音があるか。
    fn is_hit(&self, to: i64) -> bool {
        let onsets = self.patch.sound().onsets();
        let found = onsets.binary_search_by_key(&to, |onset| self.patch.place(*onset) >> 32);
        found.is_ok()
    }

    /// 重ねて折り返すところで、そこに打音がないか。あれば、時刻を守る。
    fn is_eased(&self, anchor: &Anchor) -> bool {
        matches!(anchor.turn, Turn::Lap { dip: false, .. })
            && anchor.over > 0
            && !self.is_hit(anchor.to)
    }

    /// 次の打音が鳴るまでのフレーム数 (いま鳴るなら 0)。
    pub(super) fn until_hit(&self) -> i64 {
        if self.grain.at == self.behind << 32 && self.is_hit(self.behind) {
            return 0;
        }
        let next = self.next.filter(|next| self.is_hit(next.to));
        next.map_or(i64::MAX, |next| next.at - self.clock.now)
    }

    /// これから消えていく。いまの切れ端のまま、もう、つながない。まだ鳴っていない打音は、移り始めていても、鳴らさない:
    /// そこから先の打音は、替わる音のもの (止めたのなら、誰のものでもない)。
    pub(super) fn coast(&mut self) {
        self.coasting = true;
        if let (Some(arrival), Some(next)) = (&mut self.arrival, self.next) {
            arrival.give_up(next.to, self.lengths.onset);
        }
        self.next = None;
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

    /// `grain` の、位置 `at` の音。`calm` なら、範囲を確かめなくてよい。
    #[inline]
    fn read(&self, grain: &Grain, at: i64, calm: bool) -> Frame {
        if calm {
            return self
                .patch
                .read(&self.patch.sound().whole(), self.kernel, at);
        }
        let Reach { low, high } = grain.reach;
        self.patch.read_between(self.kernel, at, (low, high))
    }

    /// `out` の長さのあいだ、つなぎは始まりも終わりもしない。
    fn write(&mut self, out: &mut [Frame]) -> usize {
        let frames = out.len().cast_signed() as i64;
        let (now, step) = (self.clock.now, self.step);
        let half = self.kernel_half();
        let here = self.grain.is_calm(half, step * frames);
        let amp = self.patch.gain;
        let shaped = (self.gone as f64) < self.rise
            || ((self.end - now - frames) as f64) < self.fall
            || self.shut > 0
            || self.fading.is_some()
            || self.arrival.is_some()
            || self.envelope.is_moving();
        if self.leaving.is_none() && !shaped {
            let mut at = self.grain.at;
            for [left, right] in out {
                let [l, r] = self.read(&self.grain, at, here);
                *left += l * amp;
                *right += r * amp;
                at += step;
            }
            self.gone += frames;
            return usize::try_from(frames).unwrap_or(0);
        }
        let there = self
            .leaving
            .is_some_and(|it| it.grain.is_calm(half, step * frames));
        let ahead = self
            .arrival
            .is_some_and(|it| it.grain.is_calm(half, it.pace() * frames));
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
                * envelope.tick(&self.patch.contour)
                * part((self.gone + count) as f64, self.rise)
                * part((self.end - frame) as f64, self.fall);
            let shut = (self.shut - count).max(0);
            let open = 1.0 - shut.min(edge) as f64 / edge as f64;
            let open = self.fading.map_or(open, |(done, over)| {
                open * (1.0 - (done + count + 1).min(over + 1) as f64 / (over + 1) as f64)
            });
            let mut l = 0.0;
            let mut r = 0.0;
            if open > 0.0 {
                [l, r] = self.read(&self.grain, self.grain.at + step * count, here);
                if let Some(leaving) = &self.leaving {
                    let come = (leaving.done + count + 1) as f64 / (leaving.over + 1) as f64;
                    let go = 1.0 - come;
                    let [a, b] = self.read(&leaving.grain, leaving.grain.at + step * count, there);
                    // 似ていない音どうしは、混ぜると小さくなる。そのぶんを戻す。
                    let power = come * come + go * go + 2.0 * come * go * leaving.like;
                    let scale = 1.0 / power.sqrt();
                    l = (l * come + a * go) * scale;
                    r = (r * come + b * go) * scale;
                }
                l *= open;
                r *= open;
            }
            if let Some(arrival) = &self.arrival {
                let come = arrival.weight(count);
                let at = arrival.grain.at + arrival.pace() * count;
                let [a, b] = if arrival.mute {
                    [0.0; 2]
                } else {
                    self.read(&arrival.grain, at, ahead)
                };
                let go = 1.0 - come;
                let scale = arrival.like.map_or(1.0, |like| {
                    1.0 / (come * come + go * go + 2.0 * come * go * like).sqrt()
                });
                l = (l * go + a * come) * scale;
                r = (r * go + b * come) * scale;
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

#[cfg(test)]
mod tests {
    use aoto_core::{
        AssetSource, AudioClip, Command, Identity, Session, Warp, WarpMarker, WarpMarkers, WarpMode,
    };

    use super::*;
    use crate::voices::guide::tests::sample;
    use crate::voices::map::Lender;
    use crate::voices::Sound;

    /// 高く読んで、次の頭までの音が短くても、探す回数は、決まった割合より増えない (仕事の量は、鳴らす音の中身によらない)。
    #[test]
    fn a_high_pitch_does_not_search_without_end() {
        let rate = SampleRate::new(48_000).expect("rate");
        let mut samples = vec![0.0; 96_000];
        for (n, x) in samples.iter_mut().enumerate() {
            *x = (n as f64 * 0.05).sin() * 0.5 * (-((n % 6_000) as f64) / 900.0).exp();
        }
        let sample = sample(&samples, None);
        let source = AssetSource {
            name: "x.wav".to_owned(),
            content: Identity::from_digest(1 << 20, [1; 32]),
            channels: 1,
            sample_rate: 48_000,
            frames: 96_000,
        };
        let mut session = Session::default();
        let add = Command::AssetAdd {
            source: Box::new(source.clone()),
        };
        session.dispatch(&add).expect("asset");
        for (transpose, most) in [(0.0, 18), (12.0, 34), (24.0, 68), (36.0, 124)] {
            let marker = |frame, beat| WarpMarker { frame, beat };
            let markers = vec![marker(0, 0.0), marker(96_000, 6.0)];
            let audio = AudioClip {
                transpose,
                warp: Some(Warp {
                    enabled: true,
                    mode: WarpMode::Beats,
                    markers: WarpMarkers::new(markers).expect("markers"),
                }),
                ..AudioClip::whole(session.project().assets[0].id, &source)
            };
            let mut lender = Lender::default();
            let mut map = None;
            let patch = Patch::of_clip(&audio, &Sound::Whole(sample.clone()), rate, |warp| {
                map = Some(lender.lend(warp));
                map.clone()
            });
            let (patch, map) = (patch.expect("patch"), map.expect("map"));
            // 120 BPM: 1.5 倍に伸びる。
            let start = (rate, 1.0 / 24_000.0);
            let from = (0, 0.0, true);
            let voice = Stretcher::at(&patch, &map, Kernels::shared(), start, from, true);
            let mut voice = voice.expect("voice");
            let mut out = vec![[0.0; 2]; 48_000];
            // 打音 (6,000 フレームめ → 9,000) の直前では、頭へ移っていく切れ端も読む。仕事の量に数える。
            let (before, after) = out.split_at_mut(8_980);
            voice.render(before);
            assert!((1..=2).contains(&voice.joining()));
            voice.render(after);
            assert!(voice.searched <= most, "{transpose}: {}", voice.searched);
        }
    }
}
