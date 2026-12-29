//! フォローアクション: クリップが決めた長さだけ鳴ったあとに、同じトラックで次に何をするか。
//!
//! ここにあるのは、プロジェクトのデータ ([`FollowAction`]) と、それだけで決まる計算 (いつ起きるか、どちらを選ぶか、どのクリップを
//! 指すか)。いま何回起きて、何が鳴っているかは再生の状態で、エンジンが持つ (`aoto_engine::launch`)。
//!
//! # 決まり
//!
//! - **時計は、クリップのもの。** クリップの頭から [`FollowAction::every`] だけ鳴るたびに、1 度起きる。何もしなければ、その次の
//!   [`FollowAction::every`] でまた起きる。起動の境界 (クオンタイズ) は待たない。
//! - **間隔は、[`MIN_FOLLOW`] より短くならない。** 短いクリップの「1 回」は、[`MIN_FOLLOW`] に届くまで回数を増やす (いつもループの
//!   終わりで起きる)。間隔が 0 のフォローアクションは、作れない。
//! - **2 つのうち、どちらにするかは、重みで決まる。** 選ぶ数は、種・トラック・起動の世代・その起動で何度めかだけで決まる ([`draw`])。
//! - **「次」「前」「最初」「最後」「どれか」「ほかのどれか」は、組の中で選ぶ。** 組は、同じトラックで、空きスロットをはさまずに
//!   続いているクリップ (Ableton Live と同じ)。「次」は組の終わりから最初へ、「前」は組の最初から最後へ回る。

use std::fmt;
use std::ops::Range;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::command::CommandError;
use crate::ids::{ClipId, ClipRef, InvalidSelector, TrackId};
use crate::time::{Beats, TimeSignature, TICKS_PER_BEAT};

/// 間隔の数 ([`FollowAction::count`]) の上限。
pub const MAX_FOLLOW_COUNT: u16 = 1_024;

/// 重みの上限。
pub const MAX_FOLLOW_CHANCE: u8 = 100;

/// フォローアクションの間隔の下限 (1/4 拍)。どのテンポ・サンプルレートでも 120 フレーム以上なので、1 つのブロック (128 フレーム) で
/// 1 本のトラックに起きるのは、多くても 2 回。
pub const MIN_FOLLOW: Beats = Beats::from_ticks(TICKS_PER_BEAT / 4);

/// フォローアクションの間隔の単位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum FollowUnit {
    /// クリップの長さ (何回鳴ったら)
    #[default]
    Loops,
    /// 拍
    Beats,
    /// 小節 (いまの拍子で数える)
    Bars,
}

/// すること 1 つ。`C` はクリップの指し方: プロジェクトの中では ID、コマンドでは selector ([`ClipRef`])。
///
/// CLI では `next` のような名前か、クリップの selector (`3`、`id:9`、`clip:17`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum FollowDeed<C> {
    /// 何もしない (鳴り続ける)。
    Nothing,
    /// 頭から鳴らし直す。
    Again,
    /// トラックを止める。
    Stop,
    /// 組の中の次。
    Next,
    /// 組の中の前。
    Previous,
    /// 組の最初。
    First,
    /// 組の最後。
    Last,
    /// 組のどれか (自分も含む)。
    Any,
    /// 組の、自分ではないどれか (自分しかなければ、何もしない)。
    Other,
    /// 決まったクリップ (同じトラックのもの)。
    Clip { clip: C },
}

/// 名前で書けるもの (クリップを指すもの以外)。
const NAMED: [FollowDeed<ClipRef>; 9] = [
    FollowDeed::Nothing,
    FollowDeed::Again,
    FollowDeed::Stop,
    FollowDeed::Next,
    FollowDeed::Previous,
    FollowDeed::First,
    FollowDeed::Last,
    FollowDeed::Any,
    FollowDeed::Other,
];

impl<C> FollowDeed<C> {
    /// クリップの指し方を `find` で読み替えたもの。
    pub(crate) fn resolve<D, E>(
        self,
        find: impl FnOnce(C) -> Result<D, E>,
    ) -> Result<FollowDeed<D>, E> {
        Ok(match self {
            Self::Nothing => FollowDeed::Nothing,
            Self::Again => FollowDeed::Again,
            Self::Stop => FollowDeed::Stop,
            Self::Next => FollowDeed::Next,
            Self::Previous => FollowDeed::Previous,
            Self::First => FollowDeed::First,
            Self::Last => FollowDeed::Last,
            Self::Any => FollowDeed::Any,
            Self::Other => FollowDeed::Other,
            Self::Clip { clip } => FollowDeed::Clip { clip: find(clip)? },
        })
    }
}

