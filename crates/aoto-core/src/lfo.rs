//! トラックとマスターの LFO: 決まった形をくり返して、同じトラック (かマスター) の値を揺らす。
//!
//! # 置き場所と先
//!
//! LFO は **トラックのもの** ([`crate::Track::lfos`])。デバイスではないので、チェーンの並びにも、音の通り道にも入らない。どの種類の
//! トラックにもある (リターンとグループには、クリップがなくても、揺らしたいデバイスがある)。マスターにもある
//! ([`crate::Master::lfos`]): 揺らせるのは、マスターの音量と、マスターのデバイスの値。先 ([`Automated`]) は「この持ち主のもの」と書くので、
//! ほかのトラックのものは指せない。
//!
//! 1 つの LFO が、いくつかの先を、別々の量で動かす ([`LfoTarget`])。先はエンベロープと同じもので、デバイスは ID で指すので、
//! 並べ替えても同じものを動かす。先が消えるときは、そこを指すものだけが同じ編集の中で消え、Undo で一緒に戻る。
//! 動かせるのは、線の引ける値 ([`Automation::Linear`]) だけ: あいだの値がないものを、足した量で動かすことはできない。
//!
//! # 足す順
//!
//! ```text
//! 鳴る値 = 範囲に収める ( もとの値 + (量 × 形の値) をすべての LFO について足したもの )
//! ```
//!
//! もとの値は、手で上書きしていればつまみの値、エンベロープが動かしていればその値、どちらでもなければつまみの値。足し算は、
//! つまみの目盛りの上でする (周波数は対数): 量 1 は、つまみの端から端まで。だから、カットオフは、どこにあっても同じオクターブ数だけ
//! 動く。範囲に収めるのは、全部足してからの 1 度だけ。もとの値が「オフ」なら、動かさない。
//!
//! 揺れは、つまみの値にも、エンベロープにも、履歴にも書かれない。書き込み ([`crate::Drawn`]) に残るのも、手の値だけ。
//!
//! # 時計
//!
//! - 拍の速さ ([`LfoRate::Beats`]) の位相は、**曲の位置だけ** で決まる: 曲の頭が周の頭。頭出しもループの折り返しも、曲と一緒に跳ぶ。
//!   テンポが変わっても、同じ拍では同じ位相。止めているあいだは、止めた位置の値のまま。
//! - 秒の速さ ([`LfoRate::Hz`]) の位相は、**再生を始めてから鳴らした長さだけ** で決まる: 始めるたびに、周の頭から。頭出しにも、
//!   折り返しにも、テンポにもよらない。止めているあいだは、止まる。
//!
//! # ノートの頭から
//!
//! [`LfoStart::Note`] の LFO は、上の時計を読まない: 周は、ノート 1 つずつの頭から始まり、そのノートが鳴っているあいだだけ進む。同じ和音でも、
//! あとから弾いたノートは、自分の頭から揺れる。頭出しにも、折り返しにも、停止にもよらず、余韻のあいだも続く。拍の速さなら、鳴っているあいだの
//! テンポで進む。
//!
//! 先は、**鳴っている音にも効く音源の値** だけ ([`Automated::sways_with_notes`]): ほかの値は、トラックに 1 つしかない。足す順は、あと:
//! トラックの LFO まで足して範囲に収めた値に、ノートの LFO の和を足して、もう 1 度だけ収める。だから、ノートごとの揺れは、トラックの
//! どのノートにも同じに聞こえる 1 つの値のまわりで動く。
//!
//! [`LfoShape::SampleHold`] の並びは、どのノートでも、頭から同じ。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::envelope::order;
use crate::ids::{Host, InvalidSelector, LfoId, TrackId};
use crate::mixer::Master;
use crate::parameters::{Automation, ParamValue};
use crate::project::{Project, SameBits, Track};
use crate::target::Automated;

