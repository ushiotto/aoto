//! 手で上書きしたエンベロープ。
//!
//! エンベロープが動かしている値を、だれかが手で変えたら (画面・CLI・割り当てたつまみ。どれも同じ編集のコマンド)、その値は手のものになる:
//! つまみの値がすぐに鳴り、エンベロープは、その**起動**のあいだ、その先を動かさない。エンベロープそのものは変わらない。
//!
//! 上書きは再生の状態 ([`crate::Runtime`]) で、プロジェクトにもファイルにも Undo にも入らない。世代 (どの起動のあいだか。曲なら、どの戻りのあいだか) を持つので、
//! 次の起動は、制御側が何も知らなくても、始まったフレームからエンベロープのとおりに鳴る。終わるのは次のどれか:
//!
//! - [`crate::Command::EnvelopeResume`] で戻した。
//! - そのトラックで、次の起動が始まった (フォローアクションで移っただけなら、起動は同じなので、続く)。
//! - そのトラックを、曲に戻した ([`crate::Command::ArrangeReturn`])。もう曲を鳴らしていても、終わる。
//! - 上書きした先か、トラックか、その先を動かすエンベロープが、どのクリップからもなくなった。
//! - 別の文書になった。
//!
//! 曲を鳴らしているトラックでは、配置のどれか 1 つにでもエンベロープのある先が、上書きになる: 配置の境をまたいで、すき間でも、次の配置でも
//! 続く。いま鳴っている配置のものかは問わない (すき間で触った値を、次の配置が取り返さない)。曲の時間の線 ([`crate::Track::lines`]) も
//! 同じで、こちらは、曲が止まっていても動かしているので、止まっているあいだに触っても、上書きになる。
//!
//! リターンとグループは、曲から離れない (世代は、いつも 0)。だから、そこの上書きは、すべてのトラックを曲に戻したときに終わる。
//! 鳴っているものは何も変わらないので、境界を待たない。
//!
//! 起動が終わっても、その音は、まだトラックの中にある: 値を使うところは、音と同じだけ遅れて読む (先読みするデバイスのぶん)。だから、
//! 終わった上書きは、先ごとに最後の 1 つを、エンジンにだけ渡し続ける ([`crate::Runtime::hands`])。
//!
//! Undo / Redo は、つまみの値を戻すだけで、上書きを始めも終えもしない: 手が触ったのではない。

use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError};
use crate::ids::{ClipId, Host, HostRef, MacroId, ParamHome, TrackId};
use crate::launch::ClipOrigin;
use crate::macros::MacroTarget;
use crate::mixer::MixParam;
use crate::opened::mover;
use crate::parameters::ParamValue;
use crate::project::{Clip, Project};
use crate::runtime::LaunchReport;
use crate::target::{Automated, EnvelopeTarget, LineTargetRef};
use crate::value_error::ValueError;

/// 手で上書きした値 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Override {
    pub track: Host<TrackId>,
    pub target: Automated,
    /// どの起動のあいだか ([`crate::LaunchRequest::launch`])。曲なら、曲に戻した依頼のもの (1 度も離れていなければ 0)。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub launch: u64,
}

/// エンベロープに戻すもの。先は、トラックがなければ決まらない。マスターにも、曲の線がある ([`crate::Master::lines`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResumeScope {
    /// すべてのトラックの、すべての値。
    All,
    /// トラック 1 つの、すべての値。
    Track { track: HostRef },
    /// 値 1 つ。
    Value {
        track: HostRef,
        target: LineTargetRef,
    },
}

/// `target` を線に戻すときに、手から離すもの。手がマクロを回すと先をまとめて取るので、戻すのもまとめて。
pub(crate) fn held_by(
    project: &Project,
    track: HostRef,
    target: LineTargetRef,
) -> Result<Vec<Automated>, CommandError> {
    Ok(match target.straight() {
        Ok(own) => vec![project.line_target(track, own)?],
        Err(own) => {
            let own = project.find_macro(track, own)?;
            own.targets.iter().map(MacroTarget::place).collect()
        }
    })
}

/// CLI での書き方: 続く引数を、書いたところまで (`envelope-resume [TRACK [TARGET]]`)。
#[cfg(feature = "cli")]
mod cli {
    use clap::{ArgMatches, Args, Command, Error, FromArgMatches};

    use super::{HostRef, LineTargetRef, ResumeScope};

