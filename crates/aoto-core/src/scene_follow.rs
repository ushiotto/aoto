//! シーンのフォローアクション: 起動した行が、決めた長さだけ鳴ったあとに、行ごと次に何をするか。
//!
//! 選び方・重み・くじは、クリップのもの ([`crate::follow`]) と同じ。違うのは、時計と、動くもの:
//!
//! - **時計は、行のもの。** 起動した行に 1 つで、頭は、曲の起動の境界 (クリップごとの境界ではない)。クリップの長さは、まちまちなので、
//!   間隔は拍と小節だけ。[`MIN_SCENE_FOLLOW`] より短くならない。
//! - **行のクリップが、すべてのトラックで、同じフレームに頭から鳴る。** 空のスロットは、曲の設定に従う (`scene-launch` と同じ)。
//! - **「次」「前」などは、クリップが 1 つでもある行の、途切れない並びの中で選ぶ。**

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::command::CommandError;
use crate::follow::{check_values, FollowDeed};
use crate::ids::{ClipRef, InvalidSelector, SceneId, SceneRef};
use crate::time::{Beats, TimeSignature, TICKS_PER_BEAT};

/// シーンのフォローアクションの間隔の下限 (1 拍)。
pub const MIN_SCENE_FOLLOW: Beats = Beats::from_ticks(TICKS_PER_BEAT);

/// シーンのフォローアクションの間隔の単位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum SceneFollowUnit {
    /// 拍
    Beats,
    /// 小節 (いまの拍子で数える)
    #[default]
    Bars,
}

/// 行がすること 1 つ。`S` はシーンの指し方: プロジェクトの中では ID、コマンドでは selector ([`SceneRef`])。
///
/// CLI では `next` のような名前か、シーンの selector (`3`、`id:9`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SceneDeed<S> {
    /// 何もしない (鳴り続ける)。
    Nothing,
    /// 行を頭から鳴らし直す。
    Again,
    /// クリップを置けるトラックを、すべて止める。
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
    /// 決まったシーン。
    Scene { scene: S },
}

impl<S> SceneDeed<S> {
    /// クリップのものと同じ形で。選び方 ([`crate::follow::follow`]) は 1 つだけなので、それに渡す。
    #[must_use]
    pub fn common(self) -> FollowDeed<S> {
        match self {
            Self::Nothing => FollowDeed::Nothing,
            Self::Again => FollowDeed::Again,
            Self::Stop => FollowDeed::Stop,
            Self::Next => FollowDeed::Next,
            Self::Previous => FollowDeed::Previous,
            Self::First => FollowDeed::First,
            Self::Last => FollowDeed::Last,
            Self::Any => FollowDeed::Any,
            Self::Other => FollowDeed::Other,
            Self::Scene { scene } => FollowDeed::Clip { clip: scene },
        }
    }

    /// [`common`](Self::common) の逆。
    fn of(deed: FollowDeed<S>) -> Self {
        match deed {
            FollowDeed::Nothing => Self::Nothing,
            FollowDeed::Again => Self::Again,
            FollowDeed::Stop => Self::Stop,
            FollowDeed::Next => Self::Next,
            FollowDeed::Previous => Self::Previous,
            FollowDeed::First => Self::First,
            FollowDeed::Last => Self::Last,
            FollowDeed::Any => Self::Any,
            FollowDeed::Other => Self::Other,
            FollowDeed::Clip { clip } => Self::Scene { scene: clip },
        }
    }

    /// シーンの指し方を `find` で読み替えたもの。
    pub(crate) fn resolve<T, E>(
        self,
        find: impl FnOnce(S) -> Result<T, E>,
    ) -> Result<SceneDeed<T>, E> {
        Ok(SceneDeed::of(self.common().resolve(find)?))
    }
}

impl fmt::Display for SceneDeed<SceneRef> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.common() {
            FollowDeed::Clip { clip } => write!(f, "{clip}"),
            named => f.write_str(named.name()),
        }
    }
}

impl FromStr for SceneDeed<SceneRef> {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if let Some(deed) = FollowDeed::<ClipRef>::named(text) {
            // 名前で書けるものは、何も指さない。
            return deed.resolve(|_| Err(expected(text))).map(Self::of);
        }
        let scene = text.parse().map_err(|_| expected(text))?;
        Ok(Self::Scene { scene })
    }
}

fn expected(text: &str) -> InvalidSelector {
    let names: Vec<&str> = FollowDeed::<ClipRef>::names().collect();
    InvalidSelector::expected(
        &format!(
            "{}, or a scene (a 1-based number or id:<n>)",
            names.join(", ")
        ),
        text,
    )
}

/// シーン 1 つのフォローアクション。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct SceneFollow {
    /// 間隔 (`unit` を単位に、1 以上 [`crate::MAX_FOLLOW_COUNT`] 以下)。
    pub count: u16,
    pub unit: SceneFollowUnit,
    pub a: SceneDeed<SceneId>,
    /// A を選ぶ重み (0 以上 [`crate::MAX_FOLLOW_CHANCE`] 以下)。A になる割合は `chance_a / (chance_a + chance_b)`。
    pub chance_a: u8,
    pub b: SceneDeed<SceneId>,
    /// B を選ぶ重み。両方が 0 にはならない。
    pub chance_b: u8,
}

impl SceneFollow {
    /// 値が、コマンドの範囲に入っているか。
    pub(crate) fn check(&self) -> Result<(), CommandError> {
        check_values(
            self.count,
            (self.chance_a, self.chance_b),
            ("beats or bars", "scene-clear-follow"),
        )
    }

    /// 名指ししているシーン。
    pub(crate) fn targets(&self) -> impl Iterator<Item = SceneId> {
        [self.a, self.b].into_iter().filter_map(|deed| match deed {
            SceneDeed::Scene { scene } => Some(scene),
            _ => None,
        })
    }

    /// 名指ししているシーンを `find` で読み替えた設定。`None` になった側は、何もしないことになる。
    pub(crate) fn renamed(self, find: impl Fn(SceneId) -> Option<SceneId>) -> Self {
        let rename = |deed| match deed {
            SceneDeed::Scene { scene } => {
                find(scene).map_or(SceneDeed::Nothing, |scene| SceneDeed::Scene { scene })
            }
            kept => kept,
        };
        Self {
            a: rename(self.a),
            b: rename(self.b),
            ..self
        }
    }

    /// 間隔。いつも [`MIN_SCENE_FOLLOW`] 以上。
    #[must_use]
    pub fn every(&self, signature: TimeSignature) -> Beats {
        let unit = match self.unit {
            SceneFollowUnit::Beats => Beats::from_ticks(TICKS_PER_BEAT),
            SceneFollowUnit::Bars => signature.bar(),
        };
        let unit = unit.ticks().max(1);
        let least = MIN_SCENE_FOLLOW.ticks().div_ceil(unit);
        Beats::from_ticks(unit.saturating_mul(u64::from(self.count).max(least)))
    }

    /// 2 つのうち、`draw` ([`crate::follow::draw_row`]) が選ぶほう。
    #[must_use]
    pub fn choose(&self, draw: u64) -> SceneDeed<SceneId> {
        if crate::follow::first_of_two(draw, (self.chance_a, self.chance_b)) {
            self.a
        } else {
            self.b
        }
    }
}