/// トラック 1 つの LFO の数の上限。
pub const MAX_LFOS_PER_TRACK: usize = 8;
/// LFO 1 つの先の数の上限。
pub const MAX_LFO_TARGETS: usize = 8;
/// 1 周の拍数の範囲。
pub const LFO_BEATS: std::ops::RangeInclusive<f64> = 0.0625..=256.0;
/// 1 秒に回る数の範囲。
pub const LFO_HZ: std::ops::RangeInclusive<f64> = 0.01..=20.0;

/// 1 周の形。値は -1 から 1。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum LfoShape {
    /// 0 から上がり、1、0、-1 を通って 0 に戻る
    Sine,
    /// サインと同じ向きの、まっすぐな山と谷
    Triangle,
    /// -1 から 1 へ上がり、周の頭で落ちる
    SawUp,
    /// 1 から -1 へ下がり、周の頭で跳ね上がる
    SawDown,
    /// 前の半分が 1、後の半分が -1
    Square,
    /// 周ごとに、でたらめな値 1 つ。同じ種と同じ周なら、いつも同じ値
    SampleHold,
}

/// 周を、どこから数えるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum LfoStart {
    /// トラックの時計から。どのノートも、同じフレームでは同じ値を聞く。
    #[default]
    Track,
    /// ノート 1 つずつの頭から。
    Note,
}

/// 速さ。CLI では、1 周の拍数 (`4`、`0.25`) か、1 秒に回る数 (`0.5hz`)。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum LfoRate {
    /// 1 周の拍数。
    Beats(f64),
    /// 1 秒に回る数。
    Hz(f64),
}

/// LFO が動かす先 1 つと、その量。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct LfoTarget {
    pub target: Automated,
    /// 形の値が 1 のとき、つまみの端から端までのどれだけ動かすか (-1 から 1。負なら逆向き)。
    pub depth: f32,
}

/// LFO 1 つ。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct Lfo {
    pub id: LfoId,
    pub shape: LfoShape,
    pub rate: LfoRate,
    /// 周をどこから数えるか。トラックの時計からなら、JSON には現れない。
    #[serde(default, skip_serializing_if = "LfoStart::is_track")]
    #[cfg_attr(feature = "ts", ts(as = "Option<LfoStart>", optional))]
    pub start: LfoStart,
    /// 周のどこから始めるか (1 周を 1 とした割合)。
    pub phase: f32,
    /// [`LfoShape::SampleHold`] の値を決める種。
    pub seed: u32,
    /// 動かす先。エンベロープと同じ順に並び、同じ先は 2 つない。
    pub targets: Vec<LfoTarget>,
}

/// LFO が通らなかった理由。どれも、何も変えていない。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", content = "of", rename_all = "snake_case")]
pub enum LfoError {
    #[error(
        "an LFO turns once every {} to {} beats, or {}hz to {}hz, found {rate}",
        LFO_BEATS.start(), LFO_BEATS.end(), LFO_HZ.start(), LFO_HZ.end()
    )]
    Rate {
        #[serde(with = "crate::found::rate")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundRate"))]
        rate: LfoRate,
    },
    #[error("the phase of an LFO must be between 0 and 1 of a turn, found {found}")]
    Phase {
        #[serde(with = "crate::found::single")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        found: f32,
    },
    #[error(
        "the depth of an LFO must be between -1 and 1 of the travel of the knob, found {found}"
    )]
    Depth {
        #[serde(with = "crate::found::single")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        found: f32,
    },
    /// あいだの値がないか、次のノートからしか効かない値。
    #[error("an LFO cannot move {target}: it has no values in between, or only takes effect on the next note")]
    NotLinear { target: Automated },
    /// ノートごとの値を持たないもの。
    #[error("an LFO that starts at the head of each note can only move the values of the instrument that act on sounding notes, not {target}")]
    NotOfNotes { target: Automated },
    /// マスターには、ノートがない。
    #[error("the master has no notes, so its LFOs can only run on the clock of the song")]
    NoNotes,
    #[error("a track (or the master) can have at most {MAX_LFOS_PER_TRACK} LFOs, found {found}")]
    TooMany { found: usize },
    #[error("an LFO can move at most {MAX_LFO_TARGETS} values, found {found}")]
    TooManyTargets { found: usize },
    #[error("the LFO does not move {target}")]
    NoTarget { target: Automated },
    #[error("the LFO moves {target}, which is not there")]
    NoSuchTarget { target: Automated },
    /// 同じ先が 2 つあるか、並び順が違う (コマンドでは作れない)。
    #[error("the targets of an LFO are not in their order, one of each: {target} comes too late")]
    Unsorted { target: Automated },
}