    #[derive(Args)]
    struct Words {
        /// 戻すトラック (master でマスター)
        track: Option<HostRef>,
        /// 値 1 つだけを戻すなら、その先 (envelope-set と同じ書き方)
        target: Option<LineTargetRef>,
    }

    impl FromArgMatches for ResumeScope {
        fn from_arg_matches(matches: &ArgMatches) -> Result<Self, Error> {
            // 位置で決まる引数なので、先だけを書くことはできない。
            Words::from_arg_matches(matches).map(|Words { track, target }| match (track, target) {
                (None, _) => Self::All,
                (Some(track), None) => Self::Track { track },
                (Some(track), Some(target)) => Self::Value { track, target },
            })
        }

        fn update_from_arg_matches(&mut self, matches: &ArgMatches) -> Result<(), Error> {
            *self = Self::from_arg_matches(matches)?;
            Ok(())
        }
    }

    impl Args for ResumeScope {
        fn augment_args(command: Command) -> Command {
            Words::augment_args(command)
        }

        fn augment_args_for_update(command: Command) -> Command {
            Words::augment_args_for_update(command)
        }
    }
}

/// トラックでいま鳴っているもの (エンジンの報告から)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sounding {
    pub track: TrackId,
    /// 起動の世代。
    pub launch: u64,
    pub clip: ClipId,
    /// クリップの頭。
    pub origin: ClipOrigin,
}

/// 手が触る値と、その前の値。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hand {
    /// 並びの何番めのコマンドか (0 始まり)。
    pub command: usize,
    pub track: Host<TrackId>,
    pub target: Automated,
    pub before: ParamValue,
    /// 動かしたか。まとめて送られた編集で、値が前と同じものは、偽 (途中で動いて、戻ったのかもしれない)。
    pub moved: bool,
    /// マクロで回したなら、どのマクロのどの先か。手の動き (`HandMove`) の値は、マクロの位置。
    pub through: Option<Through>,
}

/// マクロを通して回したところ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Through {
    pub r#macro: MacroId,
    /// 回す前の、マクロの位置。
    pub before: f32,
    pub target: MacroTarget,
}

impl Hand {
    /// 手の動きの値 `value` にしたときの、先の値。マクロなら、`value` はつまみの位置。
    ///
    /// # Errors
    ///
    /// そのつまみが取れない値のとき。
    pub fn reached(&self, value: ParamValue) -> Result<ParamValue, CommandError> {
        let Some(through) = self.through else {
            return self.target.accept(value);
        };
        let share = macro_share(value)?;
        self.target
            .accept(ParamValue::Number(through.target.at(share)))
    }

    /// `project` での値が、触る前と違うか。
    pub(crate) fn moved_in(&self, project: &Project) -> bool {
        project.stored(self.track, self.target) != Some(self.before)
    }
}

/// 手の動きの値 `value` を、マクロの位置として読む。
///
/// # Errors
///
/// 0 から 1 の数ではないとき。
pub(crate) fn macro_share(value: ParamValue) -> Result<f32, CommandError> {
    match value {
        ParamValue::Number(share) if (0.0..=1.0).contains(&share) => Ok(share),
        _ => Err(ValueError::MacroShare { found: value }.into()),
    }
}

