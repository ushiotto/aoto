//! 取り込んだ音の行き先。
//!
//! 行き先は、写す前に、いまの文書のもの (ID) に決めて確かめる。写しているあいだは、どの依頼のあとにも確かめ直し、入れられなく
//! なったら、そこでやめる ([`Landing::overtaken`])。確定は、参照と行き先を 1 つの編集で足す ([`Landing::commands`]): Undo 1 回で
//! すべて戻り、どれかだけが残ることはない。

use aoto_core::{AssetSource, Command, CommandError, Project, SceneId, TrackId, TrackRole};
use aoto_ipc::ImportTarget;

use crate::jobs::Stopped;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Landing {
    /// 参照を足すだけ。
    Assets,
    Slot(TrackId, SceneId),
    /// このトラックのサンプラーの音。
    Sampler(TrackId),
    /// 新しいオーディオトラックの、このシーン。
    NewAudioTrack(SceneId),
}

impl Landing {
    /// `into` を、`project` のものに決める。入れられないなら、その理由。
    pub(crate) fn of(project: &Project, into: Option<ImportTarget>) -> Result<Self, CommandError> {
        Ok(match into {
            None => Self::Assets,
            Some(ImportTarget::Slot { track, scene }) => {
                let (track, scene) = project.empty_audio_slot(track, scene)?;
                Self::Slot(track, scene)
            }
            Some(ImportTarget::Sampler { track }) => Self::Sampler(project.sampler_track(track)?),
            Some(ImportTarget::NewAudioTrack { scene }) => {
                Self::NewAudioTrack(project.scene_for_new_audio_track(scene)?)
            }
        })
    }

    /// 入れるのに要る、新しい ID の数。
    pub(crate) const fn new_ids(self) -> usize {
        match self {
            Self::Assets | Self::Sampler(_) => 1,
            Self::Slot(..) => 2,
            Self::NewAudioTrack(_) => 3,
        }
    }

    /// 頼まれたあとの編集で、もう入れられなくなったなら、その理由。
    pub(crate) fn overtaken(self, project: &Project) -> Option<Stopped> {
        match self {
            Self::Assets => None,
            Self::Slot(track, scene) => {
                let empty = project.empty_audio_slot(track.into(), scene.into());
                empty.is_err().then_some(Stopped::SlotLost)
            }
            Self::Sampler(track) => {
                let there = project.sampler_track(track.into());
                there.is_err().then_some(Stopped::TrackLost)
            }
            Self::NewAudioTrack(scene) => match project.scene_for_new_audio_track(scene.into()) {
                Ok(_) => None,
                Err(CommandError::NoSuchScene(_)) => Some(Stopped::SceneLost),
                Err(_) => Some(Stopped::TracksFull),
            },
        }
    }

    /// `source` を `project` に足して、行き先に入れる編集。1 つのまとまりとして実行する。
    pub(crate) fn commands(self, project: &Project, source: AssetSource) -> Vec<Command> {
        let asset = (project.assets.len() + 1).into();
        let clip = |track, scene: SceneId| Command::ClipSetAudio {
            track,
            scene: scene.into(),
            asset,
            name: None,
        };
        let rest = match self {
            Self::Assets => Vec::new(),
            Self::Slot(track, scene) => vec![clip(track.into(), scene)],
            Self::Sampler(track) => vec![Command::TrackSetSample {
                track: track.into(),
                asset,
            }],
            Self::NewAudioTrack(scene) => vec![
                Command::AudioTrackAdd {
                    name: track_name(project, &source.name),
                },
                clip((project.tracks.len() + 1).into(), scene),
            ],
        };
        let add = Command::AssetAdd {
            source: Box::new(source),
        };
        std::iter::once(add).chain(rest).collect()
    }
}

/// ファイル `file` の音のために足すトラックの名前: 拡張子を除いた名前。長さは、アセットの名前の上限まで。制御文字は空白にし、
/// 前後の空白は、画面で打った名前と同じに落とす。何も残らなければ、画面で足すときの名前 (`Audio 2`)。
fn track_name(project: &Project, file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let stem = stem.replace(char::is_control, " ");
    let name = stem.trim();
    if name.is_empty() {
        let audio = project
            .tracks
            .iter()
            .filter(|it| it.role == TrackRole::Audio);
        return format!("Audio {}", audio.count() + 1);
    }
    name.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_track_is_named_after_the_file() {
        let project = Project::default();
        for (file, name) in [
            ("Break 01.wav", "Break 01"),
            ("v1.2 loop.WAV", "v1.2 loop"),
            ("  a\tb\n.wav", "a b"),
            ("no extension", "no extension"),
            (" .wav", "Audio 1"),
            (".wav", "Audio 1"),
            ("\u{7}.wav", "Audio 1"),
        ] {
            assert_eq!(track_name(&project, file), name, "{file:?}");
        }
    }
}