impl PartialEq for LfoRate {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Beats(own), Self::Beats(other)) | (Self::Hz(own), Self::Hz(other)) => {
                own.same_bits(other)
            }
            (Self::Beats(_), Self::Hz(_)) | (Self::Hz(_), Self::Beats(_)) => false,
        }
    }
}

impl PartialEq for LfoTarget {
    fn eq(&self, other: &Self) -> bool {
        let Self { target, depth } = self;
        *target == other.target && depth.same_bits(&other.depth)
    }
}

impl PartialEq for Lfo {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            id,
            shape,
            rate,
            start,
            phase,
            seed,
            targets,
        } = self;
        (*id, *shape, *rate, *start, *seed)
            == (other.id, other.shape, other.rate, other.start, other.seed)
            && phase.same_bits(&other.phase)
            && *targets == other.targets
    }
}

impl fmt::Display for LfoRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Beats(beats) => write!(f, "{beats}"),
            Self::Hz(hz) => write!(f, "{hz}hz"),
        }
    }
}

impl FromStr for LfoRate {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong = |_| {
            InvalidSelector::expected(
                "a rate as beats per turn (4) or turns per second (0.5hz)",
                text,
            )
        };
        match text.strip_suffix("hz") {
            Some(hz) => hz.parse().map(Self::Hz).map_err(wrong),
            None => text.parse().map(Self::Beats).map_err(wrong),
        }
    }
}

impl LfoShape {
    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sine => "sine",
            Self::Triangle => "triangle",
            Self::SawUp => "saw_up",
            Self::SawDown => "saw_down",
            Self::Square => "square",
            Self::SampleHold => "sample_hold",
        }
    }
}

impl LfoStart {
    /// トラックの時計からか。
    #[must_use]
    pub const fn is_track(&self) -> bool {
        matches!(self, Self::Track)
    }
}

impl fmt::Display for LfoStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Track => "track",
            Self::Note => "note",
        })
    }
}

impl fmt::Display for LfoShape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl LfoRate {
    /// 範囲の中か。
    ///
    /// # Errors
    ///
    /// 範囲の外か、数でない ([`LfoError::Rate`])。
    pub fn check(self) -> Result<(), LfoError> {
        let fits = match self {
            Self::Beats(beats) => LFO_BEATS.contains(&beats),
            Self::Hz(hz) => LFO_HZ.contains(&hz),
        };
        fits.then_some(()).ok_or(LfoError::Rate { rate: self })
    }
}

impl Lfo {
    /// 決まりに合っているか (先があるかは見ない)。
    pub(crate) fn check(&self) -> Result<(), LfoError> {
        self.rate.check()?;
        if !(0.0..=1.0).contains(&self.phase) {
            return Err(LfoError::Phase { found: self.phase });
        }
        let found = self.targets.len();
        if found > MAX_LFO_TARGETS {
            return Err(LfoError::TooManyTargets { found });
        }
        let mut before = None;
        for LfoTarget { target, depth } in &self.targets {
            let target = *target;
            if target.automation() != Automation::Linear {
                return Err(LfoError::NotLinear { target });
            }
            if self.start == LfoStart::Note && !target.sways_with_notes() {
                return Err(LfoError::NotOfNotes { target });
            }
            if !(-1.0..=1.0).contains(depth) {
                return Err(LfoError::Depth { found: *depth });
            }
            if before.is_some_and(|before| before >= order(target.into())) {
                return Err(LfoError::Unsorted { target });
            }
            before = Some(order(target.into()));
        }
        Ok(())
    }

