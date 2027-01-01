//! 線が動かしている値の、いま鳴っているところ。画面のつまみは、しまってある値ではなく、これを見せる (#590)。

use aoto_core::{
    BeatRange, Beats, ClipOrigin, Host, LineTarget, Movers, ParamValue, SlotPhase, SourceKind,
};
use aoto_core::{Moment, Project, TrackId};
use serde::{Deserialize, Serialize};

use crate::{DocumentId, Heard, Playhead};

/// 線が届いている先 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MovingTarget {
    pub track: Host<TrackId>,
    /// マクロなら、値は、その位置。
    pub target: LineTarget,
}

/// 線が動かしている値の知らせ (イベント `moving`)。変わったときにだけ届く。
///
/// 先の並びは長いので、替わったときにだけ載る。値だけの知らせは、同じ文書の、同じ番号の並びのもの: 手元の並びと `document` か
/// `list` が違えば、捨てる。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MovingChange {
    pub document: DocumentId,
    /// 並びの番号。並びが替わるたびに、新しくなる。
    pub list: u32,
    /// 先の並び。手元にあるはずのものと同じなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub targets: Option<Vec<MovingTarget>>,
    /// 並びのとおりの、いま鳴っている値。線が動かしていなければ (手が持っていれば) `null`: しまってある値が鳴っている。
    pub values: Vec<Option<ParamValue>>,
}

impl Heard {
    /// いま鳴っている位置。次に書くのがループの終わりちょうどなら、始まりへ折り返す。
    #[must_use]
    pub fn sounding_at(&self, project: &Project) -> Beats {
        turned(project, self.position, self.rolling)
    }
}

/// `position` がループの終わりちょうどで、曲が進んでいれば、始まり。
pub(crate) fn turned(project: &Project, position: Beats, rolling: bool) -> Beats {
    let range = project.transport.loop_range.active();
    let turns = range.filter(|own| rolling && position == own.end());
    turns.map_or(position, BeatRange::start)
}

impl Playhead {
    /// 線がいま動かしている値を読むもの。音声スレッドが書いた位置でないか、位置に関わる変更がまだ当たっていなければ `None`:
    /// どこが鳴っているか分からない。
    #[must_use]
    pub fn moving<'a>(
        &self,
        project: &'a Project,
    ) -> Option<impl Fn(Host<TrackId>, LineTarget) -> Option<ParamValue> + 'a> {
        self.at_ms.filter(|_| !self.pending)?;
        let song = Beats::from_f64(self.beats).ok()?;
        let sounding = self
            .slots
            .iter()
            .filter(|own| own.phase != SlotPhase::Queued);
        let away = self
            .sources
            .iter()
            .filter(|own| own.source != SourceKind::Song);
        let movers = Movers {
            clips: sounding
                .filter_map(|own| Some((own.track, own.clip, ClipOrigin::from_f64(own.origin?)?)))
                .collect(),
            away: away.map(|own| own.track).collect(),
            overrides: self.overrides.clone(),
        };
        let rolling = self.rolling;
        Some(move |track, target| {
            let moment = Moment {
                project,
                movers: &movers,
                song,
                rolling,
            };
            moment.moving(track, target)
        })
    }
}