impl<C> FollowDeed<C> {
    /// CLI での名前。クリップを指すものは、名前では書けない (空)。
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::Nothing => "nothing",
            Self::Again => "again",
            Self::Stop => "stop",
            Self::Next => "next",
            Self::Previous => "previous",
            Self::First => "first",
            Self::Last => "last",
            Self::Any => "any",
            Self::Other => "other",
            Self::Clip { .. } => "",
        }
    }
}

impl FollowDeed<ClipRef> {
    pub(crate) fn names() -> impl Iterator<Item = &'static str> {
        NAMED.iter().map(FollowDeed::name)
    }

    /// 名前 `text` のもの。
    pub(crate) fn named(text: &str) -> Option<Self> {
        NAMED.iter().find(|deed| deed.name() == text).copied()
    }
}

impl fmt::Display for FollowDeed<ClipRef> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Clip { clip } => write!(f, "{clip}"),
            named => f.write_str(named.name()),
        }
    }
}

impl FromStr for FollowDeed<ClipRef> {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if let Some(deed) = Self::named(text) {
            return Ok(deed);
        }
        let clip = text.parse().map_err(|_| {
            let names: Vec<&str> = Self::names().collect();
            InvalidSelector::expected(
                &format!(
                    "{}, or a clip on the same track (a 1-based scene number, id:<n> or clip:<n>)",
                    names.join(", ")
                ),
                text,
            )
        })?;
        Ok(Self::Clip { clip })
    }
}

/// クリップ 1 つのフォローアクション。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct FollowAction {
    /// 間隔 (`unit` を単位に、1 以上 [`MAX_FOLLOW_COUNT`] 以下)。
    pub count: u16,
    pub unit: FollowUnit,
    pub a: FollowDeed<ClipId>,
    /// A を選ぶ重み (0 以上 [`MAX_FOLLOW_CHANCE`] 以下)。A になる割合は `chance_a / (chance_a + chance_b)`。
    pub chance_a: u8,
    pub b: FollowDeed<ClipId>,
    /// B を選ぶ重み。両方が 0 にはならない。
    pub chance_b: u8,
}

impl FollowAction {
    /// 値が、コマンドの範囲に入っているか。
    pub(crate) fn check(&self) -> Result<(), CommandError> {
        check_values(
            self.count,
            (self.chance_a, self.chance_b),
            ("loops, beats or bars", "clip-clear-follow"),
        )
    }

    /// 名指ししているクリップ。
    pub(crate) fn targets(&self) -> impl Iterator<Item = ClipId> {
        [self.a, self.b].into_iter().filter_map(|deed| match deed {
            FollowDeed::Clip { clip } => Some(clip),
            _ => None,
        })
    }

    /// 名指ししているクリップを `find` で読み替えた設定。`None` になった側は、何もしないことになる。
    pub(crate) fn renamed(self, find: impl Fn(ClipId) -> Option<ClipId>) -> Self {
        let rename = |deed| match deed {
            FollowDeed::Clip { clip } => {
                find(clip).map_or(FollowDeed::Nothing, |clip| FollowDeed::Clip { clip })
            }
            kept => kept,
        };
        Self {
            a: rename(self.a),
            b: rename(self.b),
            ..self
        }
    }

    /// クリップ `gone` がなくなったあとの設定: 名指ししていた側は、何もしないことになる。名指ししていなければ、そのまま。
    pub(crate) fn without(self, gone: ClipId) -> Self {
        self.renamed(|clip| (clip != gone).then_some(clip))
    }

    /// 間隔。`length` は、クリップの (実際に回す) 長さ。いつも [`MIN_FOLLOW`] 以上。
    #[must_use]
    pub fn every(&self, length: Beats, signature: TimeSignature) -> Beats {
        let unit = match self.unit {
            FollowUnit::Loops => length,
            FollowUnit::Beats => Beats::from_ticks(TICKS_PER_BEAT),
            FollowUnit::Bars => signature.bar(),
        };
        let unit = unit.ticks().max(1);
        let least = MIN_FOLLOW.ticks().div_ceil(unit);
        Beats::from_ticks(unit.saturating_mul(u64::from(self.count).max(least)))
    }

    /// 2 つのうち、`draw` ([`draw`]) が選ぶほう。
    #[must_use]
    pub fn choose(&self, draw: u64) -> FollowDeed<ClipId> {
        if first_of_two(draw, (self.chance_a, self.chance_b)) {
            self.a
        } else {
            self.b
        }
    }
}

