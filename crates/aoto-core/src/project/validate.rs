//! ファイルから読んだプロジェクトの検査と、どこが悪いかの言い方。

use serde::{Deserialize, Serialize};

use crate::assets::{asset_uses, check_asset_count, dangling};
use crate::command::CommandError;
use crate::devices::{check_chain, check_histories, ChainError};
use crate::envelope::{check_envelopes, check_song_lines, check_targets};
use crate::ids::{Host, SceneId};
use crate::lfo::check_lfos;
use crate::mixer::MixParam;
use crate::pads::{check_pad_chains, check_pads};
use crate::project::checks::{check_length, check_pitch, check_start};
use crate::project::{
    check_clip_length, check_follows, check_note_count, check_tempo, check_track_count,
    check_velocity, Clip, Project, Track,
};
use crate::racks::check_racks;
use crate::signatures::check_list;
use crate::song::{check_placement_count, check_song};
use crate::tempos;
use std::collections::BTreeSet;

impl Project {
    /// コマンドだけで作れる状態かどうかを検査する。ファイルのように、コマンドを通らずに
    /// 入ってきたプロジェクトは、使う前に必ずこれを通す。
    /// 値の範囲はコマンドと同じ `check_*` で判定する。
    ///
    /// # Errors
    ///
    /// コマンドが断る値、シーン数と合わないスロット、
    /// 上限を超えるトラック数・ノート数、2 度使われている ID があるとき。最初に見つけた 1 つを、場所つきで返す。
    pub fn validate(&self) -> Result<(), InvalidProject> {
        let whole = Location::Project;
        located(whole, &self.tempo, check_tempo(self.tempo))?;
        located(whole, &"transport", self.transport.check())?;
        tempos::check_list(&self.tempos).map_err(|problem| InvalidProject {
            location: whole,
            problem,
        })?;
        check_list(&self.signatures).map_err(|problem| InvalidProject {
            location: whole,
            problem,
        })?;
        let volume = MixParam::VolumeDb.check(self.master.volume_db);
        volume.map_err(|error| InvalidProject {
            location: whole,
            problem: format!("master: {error}"),
        })?;
        check_chain(false, &self.master.devices).map_err(|(device, problem)| InvalidProject {
            location: Location::Device {
                track: Host::Master,
                device,
            },
            problem,
        })?;
        for ((host, devices), (_, racks)) in self.chains().zip(self.racks()) {
            check_racks(devices, racks).map_err(|error| InvalidProject {
                location: Location::of(host),
                problem: error.to_string(),
            })?;
        }
        self.master.check_lines().map_err(|error| InvalidProject {
            location: whole,
            problem: format!("master: the envelopes along the song: {error}"),
        })?;
        (self.master.check_lfos()).map_err(|(lfo, error)| InvalidProject {
            location: whole,
            problem: format!("master: LFO {lfo}: {error}"),
        })?;
        let count = self.tracks.len();
        located(whole, &count, check_track_count(count))?;
        let count = self.placements();
        located(whole, &count, check_placement_count(count))?;
        self.check_scene_follows()
            .map_err(|(scene, problem)| InvalidProject {
                location: whole,
                problem: format!("scene {scene}: {problem}"),
            })?;
        for (index, track) in self.tracks.iter().enumerate() {
            self.validate_track(index + 1, track)?;
        }
        self.check_routing()
            .map_err(|(host, error)| InvalidProject {
                location: Location::of(host),
                problem: error.to_string(),
            })?;
        self.check_histories()
            .map_err(|(host, error)| InvalidProject {
                location: Location::of(host),
                problem: error.to_string(),
            })?;
        let count = self.assets.len();
        located(whole, &count, check_asset_count(count))?;
        for (index, asset) in self.assets.iter().enumerate() {
            let here = Location::Asset(index + 1);
            located(here, &asset.source.content, asset.source.check())?;
        }
        if let Some((id, location)) = dangling(&self.assets, &asset_uses(self)) {
            return Err(InvalidProject {
                location,
                problem: format!("it uses asset {id}, which does not exist"),
            });
        }
        for (track, chain) in self.chains() {
            for (device, found) in (1..).zip(chain) {
                for (slot, id) in found.settings.assets() {
                    let asset = self.assets.iter().find(|own| own.id == id);
                    let taken = asset.map_or(Ok(()), |own| slot.takes(&own.source));
                    located(
                        Location::Device { track, device },
                        &id,
                        taken.map_err(CommandError::from),
                    )?;
                }
            }
        }
        self.check_mappings()
            .map_err(|(mapping, error)| InvalidProject {
                location: Location::Mapping(mapping),
                problem: error.to_string(),
            })?;
        self.check_note_names()?;
        let mut seen = BTreeSet::new();
        self.for_each_id(|raw, location| {
            if seen.insert(raw) {
                return Ok(());
            }
            Err(InvalidProject {
                location,
                problem: format!(
                    "id {raw} is used more than once, but every track, device, rack, pad, scene, clip, note, asset and mapping needs its own id"
                ),
            })
        })
    }