/// `command` が書く、エンベロープの先になる値。マクロなら、先の数だけある。`project` は、`command` の前のもの。
pub(crate) fn hands_of(project: &Project, index: usize, command: &Command) -> Vec<Hand> {
    let Command::MacroSet { track, r#macro, .. } = *command else {
        return hand_of(project, index, command).into_iter().collect();
    };
    let (Ok(own), Ok(host)) = (project.find_macro(track, r#macro), project.chain(track)) else {
        return Vec::new();
    };
    let hand = |through: &MacroTarget| {
        let target = Automated::DeviceParam {
            device: through.device,
            param: through.param,
        };
        Some(Hand {
            command: index,
            track: host.id,
            target,
            before: project.stored(host.id, target)?,
            moved: true,
            through: Some(Through {
                r#macro: own.id,
                before: own.value,
                target: *through,
            }),
        })
    };
    own.targets.iter().filter_map(hand).collect()
}

fn hand_of(project: &Project, index: usize, command: &Command) -> Option<Hand> {
    let (track, target) = match *command {
        Command::DeviceSetParam {
            track,
            device: ParamHome::Device(device),
            param,
            ..
        } => (track, EnvelopeTarget::DeviceParam { device, param }),
        Command::TrackSetMix { track, param, .. } => {
            (Host::Track(track), EnvelopeTarget::TrackMix { param })
        }
        Command::MasterSetVolume { .. } => {
            let param = MixParam::VolumeDb;
            (Host::Master, EnvelopeTarget::TrackMix { param })
        }
        Command::SendSet { track, to, .. } => {
            (Host::Track(track), EnvelopeTarget::SendLevel { to })
        }
        _ => return None,
    };
    let target = project.line_target(track, target).ok()?;
    let track = project.chain(track).ok()?.id;
    let before = project.stored(track, target)?;
    Some(Hand {
        command: index,
        track,
        target,
        before,
        moved: true,
        through: None,
    })
}

/// 手が `hands` を動かした。鳴っているクリップのエンベロープか、曲の線が動かしていたものを、上書きにする。曲が動いていなければ
/// (`rolling` が偽)、クリップと配置のエンベロープは、何も動かしていない。
pub(crate) fn take_over(
    overrides: &mut Vec<Override>,
    sounding: &[Sounding],
    song: impl Fn(TrackId) -> Option<u64>,
    project: &Project,
    hands: &[Hand],
    rolling: bool,
) {
    for &Hand { track, target, .. } in hands {
        let drives = |clip: &Clip| {
            let envelope = mover(&clip.envelopes, project.racks_of(track), target);
            envelope.is_some_and(|own| own.sounds_in(clip.length_beats))
        };
        let along = || {
            let lines = project.lines_of(track).unwrap_or_default();
            mover(lines, project.racks_of(track), target).is_some()
        };
        let (launch, by_line) = match track {
            // 曲から離れないので、世代は、いつもはじめのもの ([`settle`])。
            Host::Master => (0, along()),
            Host::Track(id) => {
                let Some(own) = project.tracks.iter().find(|own| own.id == id) else {
                    continue;
                };
                let playing = sounding.iter().find(|own| own.track == id);
                match (playing, song(id)) {
                    (Some(playing), _) => {
                        let mut clips = own.clips.iter().flatten();
                        let clip = clips.find(|clip| clip.id == playing.clip);
                        (playing.launch, rolling && clip.is_some_and(drives))
                    }
                    (None, Some(launch)) => {
                        let placed = || rolling && own.song.iter().any(|own| drives(&own.clip));
                        (launch, along() || placed())
                    }
                    (None, None) => continue,
                }
            }
        };
        let entry = Override {
            track,
            target,
            launch,
        };
        if by_line && !overrides.contains(&entry) {
            overrides.retain(|own| (own.track, own.target) != (entry.track, target));
            overrides.push(entry);
        }
    }
}

/// プロジェクトが変わった: 動かすエンベロープが、そのトラックのどのクリップにも (曲の配置にも、曲の線にも) なくなった先は、上書きするものがない。
pub(crate) fn reconcile(overrides: &mut Vec<Override>, project: &Project) {
    overrides.retain(|own| {
        let lines = project.lines_of(own.track).unwrap_or_default();
        let mut tracks = project.tracks.iter();
        let track = tracks.find(|track| Host::Track(track.id) == own.track);
        let racks = project.racks_of(own.track);
        let by_song = mover(lines, racks, own.target).is_some();
        let by_clip = track.is_some_and(|track| {
            let song = track.song.iter().map(|own| &own.clip);
            let mut clips = track.clips.iter().flatten().chain(song);
            clips.any(|clip| mover(&clip.envelopes, racks, own.target).is_some())
        });
        by_song || by_clip
    });
}

/// エンジンが、報告 `report` のところまで進んだ: 終わった起動の上書きを消して、返す。まだ当たっていない起動のものは残す。
pub(crate) fn settle(overrides: &mut Vec<Override>, report: &LaunchReport) -> Vec<Override> {
    let goes_on = |own: &Override| {
        let sounds = match own.track {
            // マスターは、曲から離れない。
            Host::Master => Some(0),
            Host::Track(track) => {
                let active = report.lanes.iter().find(|lane| lane.track == track);
                let active = active.and_then(|lane| lane.active);
                active.map(|active| active.launch).or(report.song_on(track))
            }
        };
        own.launch > report.applied || sounds == Some(own.launch)
    };
    let (kept, ended) = std::mem::take(overrides).into_iter().partition(goes_on);
    *overrides = kept;
    ended
}