    /// `target` を動かす量。
    #[must_use]
    pub fn depth(&self, target: Automated) -> Option<f32> {
        let own = self.targets.iter().find(|own| own.target == target);
        own.map(|own| own.depth)
    }

    /// `target` を動かす量を `depth` にする (`None` なら、動かすのをやめる)。並びは、先の順のまま。
    pub(crate) fn aim(&mut self, target: Automated, depth: Option<f32>) {
        self.targets.retain(|own| own.target != target);
        if let Some(depth) = depth {
            let place = order(target.into());
            let mut at = self.targets.iter();
            let at = at.position(|own| order(own.target.into()) > place);
            let at = at.unwrap_or(self.targets.len());
            self.targets.insert(at, LfoTarget { target, depth });
        }
        // 履歴の大きさは中身で数えるので、中身より大きな容量を取らない。
        self.targets.shrink_to_fit();
    }

    /// `after` と違う項目 (1 ビットが 1 つ。量は、先ごとに別)。動かす先そのものが違えば `None`。
    pub(crate) fn differing(&self, after: &Self) -> Option<u16> {
        let same = |(own, after): (&LfoTarget, &LfoTarget)| own.target == after.target;
        let pairs = || self.targets.iter().zip(&after.targets);
        if self.id != after.id || self.targets.len() != after.targets.len() || !pairs().all(same) {
            return None;
        }
        let turned = pairs().map(|(own, after)| !own.depth.same_bits(&after.depth));
        let fields = [
            self.shape != after.shape,
            self.rate != after.rate,
            !self.phase.same_bits(&after.phase),
            self.seed != after.seed,
            self.start != after.start,
        ];
        let differs = fields.into_iter().chain(turned).zip(0..);
        Some(differs.fold(0, |all, (differs, bit)| all | (u16::from(differs) << bit)))
    }
}

/// `track` の LFO が、決まりに合い、先がどれもそのトラックにあるか。違えば、番号 (1 始まり) と理由。
pub(crate) fn check_lfos(track: &Track) -> Result<(), (usize, LfoError)> {
    check_all(&track.lfos, |target| track.stored(target))
}

/// 並び `lfos` が、決まりに合い、先がどれも `stored` にあるか。
fn check_all(
    lfos: &[Lfo],
    stored: impl Fn(Automated) -> Option<ParamValue>,
) -> Result<(), (usize, LfoError)> {
    let found = lfos.len();
    if found > MAX_LFOS_PER_TRACK {
        return Err((found, LfoError::TooMany { found }));
    }
    for (number, lfo) in (1..).zip(lfos) {
        lfo.check().map_err(|error| (number, error))?;
        let mut targets = lfo.targets.iter().map(|own| own.target);
        if let Some(target) = targets.find(|target| stored(*target).is_none()) {
            return Err((number, LfoError::NoSuchTarget { target }));
        }
    }
    Ok(())
}

impl Master {
    /// LFO が、決まりに合っているか ([`check_lfos`] と同じ)。
    pub(crate) fn check_lfos(&self) -> Result<(), (usize, LfoError)> {
        let of_notes = |own: &Lfo| !own.start.is_track();
        if let Some(index) = self.lfos.iter().position(of_notes) {
            return Err((index + 1, LfoError::NoNotes));
        }
        check_all(&self.lfos, |target| self.stored(target))
    }
}

impl Project {
    /// `host` の LFO ([`Track::lfos`]、[`Master::lfos`])。そのトラックがなければ `None`。
    #[must_use]
    pub fn lfos_of(&self, host: Host<TrackId>) -> Option<&[Lfo]> {
        match host {
            Host::Master => Some(&self.master.lfos),
            Host::Track(id) => {
                let track = self.tracks.iter().find(|own| own.id == id)?;
                Some(&track.lfos)
            }
        }
    }
}
