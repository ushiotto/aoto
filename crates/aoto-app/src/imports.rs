//! 取り込んだ音の行き先。
//!
//! 行き先は、写す前に、いまの文書のもの (ID) に決めて確かめる。写しているあいだは、どの依頼のあとにも確かめ直し、入れられなく
//! なったら、そこでやめる ([`Landing::overtaken`])。確定は、参照と行き先を 1 つの編集で足す ([`Landing::commands`]): Undo 1 回で
//! すべて戻り、どれかだけが残ることはない。

use std::path::Path;

use aoto_core::{
    tidy_name, AssetId, AssetSlot, AssetSource, Command, CommandError, DeviceId, Instrument, Pad,
    PadId, Project, SceneId, Session, TrackId, TrackRole,
};
use aoto_ipc::{ImportTarget, Imported, SliceBy};

use crate::jobs::Stopped;
use crate::slices::{check_by, FileSlices};
use crate::Error;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Landing {
    /// 参照を足すだけ。
    Assets,
    Slot(TrackId, SceneId),
    /// このトラックのサンプラーの音。頼まれたときに鳴っていたものを、まだ鳴らしていれば。
    Sampler(TrackId, Option<Playing>),
    /// このトラックの、ウェーブテーブルの表。頼まれたときの音源と表のままなら。
    Table(TrackId, Option<Playing>),
    /// 新しいオーディオトラックの、このシーン。トラックの名前 ([`track_name`]) も。
    NewAudioTrack(SceneId, Option<String>),
    /// このドラムのパッドの音。頼まれたときの音と音源のままなら。
    Pad(TrackId, PadId, Option<Playing>),
    /// このトラックの、このノートの新しいパッド。頼まれたときの音源のままなら。
    NewPad(TrackId, u8, Option<Playing>),
    /// 切り分けた、新しいドラムのトラックの、このシーン。トラックの名前のもと ([`track_name`]) も。
    Sliced(SceneId, SliceBy, Option<String>),
}

/// トラックの音源が鳴らすもの。写しているあいだに替わっていたら、あとから選んだほうを残す。つまみの値は、入れても変わらないので、見ない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Playing {
    device: DeviceId,
    instrument: Instrument,
    sample: Option<AssetId>,
    table: Option<AssetId>,
}

impl Playing {
    /// ドラムのパッド `pad` が鳴らすもの。
    fn of_pad(project: &Project, track: TrackId, pad: &Pad) -> Option<Self> {
        Some(Self {
            sample: pad.sample,
            ..Self::of(project, track)?
        })
    }

    pub(crate) fn of(project: &Project, track: TrackId) -> Option<Self> {
        let track = project.tracks.iter().find(|it| it.id == track)?;
        let source = track.source()?;
        Some(Self {
            device: source.id,
            instrument: track.instrument(),
            sample: source.settings.asset(AssetSlot::Sample),
            table: source.settings.asset(AssetSlot::Table),
        })
    }
}

impl Landing {
    /// ファイル `path` の行き先 `into` を、`project` のものに決める。入れられないなら、その理由。
    pub(crate) fn of(
        project: &Project,
        into: Option<&ImportTarget>,
        path: &Path,
    ) -> Result<Self, Error> {
        Ok(match into {
            None => Self::Assets,
            Some(&ImportTarget::Slot { track, scene }) => {
                let (track, scene) = project.empty_audio_slot(track, scene)?;
                Self::Slot(track, scene)
            }
            Some(&ImportTarget::Sampler { track }) => {
                let track = project.sampler_track(track)?;
                Self::Sampler(track, Playing::of(project, track))
            }
            Some(&ImportTarget::Table { track }) => {
                let track = project.sampler_track(track)?;
                Self::Table(track, Playing::of(project, track))
            }
            Some(&ImportTarget::NewAudioTrack { scene }) => {
                Self::NewAudioTrack(project.scene_for_new_audio_track(scene)?, track_name(path))
            }
            Some(&ImportTarget::Pad { track, pad }) => {
                let (track, pad) = project.find_pad(track, pad)?;
                Self::Pad(track, pad.id, Playing::of_pad(project, track, pad))
            }
            Some(&ImportTarget::NewPad { track, note }) => {
                let track = project.track_for_new_pad(track, note)?;
                Self::NewPad(track, note, Playing::of(project, track))
            }
            Some(ImportTarget::Sliced { scene, by }) => {
                check_by(by)?;
                let scene = project.scene_for_new_instrument_track(*scene)?;
                Self::Sliced(scene, by.clone(), track_name(path))
            }
        })
    }