    /// クリップの中で、2 つのノートが同じ名前 ([`crate::Note::name`]) で鳴らないか: 声を見分けられなくなる。
    fn check_note_names(&self) -> Result<(), InvalidProject> {
        for (number, track) in (1..).zip(&self.tracks) {
            for (spot, clip) in track.spots() {
                if clip.notes().iter().all(|note| note.stem.is_none()) {
                    continue;
                }
                let mut seen = BTreeSet::new();
                for (note, own) in (1..).zip(clip.notes()) {
                    if !seen.insert(own.name()) {
                        return Err(InvalidProject {
                            location: spot.note(number, note),
                            problem: format!(
                                "two notes of the clip are split from note {}",
                                own.name()
                            ),
                        });
                    }
                }
            }
        }
        Ok(())
    }

    /// 長い履歴を持つデバイスが、多すぎないか ([`check_histories`])。
    pub(crate) fn check_histories(&self) -> Result<(), (Host<usize>, ChainError)> {
        check_histories(self.chains())
    }

    fn validate_track(&self, number: usize, track: &Track) -> Result<(), InvalidProject> {
        let here = Location::Track(number);
        let plays = track.role.has_instrument();
        check_chain(plays, &track.devices).map_err(|(device, problem)| InvalidProject {
            location: Location::Device {
                track: Host::Track(number),
                device,
            },
            problem,
        })?;
        check_pads(plays, &track.pads).map_err(|error| InvalidProject {
            location: here,
            problem: error.to_string(),
        })?;
        check_pad_chains(&track.racks, &track.pads).map_err(|error| InvalidProject {
            location: here,
            problem: error.to_string(),
        })?;
        track.strip.check().map_err(|error| InvalidProject {
            location: here,
            problem: error.to_string(),
        })?;
        track
            .check_role(self.scenes.len())
            .map_err(|problem| InvalidProject {
                location: here,
                problem,
            })?;
        for (spot, clip) in track.spots() {
            validate_clip(number, spot, clip)?;
        }
        check_song(track).map_err(|(placement, problem)| InvalidProject {
            location: Location::Placement {
                track: number,
                placement,
            },
            problem,
        })?;
        check_follows(track).map_err(|(scene, problem)| InvalidProject {
            location: Location::Slot {
                track: number,
                scene,
            },
            problem,
        })?;
        check_targets(track).map_err(|(spot, error)| InvalidProject {
            location: spot.on(number),
            problem: error.to_string(),
        })?;
        check_song_lines(track).map_err(|error| InvalidProject {
            location: here,
            problem: format!("the envelopes along the song: {error}"),
        })?;
        check_lfos(track).map_err(|(lfo, error)| InvalidProject {
            location: here,
            problem: format!("LFO {lfo}: {error}"),
        })
    }

    /// シーンのフォローアクションが、どれも範囲の中の値で、いまあるシーンだけを名指ししているか。通らなければ、どのシーンの何が
    /// おかしいか。
    pub(crate) fn check_scene_follows(&self) -> Result<(), (SceneId, String)> {
        for own in &self.scenes {
            let Some(follow) = own.follow else { continue };
            follow
                .check()
                .map_err(|error| (own.id, error.to_string()))?;
            let here = |id| self.scenes.iter().any(|scene| scene.id == id);
            if let Some(target) = follow.targets().find(|target| !here(*target)) {
                return Err((
                    own.id,
                    format!("its follow action starts scene {target}, which does not exist"),
                ));
            }
        }
        Ok(())
    }
}

