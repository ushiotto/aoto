//! 1 度に取り込んだ、いくつもの音の行き先。
//!
//! 決まりは、1 つのとき ([`crate::imports`]) と同じ: 写す前に、いまの文書のもの (ID) に決めて確かめ、写しているあいだに
//! どれか 1 つでも入れられなくなったら、何も入れずにやめる。確定は 1 つの編集で、Undo 1 回ですべて戻る。

use aoto_core::{AssetSource, Command, Project, SceneId, TrackId, MAX_ASSETS, MAX_PADS_PER_TRACK};
use aoto_ipc::{Imported, SeveralOrder, Spread, MAX_FILES_AT_ONCE};

use crate::imports::Playing;
use crate::jobs::Stopped;
use crate::Error;

/// いくつもの音を取り込めない理由。どれも、何も読まず、何も変えていない。
#[derive(Debug, thiserror::Error)]
pub enum SeveralError {
    #[error("there is no file to import: name at least one")]
    NoFiles,
    #[error("{found} files are more than aoto imports at once ({MAX_FILES_AT_ONCE}). Nothing was imported: import them in parts")]
    TooMany { found: usize },
    #[error("the project holds {held} audio files, and at most {MAX_ASSETS} fit, so there is no room for {found} more. Nothing was imported")]
    ProjectFull { found: usize, held: usize },
    #[error(
        "{found} files need {found} empty slots from that scene down, and the track has {free}: {} more scene(s) are missing (scene-add). \
         Nothing was imported", found - free
    )]
    TooFewSlots { found: usize, free: usize },
    #[error(
        "{found} files need {found} free notes from that note up, and there is room for {free} \
         (a track holds at most {MAX_PADS_PER_TRACK} pads, and the last note is 127). Nothing was imported"
    )]
    TooFewPads { found: usize, free: usize },
}

/// 入れるところ。スロットとノートは、ファイルの順。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Landings {
    /// 参照を足すだけ。数は、ファイルの数。
    Assets(usize),
    Slots(TrackId, Vec<SceneId>),
    /// 頼まれたときの音源のままなら。
    Pads(TrackId, Vec<u8>, Option<Playing>),
}

impl Landings {
    /// `order` の行き先を、`project` のものに決める。
    pub(crate) fn of(project: &Project, order: &SeveralOrder) -> Result<Self, Error> {
        let found = order.files.len();
        if found == 0 {
            return Err(SeveralError::NoFiles.into());
        }
        if found > MAX_FILES_AT_ONCE {
            return Err(SeveralError::TooMany { found }.into());
        }
        let held = project.assets.len();
        if held + found > MAX_ASSETS {
            return Err(SeveralError::ProjectFull { found, held }.into());
        }
        Ok(match order.into {
            None => Self::Assets(found),
            Some(Spread::Slots { track, scene }) => {
                let first = project.scene_id(scene)?;
                let track = project.audio_track(track)?;
                let below = project.scenes.iter().map(|scene| scene.id);
                let below = below.skip_while(|id| *id != first);
                let empty = |id: &SceneId| {
                    let slot = project.empty_audio_slot(track.into(), (*id).into());
                    slot.is_ok()
                };
                let mut scenes: Vec<_> = below.filter(empty).collect();
                let free = scenes.len();
                if free < found {
                    return Err(SeveralError::TooFewSlots { found, free }.into());
                }
                scenes.truncate(found);
                Self::Slots(track, scenes)
            }
            Some(Spread::Pads { track, note }) => {
                let track = project.sampler_track(track)?;
                let free = |note: &u8| project.track_for_new_pad(track.into(), *note).is_ok();
                let mut notes: Vec<_> = (note..=127).filter(free).collect();
                notes.truncate(room_for_pads(project, track));
                let free = notes.len();
                if free < found {
                    return Err(SeveralError::TooFewPads { found, free }.into());
                }
                notes.truncate(found);
                Self::Pads(track, notes, Playing::of(project, track))
            }
        })
    }

    /// 入れるのに要る、新しい ID の数。
    pub(crate) fn new_ids(&self) -> usize {
        match self {
            Self::Assets(found) => *found,
            Self::Slots(_, scenes) => scenes.len() * 2,
            Self::Pads(_, notes, _) => notes.len() * 2,
        }
    }