    /// 音の中の打音の頭が要るか。
    pub(crate) const fn wants_hits(&self) -> bool {
        matches!(self, Self::Sliced(_, SliceBy::Hits, _))
    }

    /// 入れるのに要る、新しい ID の数。切り分ける数は、[`commands`](Self::commands) が確かめる。
    pub(crate) const fn new_ids(&self) -> usize {
        match self {
            Self::Assets
            | Self::Sampler(..)
            | Self::Table(..)
            | Self::Pad(..)
            | Self::Sliced(..) => 1,
            Self::Slot(..) | Self::NewPad(..) => 2,
            Self::NewAudioTrack(..) => 3,
        }
    }

    /// 頼まれたあとの編集で、もう入れられなくなったなら、その理由。
    pub(crate) fn overtaken(&self, project: &Project) -> Option<Stopped> {
        match self {
            Self::Assets => None,
            Self::Slot(track, scene) => {
                let empty = project.empty_audio_slot((*track).into(), (*scene).into());
                empty.is_err().then_some(Stopped::SlotLost)
            }
            Self::Sampler(track, playing) | Self::Table(track, playing) => {
                match project.sampler_track((*track).into()) {
                    Ok(track) if Playing::of(project, track) == *playing => None,
                    Ok(_) => Some(Stopped::SamplerChanged),
                    Err(_) => Some(Stopped::TrackLost),
                }
            }
            Self::NewAudioTrack(scene, _) => {
                no_track_there(project.scene_for_new_audio_track((*scene).into()))
            }
            Self::Sliced(scene, ..) => {
                no_track_there(project.scene_for_new_instrument_track((*scene).into()))
            }
            Self::Pad(track, pad, playing) => {
                match project.find_pad((*track).into(), (*pad).into()) {
                    Ok((track, pad)) if Playing::of_pad(project, track, pad) == *playing => None,
                    Ok(_) => Some(Stopped::SamplerChanged),
                    Err(CommandError::NoSuchTrack(_)) => Some(Stopped::TrackLost),
                    Err(_) => Some(Stopped::PadLost),
                }
            }
            Self::NewPad(track, note, playing) => {
                match project.track_for_new_pad((*track).into(), *note) {
                    Ok(track) if Playing::of(project, track) == *playing => None,
                    Ok(_) => Some(Stopped::SamplerChanged),
                    Err(CommandError::NoSuchTrack(_)) => Some(Stopped::TrackLost),
                    Err(_) => Some(Stopped::PadTaken),
                }
            }
        }
    }

    /// 入れ終えた `project` での、取り込んだものと、入れたところ。[`commands`](Self::commands) を実行した、すぐあとの曲で呼ぶ。
    pub(crate) fn landed(&self, project: &Project) -> Option<Imported> {
        let made = project.tracks.last();
        let sliced = made.filter(|_| matches!(self, Self::Sliced(..)));
        let asset = match sliced {
            // もうあった参照を使ったかもしれない。
            Some(track) => track.pads.first()?.sample?,
            None => project.assets.last()?.id,
        };
        let (track, scene) = match self {
            Self::Assets => (None, None),
            Self::Slot(track, scene) => (Some(*track), Some(*scene)),
            Self::Sampler(track, _)
            | Self::Table(track, _)
            | Self::Pad(track, ..)
            | Self::NewPad(track, ..) => (Some(*track), None),
            Self::NewAudioTrack(scene, _) | Self::Sliced(scene, ..) => {
                (Some(made?.id), Some(*scene))
            }
        };
        let pad = match self {
            Self::Pad(_, pad, _) => Some(*pad),
            Self::NewPad(track, note, _) => {
                let track = project.tracks.iter().find(|own| own.id == *track)?;
                // 足すときに、そのノートの強さはすべて空いていた。
                track
                    .pads
                    .iter()
                    .find(|pad| pad.note == *note)
                    .map(|pad| pad.id)
            }
            Self::Assets
            | Self::Slot(..)
            | Self::Sampler(..)
            | Self::Table(..)
            | Self::NewAudioTrack(..)
            | Self::Sliced(..) => None,
        };
        Some(Imported {
            asset,
            track,
            scene,
            pad,
            slices: sliced.map(|track| track.pads.len()),
        })
    }