/// プロジェクトの中の場所。番号は 1 始まり。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", content = "of", rename_all = "snake_case")]
pub enum Location {
    Project,
    Asset(usize),
    Mapping(usize),
    Track(usize),
    Master,
    /// デバイス。`track` は、チェーンの持ち主。
    Device {
        track: Host<usize>,
        device: usize,
    },
    /// ドラムのパッド (ノートの順の番号)。
    Pad {
        track: usize,
        pad: usize,
    },
    Slot {
        track: usize,
        scene: usize,
    },
    Note {
        track: usize,
        scene: usize,
        note: usize,
    },
    /// 曲の上の配置 (始まりの順の番号)。
    Placement {
        track: usize,
        placement: usize,
    },
    PlacedNote {
        track: usize,
        placement: usize,
        note: usize,
    },
}

/// トラックの中のクリップの場所。番号は 1 始まり。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spot {
    Scene(usize),
    Placement(usize),
}

impl Spot {
    pub(super) const fn on(self, track: usize) -> Location {
        match self {
            Self::Scene(scene) => Location::Slot { track, scene },
            Self::Placement(placement) => Location::Placement { track, placement },
        }
    }

    pub(super) const fn note(self, track: usize, note: usize) -> Location {
        match self {
            Self::Scene(scene) => Location::Note { track, scene, note },
            Self::Placement(placement) => Location::PlacedNote {
                track,
                placement,
                note,
            },
        }
    }
}

impl std::fmt::Display for Spot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scene(scene) => write!(f, "scene {scene}"),
            Self::Placement(placement) => write!(f, "placement {placement}"),
        }
    }
}

impl Location {
    pub(super) const fn of(host: Host<usize>) -> Self {
        match host {
            Host::Master => Self::Master,
            Host::Track(track) => Self::Track(track),
        }
    }
}

impl std::fmt::Display for Location {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Project => write!(f, "whole project"),
            Self::Asset(asset) => write!(f, "asset {asset}"),
            Self::Mapping(mapping) => write!(f, "MIDI mapping {mapping}"),
            Self::Track(track) => write!(f, "track {track}"),
            Self::Master => f.write_str("master"),
            Self::Device {
                track: Host::Master,
                device,
            } => write!(f, "master / device {device}"),
            Self::Device {
                track: Host::Track(track),
                device,
            } => write!(f, "track {track} / device {device}"),
            Self::Pad { track, pad } => write!(f, "track {track} / pad {pad}"),
            Self::Slot { track, scene } => write!(f, "track {track} / scene {scene}"),
            Self::Note { track, scene, note } => {
                write!(f, "track {track} / scene {scene} / note {note}")
            }
            Self::Placement { track, placement } => {
                write!(f, "track {track} / placement {placement}")
            }
            Self::PlacedNote {
                track,
                placement,
                note,
            } => write!(f, "track {track} / placement {placement} / note {note}"),
        }
    }
}

/// [`Project::validate`] が見つけた、コマンドでは作れない状態。どこの何がおかしいかを持つ。
#[derive(Debug, Clone, PartialEq)]
pub struct InvalidProject {
    pub location: Location,
    pub problem: String,
}

impl std::error::Error for InvalidProject {}

impl std::fmt::Display for InvalidProject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.location {
            Location::Project => write!(f, "{}", self.problem),
            location => write!(f, "{location}: {}", self.problem),
        }
    }
}

/// `check_*` の結果に、場所と実際の値を添える。
fn located(
    location: Location,
    found: &dyn std::fmt::Display,
    result: Result<(), CommandError>,
) -> Result<(), InvalidProject> {
    result.map_err(|e| InvalidProject {
        location,
        problem: format!("{e} (found {found})"),
    })
}

fn validate_clip(track: usize, spot: Spot, clip: &Clip) -> Result<(), InvalidProject> {
    let here = spot.on(track);
    located(
        here,
        &clip.length_beats,
        check_clip_length(&clip.content, clip.length_beats),
    )?;
    if let Some(audio) = clip.audio() {
        audio.check().map_err(|error| InvalidProject {
            location: here,
            problem: error.to_string(),
        })?;
    }
    let count = clip.notes().len();
    located(here, &count, check_note_count(count))?;
    for (index, n) in clip.notes().iter().enumerate() {
        let here = spot.note(track, index + 1);
        located(here, &n.pitch, check_pitch(n.pitch))?;
        located(here, &n.velocity, check_velocity(n.velocity))?;
        located(here, &n.start, check_start(n.start, clip.length_beats))?;
        located(here, &n.length, check_length(n.length))?;
    }
    check_envelopes(clip.content.most_beats(), &clip.envelopes).map_err(|error| InvalidProject {
        location: here,
        problem: error.to_string(),
    })
}
