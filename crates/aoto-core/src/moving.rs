//! 線が、いま動かしている値 ([`Moment::moving`])。MIDI のつまみが、しまってある値ではなく、鳴っている値から始まるために。
//! 画面のつまみと CLI が見せる「鳴っている値」も、ここから。
//!
//! だれが動かすかの決まりは、表示 ([`crate::driven_values`]) や手の上書き ([`crate::overrides`]) と同じ:
//!
//! - 手が上書きしていれば、線は動かしていない。
//! - 起動したクリップが鳴っているトラックでは、そのクリップの線だけ。
//! - 曲を鳴らしているトラックでは、その位置の配置の線が先で、なければ曲の線。リターン・グループ・マスターは、いつも曲。
//! - 止まっているあいだは、曲の線だけ。クリップと配置の線は、何も動かしていない。
//! - 同じところ (クリップ 1 つか、曲) では、先の線があればそれが、なければ、先を回すマクロの線を開いたもの ([`opened_to`])。

use crate::envelope::{around, line_to, order, value_on};
use crate::ids::{ClipId, Host, TrackId};
use crate::launch::ClipOrigin;
use crate::opened::{aims, mover, through_to};
use crate::overrides::Override;
use crate::parameters::ParamValue;
use crate::project::{Clip, Project};
use crate::runtime::{LaunchReport, Runtime};
use crate::target::{Automated, LineTarget};
use crate::time::Beats;
use crate::Envelope;

/// だれの線が動かすかを決める、再生の状態。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Movers {
    /// 起動したクリップが鳴っているトラックと、そのクリップと、頭。
    pub clips: Vec<(TrackId, ClipId, ClipOrigin)>,
    /// 曲を鳴らしていないトラック (起動したクリップが鳴っているものも)。
    pub away: Vec<TrackId>,
    pub overrides: Vec<Override>,
}

impl Movers {
    /// `runtime` は、`report` までを当てたもの ([`crate::Session::runtime_as_of`])。
    #[must_use]
    pub fn of(project: &Project, runtime: &Runtime, report: &LaunchReport) -> Self {
        let tracks = || project.tracks.iter().map(|own| own.id);
        let sounding = tracks().filter_map(|id| runtime.sounding_on(id));
        let clips: Vec<_> = sounding
            .map(|own| (own.track, own.clip, own.origin))
            .collect();
        let away = |id: &TrackId| {
            report.song_on(*id).is_none() || clips.iter().any(|(track, ..)| track == id)
        };
        Self {
            away: tracks().filter(away).collect(),
            clips,
            overrides: runtime.overrides().to_vec(),
        }
    }
}

/// ある瞬間の、文書と再生の状態。
#[derive(Debug, Clone, Copy)]
pub struct Moment<'a> {
    pub project: &'a Project,
    pub movers: &'a Movers,
    /// 曲の上の位置。`movers` と同じときに読んだもの。
    pub song: Beats,
    /// 曲が進んでいるか。
    pub rolling: bool,
}

/// いま効いている線の並び 1 つ: クリップ 1 つのものか、曲のもの。
struct Layer<'a> {
    lines: &'a [Envelope],
    /// クリップと、頭から進んだ長さ。
    clip: Option<(&'a Clip, Beats)>,
}

impl Layer<'_> {
    /// `line` が、鳴るところに点を持つか。
    fn sounds(&self, line: &Envelope) -> bool {
        self.clip
            .is_none_or(|(clip, _)| line.sounds_in(clip.length_beats))
    }
}

impl<'a> Moment<'a> {
    /// `track` の `target` を線が動かしているなら、いまの値。マクロなら、その線の位置。動かしていなければ `None`: しまってある値が、いまの値。
    #[must_use]
    pub fn moving(&self, track: Host<TrackId>, target: LineTarget) -> Option<ParamValue> {
        if self.is_held(track, target) {
            return None;
        }
        let mut layers = self.layers(track).into_iter().flatten();
        layers.find_map(|own| self.read(track, &own, target))
    }

