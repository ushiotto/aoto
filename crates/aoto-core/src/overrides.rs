//! 手で上書きしたエンベロープ。
//!
//! エンベロープが動かしている値を、だれかが手で変えたら (画面・CLI・割り当てたつまみ。どれも同じ編集のコマンド)、その値は手のものになる:
//! つまみの値がすぐに鳴り、エンベロープは、その**起動**のあいだ、その先を動かさない。エンベロープそのものは変わらない。
//!
//! 上書きは再生の状態 ([`crate::Runtime`]) で、プロジェクトにもファイルにも Undo にも入らない。世代 (どの起動のあいだか) を持つので、
//! 次の起動は、制御側が何も知らなくても、始まったフレームからエンベロープのとおりに鳴る。終わるのは次のどれか:
//!
//! - [`crate::Command::EnvelopeResume`] で戻した。
//! - そのトラックで、次の起動が始まった (フォローアクションで移っただけなら、起動は同じなので、続く)。
//! - 上書きした先か、トラックか、その先を動かすエンベロープが、どのクリップからもなくなった。
//! - 別の文書になった。
//!
//! Undo / Redo は、つまみの値を戻すだけで、上書きを始めも終えもしない: 手が触ったのではない。

use serde::{Deserialize, Serialize};

use crate::command::Command;
use crate::envelope::{Automated, EnvelopeTarget};
use crate::ids::{ClipId, Host, TrackId};
use crate::project::Project;
use crate::runtime::LaunchReport;

/// 手で上書きした値 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Override {
    pub track: TrackId,
    pub target: Automated,
    /// どの起動のあいだか ([`crate::LaunchRequest::launch`])。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub launch: u64,
}

/// トラックでいま鳴っているもの (エンジンの報告から)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sounding {
    pub(crate) track: TrackId,
    pub(crate) launch: u64,
    pub(crate) clip: ClipId,
}

/// `command` が手で動かした値。エンベロープの先になる値の書き換えでなければ `None`。`project` は、`command` のあとのもの。
pub(crate) fn hand_of(project: &Project, command: &Command) -> Option<(TrackId, Automated)> {
    let (track, target) = match *command {
        Command::DeviceSetParam {
            track: Host::Track(track),
            device,
            param,
            ..
        } => (track, EnvelopeTarget::DeviceParam { device, param }),
        Command::TrackSetMix { track, param, .. } => (track, EnvelopeTarget::TrackMix { param }),
        Command::SendSet { track, to, .. } => (track, EnvelopeTarget::SendLevel { to }),
        _ => return None,
    };
    let target = project.envelope_target(track, target).ok()?;
    Some((project.track(track).ok()?.id, target))
}

/// 手が `hands` を動かした。鳴っているクリップのエンベロープが動かしていたものを、上書きにする。
pub(crate) fn take_over(
    overrides: &mut Vec<Override>,
    sounding: &[Sounding],
    project: &Project,
    hands: &[(TrackId, Automated)],
) {
    for &(track, target) in hands {
        let Some(playing) = sounding.iter().find(|own| own.track == track) else {
            continue;
        };
        let own = project.tracks.iter().find(|own| own.id == track);
        let mut clips = own.into_iter().flat_map(|own| own.clips.iter().flatten());
        let clip = clips.find(|clip| clip.id == playing.clip);
        let driven = clip.is_some_and(|clip| {
            let envelope = clip.envelope(target);
            envelope.is_some_and(|own| own.sounds_in(clip.length_beats))
        });
        let entry = Override {
            track,
            target,
            launch: playing.launch,
        };
        if driven && !overrides.contains(&entry) {
            overrides.retain(|own| (own.track, own.target) != (track, target));
            overrides.push(entry);
        }
    }
}

/// プロジェクトが変わった: 動かすエンベロープが、そのトラックのどのクリップにもなくなった先は、上書きするものがない。
pub(crate) fn reconcile(overrides: &mut Vec<Override>, project: &Project) {
    overrides.retain(|own| {
        let track = project.tracks.iter().find(|track| track.id == own.track);
        track.is_some_and(|track| {
            let mut clips = track.clips.iter().flatten();
            clips.any(|clip| clip.envelope(own.target).is_some())
        })
    });
}

/// エンジンが、報告 `report` のところまで進んだ: 終わった起動の上書きを消す。まだ当たっていない起動のものは残す。
pub(crate) fn settle(overrides: &mut Vec<Override>, report: &LaunchReport) {
    overrides.retain(|own| {
        let mut lanes = report.lanes.iter().filter(|lane| lane.track == own.track);
        let sounds = |launch| launch == own.launch;
        own.launch > report.applied
            || lanes.any(|lane| lane.active.is_some_and(|active| sounds(active.launch)))
    });
}