/// 間隔の数 `count` と、2 つの重みが、範囲に入っているか。`units` は使える単位、`clears` は設定をなくすコマンド。
pub(crate) fn check_values(
    count: u16,
    chances: (u8, u8),
    (units, clears): (&str, &str),
) -> Result<(), CommandError> {
    let refuse = |problem: String| Err(CommandError::InvalidValue(problem));
    if !(1..=MAX_FOLLOW_COUNT).contains(&count) {
        return refuse(format!(
            "a follow action happens after 1 to {MAX_FOLLOW_COUNT} {units}"
        ));
    }
    if chances.0.max(chances.1) > MAX_FOLLOW_CHANCE {
        return refuse(format!(
            "the chance of a follow action must be 0 to {MAX_FOLLOW_CHANCE}"
        ));
    }
    if chances == (0, 0) {
        return refuse(format!(
            "one of the two follow actions needs a chance above 0 ({clears} removes both)"
        ));
    }
    Ok(())
}

/// 重み `chances` の 2 つのうち、`draw` ([`draw`]) が選ぶのは、1 つめか。
pub(crate) fn first_of_two(draw: u64, (a, b): (u8, u8)) -> bool {
    pick(draw >> 32, u32::from(a) + u32::from(b)) < u32::from(a)
}

/// フォローアクションが起きたあと、トラックがどうなるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Followed {
    /// 鳴り続ける。
    Stay,
    /// 止まる。
    Stop,
    /// 並びの `0` 始まりの位置にあるクリップを、頭から鳴らす。
    Start(usize),
}

/// 位置 `own` のクリップが、組 `group` (並びの上の範囲) の中で `deed` をするとどうなるか。`draw` は、組から 1 つを選ぶための数
/// ([`draw`])。`find` は、名指しされたクリップの位置。
#[must_use]
pub fn follow<C>(
    deed: FollowDeed<C>,
    own: usize,
    group: &Range<usize>,
    draw: u64,
    find: impl FnOnce(C) -> Option<usize>,
) -> Followed {
    let last = group.end.saturating_sub(1);
    let count = u32::try_from(group.len()).unwrap_or(u32::MAX);
    let at = |index: u32| group.start.saturating_add(index as usize);
    Followed::Start(match deed {
        FollowDeed::Nothing => return Followed::Stay,
        FollowDeed::Stop => return Followed::Stop,
        FollowDeed::Again => own,
        FollowDeed::Next if own >= last => group.start,
        FollowDeed::Next => own + 1,
        FollowDeed::Previous if own <= group.start => last,
        FollowDeed::Previous => own - 1,
        FollowDeed::First => group.start,
        FollowDeed::Last => last,
        FollowDeed::Any => at(pick(draw, count)),
        FollowDeed::Other if count < 2 => return Followed::Stay,
        FollowDeed::Other => {
            let chosen = at(pick(draw, count - 1));
            chosen + usize::from(chosen >= own)
        }
        FollowDeed::Clip { clip } => match find(clip) {
            Some(index) => index,
            None => return Followed::Stay,
        },
    })
}

/// `draw` の下の 32 bit で、0 以上 `count` 未満の 1 つを選ぶ (`count` が 0 なら 0)。
fn pick(draw: u64, count: u32) -> u32 {
    let scaled = (draw & u64::from(u32::MAX)) * u64::from(count);
    u32::try_from(scaled >> 32).unwrap_or(0)
}

/// 種 `seed` で、トラック `track` の、世代 `launch` の起動の、`step` 度め (0 始まり) のフォローアクションが使う数。
///
/// 引数だけで決まる: ブロックの切り方にも、計画の取り替えにも、流れの開き直しにもよらず、書き出しでも同じになる。
#[must_use]
pub fn draw(seed: u32, track: TrackId, launch: u64, step: u64) -> u64 {
    drawn(seed, track.get(), launch, step)
}

/// [`draw`] と同じものを、起動した行 ([`crate::SceneFollow`]) のために。
#[must_use]
pub fn draw_row(seed: u32, launch: u64, step: u64) -> u64 {
    // どのトラックの ID (`MAX_COUNTER` まで) とも違う数: 行のくじは、どのトラックのくじとも別。
    drawn(seed, u64::MAX, launch, step)
}

fn drawn(seed: u32, whose: u64, launch: u64, step: u64) -> u64 {
    [whose, launch, step]
        .into_iter()
        .fold(mix(u64::from(seed)), |state, word| mix(state ^ word))
}

/// 64 bit をかき混ぜる (`SplitMix64` の 1 歩)。
const fn mix(word: u64) -> u64 {
    let word = word.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let word = (word ^ (word >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let word = (word ^ (word >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    word ^ (word >> 31)
}