    /// いま線が届いている先 (マクロも) のすべて。並びは、トラックの順、マスターが最後で、同じものは 1 度だけ。手が持っている先も入る:
    /// 手が触っても放しても、並びは替わらない。[`Self::moving`] に値があるのは、どれもこの中。
    #[must_use]
    pub fn lined(&self) -> Vec<(Host<TrackId>, LineTarget)> {
        let tracks = self.project.tracks.iter().map(|own| Host::Track(own.id));
        let mut all = Vec::new();
        for host in tracks.chain([Host::Master]) {
            let racks = self.project.racks_of(host);
            let mut own: Vec<LineTarget> = Vec::new();
            for layer in self.layers(host).into_iter().flatten() {
                for line in layer.lines.iter().filter(|line| layer.sounds(line)) {
                    own.push(line.target);
                }
                // 先の自分の線が鳴らなければ、マクロの線も、その先を動かさない ([`mover`])。
                let straight = aims(layer.lines, racks).map(LineTarget::from);
                let moves = |target: &LineTarget| {
                    let target = target.straight().ok();
                    let line = target.and_then(|own| mover(layer.lines, racks, own));
                    line.is_some_and(|line| layer.sounds(line))
                };
                own.extend(straight.filter(moves));
            }
            own.sort_by_key(|target| order(*target));
            own.dedup();
            all.extend(own.into_iter().map(|target| (host, target)));
        }
        all
    }

    /// 鳴っている配置のクリップ。トラックの順。[`Self::lined`] は、これと、文書と、[`Movers`] のクリップと曲を離れたトラックと、
    /// `rolling` だけで決まる。
    #[must_use]
    pub fn placed(&self) -> Vec<ClipId> {
        let tracks = self.project.tracks.iter().filter(|_| self.rolling);
        let on_the_song = tracks.filter(|own| !self.movers.away.contains(&own.id));
        let placed = on_the_song.filter_map(|own| own.placement_at(self.song));
        placed.map(|own| own.clip.id).collect()
    }

    /// `track` でいま効いている線。勝つものが先。
    fn layers(&self, track: Host<TrackId>) -> [Option<Layer<'a>>; 2] {
        let song = |lines| Layer { lines, clip: None };
        let clip = |clip: &'a Clip, gone| Layer {
            lines: &clip.envelopes,
            clip: Some((clip, gone)),
        };
        let Some(id) = track.track() else {
            return [None, self.project.lines_of(track).map(song)];
        };
        let Some(own) = self.project.tracks.iter().find(|own| own.id == id) else {
            return [None, None];
        };
        let mut launched = self.movers.clips.iter();
        if let Some((_, playing, origin)) = launched.find(|own| own.0 == id) {
            let mut clips = own.clips.iter().flatten().filter(|_| self.rolling);
            let found = clips.find(|clip| clip.id == *playing);
            return [found.map(|own| clip(own, origin.elapsed(self.song))), None];
        }
        if self.movers.away.contains(&id) {
            return [None, None];
        }
        let placed = own.placement_at(self.song).filter(|_| self.rolling);
        let placed = placed.and_then(|own| {
            let gone = self.song.checked_sub(own.start)?;
            Some(clip(&own.clip, own.offset.saturating_add(gone)))
        });
        [placed, Some(song(&own.lines))]
    }

    /// 手が、もう動かしているか。マクロは、先をどれも手が持っているとき (線は、もう何も動かさない)。
    fn is_held(&self, track: Host<TrackId>, target: LineTarget) -> bool {
        let held = |target: Automated| {
            let mut overrides = self.movers.overrides.iter();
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

    /// `layer` の線が `target` にする、いまの値。
    fn read(
        &self,
        track: Host<TrackId>,
        layer: &Layer<'_>,
        target: LineTarget,
    ) -> Option<ParamValue> {
        let racks = self.project.racks_of(track);
        let line = match target.straight() {
            Ok(own) => mover(layer.lines, racks, own),
            Err(_) => line_to(layer.lines, target),
        };
        let line = line.filter(|own| layer.sounds(own))?;
        let at = layer.clip.map_or(self.song, |(clip, gone)| {
            Beats::from_ticks(gone.ticks() % clip.period().ticks())
        });
        // 先の値に直すのは、いまのところを決める点だけ: 1 秒に何度も読む。
        let near = around(&line.points, at);
        if line.target == target {
            return value_on(target, near, at);
        }
        let near = through_to(racks, target.straight().ok()?, near);
        value_on(target, &near, at)
    }
}
