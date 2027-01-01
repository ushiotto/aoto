//! 線が、いま動かしている値 ([`Moment::moving`])。MIDI のつまみが、しまってある値ではなく、鳴っている値から始まるために。
//!
//! だれが動かすかの決まりは、表示 ([`crate::driven_values`]) や手の上書き ([`crate::overrides`]) と同じ:
//!
//! - 手が上書きしていれば、線は動かしていない。
//! - 起動したクリップが鳴っているトラックでは、そのクリップの線だけ。
//! - 曲を鳴らしているトラックでは、その位置の配置の線が先で、なければ曲の線。リターン・グループ・マスターは、いつも曲。
//! - 止まっているあいだは、曲の線だけ。クリップと配置の線は、何も動かしていない。
//! - 同じところ (クリップ 1 つか、曲) では、先の線があればそれが、なければ、先を回すマクロの線を開いたもの ([`opened`])。

use crate::envelope::{line_to, value_on};
use crate::ids::{Host, TrackId};
use crate::opened::{mover, opened};
use crate::parameters::ParamValue;
use crate::project::{Clip, Project};
use crate::runtime::{LaunchReport, Runtime};
use crate::target::{Automated, LineTarget};
use crate::time::Beats;
use crate::Envelope;

/// ある瞬間の、文書と再生の状態。
#[derive(Debug, Clone, Copy)]
pub struct Moment<'a> {
    pub project: &'a Project,
    /// `report` までを当てたもの ([`crate::Session::runtime_as_of`])。
    pub runtime: &'a Runtime,
    pub report: &'a LaunchReport,
    /// 曲の上の位置。`report` と同じときに読んだもの。
    pub song: Beats,
    /// 曲が進んでいるか。
    pub rolling: bool,
}

impl Moment<'_> {
    /// `track` の `target` を線が動かしているなら、いまの値。マクロなら、その線の位置。動かしていなければ `None`: しまってある値が、いまの値。
    #[must_use]
    pub fn moving(&self, track: Host<TrackId>, target: LineTarget) -> Option<ParamValue> {
        if self.is_held(track, target) {
            return None;
        }
        let along = || {
            let lines = self.project.lines_of(track)?;
            self.read(track, lines, target, self.song)
        };
        let Some(id) = track.track() else {
            return along();
        };
        let own = self.project.tracks.iter().find(|own| own.id == id)?;
        if let Some(playing) = self.runtime.sounding_on(id) {
            let mut clips = own.clips.iter().flatten();
            let clip = clips.find(|clip| clip.id == playing.clip)?;
            return self.within(track, clip, target, playing.origin.elapsed(self.song));
        }
        self.report.song_on(id)?;
        let placed = own.placement_at(self.song).and_then(|own| {
            let gone = self.song.checked_sub(own.start)?;
            self.within(track, &own.clip, target, own.offset.saturating_add(gone))
        });
        placed.or_else(along)
    }

    /// 手が、もう動かしているか。マクロは、先をどれも手が持っているとき (線は、もう何も動かさない)。
    fn is_held(&self, track: Host<TrackId>, target: LineTarget) -> bool {
        let held = |target: Automated| {
            let mut overrides = self.runtime.overrides().iter();
            overrides.any(|own| (own.track, own.target) == (track, target))
        };
        target.straight().map_or_else(
            |id| {
                let racks = self.project.racks_of(track).iter();
                let mut macros = racks.flat_map(|own| &own.macros);
                let own = macros.find(|own| own.id == id);
                own.is_none_or(|own| own.targets.iter().all(|own| held(own.place())))
            },
            held,
        )
    }

    /// クリップ `clip` の線の、頭から `gone` 進んだところの値。
    fn within(
        &self,
        track: Host<TrackId>,
        clip: &Clip,
        target: LineTarget,
        gone: Beats,
    ) -> Option<ParamValue> {
        let racks = self.project.racks_of(track);
        let line = match target.straight() {
            Ok(own) => mover(&clip.envelopes, racks, own),
            Err(_) => line_to(&clip.envelopes, target),
        };
        line.filter(|own| self.rolling && own.sounds_in(clip.length_beats))?;
        let at = gone.ticks() % clip.period().ticks();
        self.read(track, &clip.envelopes, target, Beats::from_ticks(at))
    }

    /// `lines` (クリップ 1 つか、曲のもの) が `target` にする、`at` での値。
    fn read(
        &self,
        track: Host<TrackId>,
        lines: &[Envelope],
        target: LineTarget,
        at: Beats,
    ) -> Option<ParamValue> {
        let Ok(own) = target.straight() else {
            return value_on(target, &line_to(lines, target)?.points, at);
        };
        mover(lines, self.project.racks_of(track), own)?;
        let all = opened(lines, self.project.racks_of(track));
        let line = all.iter().find(|line| line.target == own)?;
        value_on(target, &line.points, at)
    }
}
