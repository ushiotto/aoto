//! トラックが、いま何を鳴らし、何を待っているか ([`Course`])。スロットの表示も、音の出所も、線の値も、ここから決まる。

use super::{clip_of, LaunchAction, LaunchRequest, Runtime};
use crate::ids::{ClipId, TrackId};
use crate::project::Project;
use crate::time::Beats;
use crate::{ActiveReport, LaunchReport};

/// トラック 1 つの、エンジンの報告に、まだ当たっていない依頼を重ねたもの ([`Runtime::course`])。
pub(crate) struct Course<'a> {
    /// 鳴っている起動の、クリップと報告。
    pub(crate) active: Option<(ClipId, ActiveReport)>,
    /// 起動が鳴っていないとき、曲を鳴らしているか (でなければ、止めてある)。
    pub(crate) in_song: bool,
    /// 待っている依頼と、起きる拍。
    pub(super) queued: Option<(&'a LaunchRequest, Option<Beats>)>,
}

impl Runtime {
    /// `track` の、いまの出所と、待っているもの。エンジンの報告に、まだ当たっていない依頼を順に重ねる。
    pub(crate) fn course(
        &self,
        project: &Project,
        report: &LaunchReport,
        track: TrackId,
    ) -> Course<'_> {
        let requests = self.requests_of(track);
        let lane = report.lanes.iter().find(|lane| lane.track == track);
        let find = |launch: u64| {
            let entry = requests.iter().find(|entry| entry.launch == launch)?;
            (entry.action != LaunchAction::Cancelled).then_some(entry)
        };
        // 移った先が鳴っているなら、依頼のクリップが消えていても続く。移った先が消えたなら、エンジンが受け取れば止まる。
        let sounding = |active: ActiveReport| match active.moved {
            None => clip_of(find(active.launch)?),
            Some(clip) => self.sounds_at(project, report, track, clip).then_some(clip),
        };
        let active = lane.and_then(|lane| lane.active);
        let mut course = Course {
            active: active.and_then(|active| Some((sounding(active)?, active))),
            in_song: report.song_on(track).is_some(),
            queued: lane
                .and_then(|lane| lane.queued)
                .and_then(|(launch, target)| Some((find(launch)?, Some(target)))),
        };
        for entry in requests
            .iter()
            .filter(|entry| entry.launch > report.applied)
        {
            match entry.action {
                // 待たない依頼も、エンジンが受け取るまでは鳴っていない。
                LaunchAction::Start { .. } | LaunchAction::Stop | LaunchAction::Return => {
                    course.queued = Some((entry, None));
                }
                LaunchAction::Withdraw { launch } => {
                    if course.queued.is_some_and(|own| own.0.launch == launch) {
                        course.queued = None;
                    } else if course.active.is_some_and(|own| own.1.launch == launch) {
                        course.queued = Some((entry, None));
                    }
                }
                LaunchAction::Cancelled => course.queued = None,
                LaunchAction::Cut => {
                    course = Course {
                        active: None,
                        in_song: true,
                        queued: None,
                    };
                }
            }
        }
        course
    }
}