    /// 頼まれたあとの編集で、どれかが入れられなくなったなら、その理由。
    pub(crate) fn overtaken(&self, project: &Project) -> Option<Stopped> {
        match self {
            Self::Assets(_) => None,
            Self::Slots(track, scenes) => {
                let empty = |scene: &SceneId| {
                    let slot = project.empty_audio_slot((*track).into(), (*scene).into());
                    slot.is_ok()
                };
                (!scenes.iter().all(empty)).then_some(Stopped::SlotLost)
            }
            Self::Pads(track, notes, playing) => {
                if project.sampler_track((*track).into()).is_err() {
                    return Some(Stopped::TrackLost);
                }
                if Playing::of(project, *track) != *playing {
                    return Some(Stopped::SamplerChanged);
                }
                let free = |note: &u8| project.track_for_new_pad((*track).into(), *note).is_ok();
                let fits = notes.len() <= room_for_pads(project, *track);
                (!fits || !notes.iter().all(free)).then_some(Stopped::PadTaken)
            }
        }
    }

    /// `sources` を足して、行き先に入れる編集。1 つのまとまりとして実行する。
    pub(crate) fn commands(
        &self,
        project: &Project,
        sources: Vec<AssetSource>,
    ) -> Result<Vec<Command>, Error> {
        let (found, held) = (sources.len(), project.assets.len());
        if held + found > MAX_ASSETS {
            return Err(SeveralError::ProjectFull { found, held }.into());
        }
        let mut commands = Vec::with_capacity(found * 2);
        for (index, source) in sources.into_iter().enumerate() {
            commands.push(Command::AssetAdd {
                source: Box::new(source),
            });
            let asset = (held + index + 1).into();
            match self {
                Self::Assets(_) => {}
                Self::Slots(track, scenes) => {
                    commands.extend(scenes.get(index).map(|scene| Command::ClipSetAudio {
                        track: (*track).into(),
                        scene: (*scene).into(),
                        asset,
                        name: None,
                    }));
                }
                Self::Pads(track, notes, _) => {
                    commands.extend(notes.get(index).map(|note| Command::PadAdd {
                        track: (*track).into(),
                        note: *note,
                        asset: Some(asset),
                        low: None,
                        high: None,
                        name: None,
                    }));
                }
            }
        }
        Ok(commands)
    }

    /// 入れ終えた `project` での、取り込んだものと、入れたところ (ファイルの順)。[`commands`](Self::commands) を実行した、
    /// すぐあとの曲で呼ぶ。
    pub(crate) fn landed(&self, project: &Project) -> Vec<Imported> {
        let found = match self {
            Self::Assets(found) => *found,
            Self::Slots(_, scenes) => scenes.len(),
            Self::Pads(_, notes, _) => notes.len(),
        };
        let first = project.assets.len().saturating_sub(found);
        let assets = project.assets.iter().skip(first).enumerate();
        let track = match self {
            Self::Assets(_) => None,
            Self::Slots(track, _) | Self::Pads(track, ..) => Some(*track),
        };
        let own = project.tracks.iter().find(|own| Some(own.id) == track);
        let landed = assets.map(|(index, asset)| Imported {
            asset: asset.id,
            track,
            scene: match self {
                Self::Slots(_, scenes) => scenes.get(index).copied(),
                Self::Assets(_) | Self::Pads(..) => None,
            },
            pad: match self {
                Self::Pads(_, notes, _) => {
                    let pads = own.map_or(&[][..], |own| &own.pads);
                    let pad = pads.iter().find(|pad| Some(&pad.note) == notes.get(index));
                    pad.map(|pad| pad.id)
                }
                Self::Assets(_) | Self::Slots(..) => None,
            },
            slices: None,
        });
        landed.collect()
    }
}

/// `track` に足せるパッドの数。
fn room_for_pads(project: &Project, track: TrackId) -> usize {
    let own = project.tracks.iter().find(|own| own.id == track);
    MAX_PADS_PER_TRACK.saturating_sub(own.map_or(0, |own| own.pads.len()))
}