    /// `source` を足して、行き先に入れる編集。1 つのまとまりとして実行する。`hits` は、音の中の打音の頭
    /// ([`wants_hits`](Self::wants_hits) のとき)。
    pub(crate) fn commands(
        self,
        session: &Session,
        source: AssetSource,
        hits: &[u32],
    ) -> Result<Vec<Command>, Error> {
        let project = session.project();
        let asset = (project.assets.len() + 1).into();
        let clip = |track, scene: SceneId| Command::ClipSetAudio {
            track,
            scene: scene.into(),
            asset,
            name: None,
        };
        let rest = match self {
            Self::Sliced(scene, by, name) => {
                let slices = FileSlices {
                    scene,
                    by: &by,
                    name: name.unwrap_or_else(|| default_name(project)),
                    source,
                    hits,
                };
                return slices.commands(session);
            }
            Self::Assets => Vec::new(),
            Self::Slot(track, scene) => vec![clip(track.into(), scene)],
            Self::Sampler(track, _) => vec![Command::TrackSetSample {
                track: track.into(),
                asset,
            }],
            Self::Table(track, _) => {
                // ファイルを置く前に、長さを確かめる。
                source.cycles().map_err(CommandError::from)?;
                vec![Command::TrackSetTable {
                    track: track.into(),
                    asset,
                }]
            }
            Self::Pad(track, pad, _) => vec![Command::PadSetSample {
                track: track.into(),
                pad: pad.into(),
                asset: Some(asset),
            }],
            Self::NewPad(track, note, _) => vec![Command::PadAdd {
                track: track.into(),
                note,
                asset: Some(asset),
                low: None,
                high: None,
                name: None,
            }],
            Self::NewAudioTrack(scene, name) => vec![
                Command::AudioTrackAdd {
                    name: name.unwrap_or_else(|| default_name(project)),
                },
                clip((project.tracks.len() + 1).into(), scene),
            ],
        };
        let add = Command::AssetAdd {
            source: Box::new(source),
        };
        project.check_room_for_asset()?;
        Ok(std::iter::once(add).chain(rest).collect())
    }
}

/// 足すトラックとシーンが、もうなければ、その理由。
fn no_track_there(found: Result<SceneId, CommandError>) -> Option<Stopped> {
    match found {
        Ok(_) => None,
        Err(CommandError::NoSuchScene(_)) => Some(Stopped::SceneLost),
        Err(_) => Some(Stopped::TracksFull),
    }
}

/// ファイル `path` の音のために足すトラックの名前: 拡張子を除いた名前。拡張子を除いてから、名前の決まりに合わせる
/// ([`tidy_name`])。何も残らないか、点だけなら `None` ([`default_name`])。
pub(crate) fn track_name(path: &Path) -> Option<String> {
    let file = path.file_name()?.to_string_lossy();
    let stem = file.rsplit_once('.').map_or(&*file, |(stem, _)| stem);
    let name = tidy_name(stem, "");
    name.chars().any(|it| it != '.').then_some(name)
}

/// 画面で足すオーディオトラックの名前 (`Audio 2`)。
fn default_name(project: &Project) -> String {
    let audio = project.tracks.iter();
    let audio = audio.filter(|it| it.role == TrackRole::Audio);
    format!("Audio {}", audio.count() + 1)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;

    use super::*;

    #[test]
    fn a_new_track_is_named_after_the_file() {
        for (file, name) in [
            ("Break 01.wav", Some("Break 01")),
            ("v1.2 loop.WAV", Some("v1.2 loop")),
            ("  a\tb\n.wav", Some("a b")),
            ("no extension", Some("no extension")),
            ("a..wav", Some("a.")),
            (" .wav", None),
            (".wav", None),
            ("..wav", None),
            ("....wav", None),
            ("\u{7}.wav", None),
        ] {
            assert_eq!(track_name(Path::new(file)).as_deref(), name, "{file:?}");
        }
        assert_eq!(default_name(&Project::default()), "Audio 1");
    }

    /// 読めない文字は、置き換えると長くなる。それで上限を超えても、名前の中の点からうしろを、拡張子と取り違えない。
    #[test]
    fn a_long_name_is_cut_after_its_extension_is_taken_off() {
        let mut file = b"v1.2 ".to_vec();
        file.resize(200, 0xff);
        file.extend(b".wav");
        let name = track_name(Path::new(OsStr::from_bytes(&file))).expect("a name");
        assert!(name.starts_with("v1.2 \u{fffd}"), "{name}");
        assert_eq!(name.len(), 5 + 83 * 3);
    }
}
