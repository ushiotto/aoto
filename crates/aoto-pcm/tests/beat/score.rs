//! 推定の答えを、素材の本当の拍と比べて数える。

use super::material::{Group, Truth};

/// 推定の答え: テンポ (BPM) と、1 拍め (秒)。テンポだけ分かって、場所は分からないこともある。
pub type Answer = Option<(f64, Option<f64>)>;

/// 拍が合っているとみなすずれ (秒)。
const NEAR: f64 = 0.030;
/// 終わりまでのどの拍も、これより離れない (秒)。
const GRID: f64 = 0.035;

/// 素材 1 つの結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(clippy::struct_excessive_bools, reason = "どれも別に数える")]
pub struct Mark {
    /// テンポが合っている。
    pub exact: bool,
    /// 半分か倍。
    pub octave: bool,
    /// 1 拍めが、本当の拍の上にある。
    pub on_beat: bool,
    /// 1 拍めが、小節の頭にある。
    pub on_bar: bool,
    /// どの拍も、終わりまで合っている。
    pub grid: bool,
    pub answered: bool,
    /// 1 拍めの場所も答えた。
    pub placed: bool,
}

impl Mark {
    pub fn of(truth: Option<&Truth>, answer: Answer) -> Self {
        let Some((bpm, first)) = answer else {
            return Self::default();
        };
        let answered = Self {
            answered: true,
            placed: first.is_some(),
            ..Self::default()
        };
        let Some(truth) = truth else {
            return answered;
        };
        let wide = if truth.steady { 0.01 } else { 0.02 };
        let is = |times: f64| (bpm / (truth.bpm * times) - 1.0).abs() <= wide;
        let place = first.map(|first| nearest(&truth.beats, first));
        let exact = is(1.0);
        let on_beat = place.is_some_and(|(off, _)| off <= NEAR);
        Self {
            exact,
            octave: is(0.5) || is(2.0),
            on_beat,
            on_bar: on_beat && place.is_some_and(|(_, beat)| beat.rem_euclid(4) == 0),
            grid: exact
                && truth.steady
                && first.is_some_and(|first| holds(&truth.beats, bpm, first)),
            ..answered
        }
    }

    /// 自信を持って間違えた: 半分でも倍でもない違うテンポか、拍から外れた 1 拍め。場所を言わなければ、場所では間違えない
    /// (1 拍めの線には、届かなかったほうに数える)。
    pub fn is_wrong(self) -> bool {
        self.answered && !((self.exact || self.octave) && (self.on_beat || !self.placed))
    }
}

#[expect(clippy::cast_possible_truncation, reason = "拍の番号は小さい")]
/// `at` にいちばん近い拍までの遠さと、その番号。並びの外へは、端の間隔のまま延ばす。
fn nearest(beats: &[f64], at: f64) -> (f64, i64) {
    let last = beats.len() - 1;
    let whole = |number: usize| i64::try_from(number).expect("small");
    if at < beats[0] || at > beats[last] {
        let (edge, step, number) = if at < beats[0] {
            (beats[0], beats[1] - beats[0], 0)
        } else {
            (beats[last], beats[last] - beats[last - 1], whole(last))
        };
        let away = ((at - edge) / step).round();
        return ((at - edge - away * step).abs(), number + away as i64);
    }
    let off = beats.iter().map(|beat| (beat - at).abs()).enumerate();
    let best = off.min_by(|a, b| a.1.total_cmp(&b.1)).expect("beats");
    (best.1, whole(best.0))
}

/// 答えの拍の並びが、本当のどの拍にも、近くを通る。
fn holds(beats: &[f64], bpm: f64, first: f64) -> bool {
    let step = 60.0 / bpm;
    beats.iter().all(|beat| {
        let away = (beat - first) / step;
        (away - away.round()).abs() * step <= GRID
    })
}

/// 種類ごとの合格の線 (割合)。**結果を見る前に決めた** (#188 の計画)。届かなくても下げない。
pub struct Limits {
    pub exact: f64,
    /// 半分と倍も入れた割合。
    pub near: f64,
    /// 答えたもののうち、1 拍めが拍の上。
    pub on_beat: f64,
    /// 答えたもののうち、1 拍めが小節の頭。
    pub on_bar: Option<f64>,
    /// テンポが合ったもののうち、終わりまで合っている。
    pub grid: Option<f64>,
}

/// 自信を持って間違えてよい割合と、拍のないものに答えてよい割合。
pub const WRONG: f64 = 0.05;

pub fn limits(group: Group) -> Option<Limits> {
    let drums = |exact, near| Limits {
        exact,
        near,
        on_beat: 0.9,
        on_bar: Some(0.7),
        grid: Some(0.9),
    };
    let soft = |exact, near| Limits {
        exact,
        near,
        on_beat: 0.75,
        on_bar: None,
        grid: None,
    };
    Some(match group {
        Group::Straight | Group::HalfTime | Group::Breakbeat | Group::Hard | Group::Front => {
            drums(0.80, 0.95)
        }
        Group::Loops | Group::TailedLoops => drums(0.90, 0.97),
        Group::Swung => soft(0.70, 0.90),
        Group::Bass => soft(0.65, 0.85),
        Group::Drift => soft(0.60, 0.85),
        Group::Pads => soft(0.40, 0.60),
        Group::Noise | Group::Drone | Group::Speech | Group::Scatter => return None,
    })
}

/// 種類 1 つの、数えたもの。
#[derive(Debug, Clone, Copy, Default)]
pub struct Tally {
    pub count: usize,
    pub exact: usize,
    pub octave: usize,
    /// 半分か倍まで含めて、テンポが合ったもの。
    pub on_beat: usize,
    pub on_bar: usize,
    pub grid: usize,
    pub answered: usize,
    /// 1 拍めの場所も答えたもの。
    pub placed: usize,
    pub wrong: usize,
}

impl Tally {
    pub fn of(marks: &[Mark]) -> Self {
        let count = |is: fn(&Mark) -> bool| marks.iter().filter(|mark| is(mark)).count();
        Self {
            count: marks.len(),
            exact: count(|it| it.exact),
            octave: count(|it| it.octave),
            on_beat: count(|it| (it.exact || it.octave) && it.on_beat),
            on_bar: count(|it| (it.exact || it.octave) && it.on_bar),
            grid: count(|it| it.grid),
            answered: count(|it| it.answered),
            placed: count(|it| it.placed),
            wrong: count(|it| it.is_wrong()),
        }
    }

    /// 届かなかった線。
    pub fn misses(&self, limits: &Limits) -> Vec<String> {
        let near = self.exact + self.octave;
        let share = |part: usize, whole: usize| part as f64 / whole.max(1) as f64;
        let lines = [
            ("exact", share(self.exact, self.count), Some(limits.exact)),
            ("near", share(near, self.count), Some(limits.near)),
            ("on_beat", share(self.on_beat, near), Some(limits.on_beat)),
            ("on_bar", share(self.on_bar, near), limits.on_bar),
            ("grid", share(self.grid, self.exact), limits.grid),
        ];
        let missed = lines.iter().filter_map(|(name, got, limit)| {
            let limit = (*limit)?;
            (*got < limit).then(|| format!("{name} {got:.2} < {limit:.2}"))
        });
        missed.collect()
    }
}
