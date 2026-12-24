//! 再生の状態。プロジェクト (文書) の外にあり、ファイルにも Undo の履歴にも入らない。
//!
//! いまは「どのトラックがどのクリップを鳴らしているか」だけを持つ。再生位置や、次の拍で始まる予約もここに足す。
//!
//! 変える手段は、プロジェクトと同じく [`crate::Session::dispatch`] だけ
//! ([`crate::CommandClass::Runtime`] のコマンド)。外からは読めるだけ。
//!
//! ```compile_fail,E0599
//! let mut session = aoto_core::Session::demo();
//! session.runtime_mut();
//! ```
//!
//! ```compile_fail,E0624
//! let project = aoto_core::Project::demo();
//! aoto_core::Runtime::default().reconcile(&project);
//! ```

use serde::{Deserialize, Serialize};

use crate::command::{CommandError, RuntimeCommand};
use crate::ids::{ClipId, ClipRef, Revision, SceneRef, TrackId, TrackRef};
use crate::project::{Clip, Project, Track};

/// 鳴っているトラック 1 つと、そのクリップ。
///
/// シーンの番号ではなく ID で持つので、並びが変わっても同じクリップを指し続ける。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Playing {
    pub track: TrackId,
    pub clip: ClipId,
}

/// 「これを鳴らす」という指定。セッションを変えずに、鳴らしたときの状態を作る ([`Runtime::launching`])。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Launch {
    /// シーンの行をまるごと (`scene-launch` と同じ)。
    Scene(SceneRef),
    /// クリップ 1 つ (`clip-launch` と同じ)。
    Clip { track: TrackRef, scene: ClipRef },
}

/// 再生の状態。[`crate::Session`] がプロジェクトの隣に 1 つ持つ。
///
/// # プロジェクトとの関係
///
/// `playing` が指すトラックとクリップは、必ずいまのプロジェクトにある (クリップはそのトラックのもの)。
/// プロジェクトが変わる (編集・Undo・Redo) たびに、いなくなったものを指す行は消える。
/// プロジェクトが変わったことで、新しく鳴り出すことはない。
///
/// # revision
///
/// 成功した再生のコマンド (起動・停止) 1 つごとに 1 増える。プロジェクトの revision
/// ([`crate::Session::revision`]) とは別の数で、保存されない。開く・新規のたびに 0 に戻る。
///
/// 2 つに分けてあるのは、再生がプロジェクトを変えないことを、数でも言えるようにするため:
/// 起動しても、`--expected-revision` で編集しようとしていた人の前提は崩れないし、ファイルに書く数も変わらない。
/// 1 つの文書を見ているあいだ、どちらの数も減らない。2 つの表示のどちらが新しいかは、
/// 「プロジェクトの revision が大きいほう、同じなら再生の revision が大きいほう」で決まる。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Runtime {
    revision: Revision,
    /// トラックの ID の小さい順。1 トラックにつき 1 行まで。
    playing: Vec<Playing>,
}

impl Runtime {
    /// 再生の revision。成功した起動・停止 1 つごとに 1 増える。
    #[must_use]
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// 鳴っているトラックと、そのクリップ (トラックの ID の小さい順)。
    #[must_use]
    pub fn playing(&self) -> &[Playing] {
        &self.playing
    }

    /// `track` が鳴らしているクリップの ID。止まっていれば `None`。
    #[must_use]
    pub fn clip_of(&self, track: TrackId) -> Option<ClipId> {
        self.playing
            .iter()
            .find(|playing| playing.track == track)
            .map(|playing| playing.clip)
    }

    /// `track` が鳴らしているクリップ。止まっているか、指すクリップがこのトラックになければ `None`。
    /// メモリ確保をしない (音声スレッドから呼ぶ)。
    #[must_use]
    pub fn playing_clip<'a>(&self, track: &'a Track) -> Option<&'a Clip> {
        let id = self.clip_of(track.id)?;
        track.clips.iter().flatten().find(|clip| clip.id == id)
    }

    /// `project` で、何も鳴っていない状態から `launches` を順に起動したときの再生の状態。
    ///
    /// 書き出し (`aoto render --scene 3`) のように、「これを鳴らしたらどう聞こえるか」を、
    /// セッションの再生を変えずに作るためのもの。セッションの再生を変えるのは [`crate::Session::dispatch`] だけ。
    ///
    /// # Errors
    ///
    /// 指したトラック・シーン・クリップが `project` にないとき、スロットが空のとき。
    pub fn launching(project: &Project, launches: &[Launch]) -> Result<Self, CommandError> {
        let mut runtime = Self::default();
        for launch in launches {
            let command = match *launch {
                Launch::Scene(scene) => RuntimeCommand::SceneLaunch { scene },
                Launch::Clip { track, scene } => RuntimeCommand::ClipLaunch { track, scene },
            };
            runtime.apply(project, command)?;
        }
        Ok(runtime)
    }

    /// 再生のコマンドを適用する。失敗したら何も変えない。
    pub(crate) fn apply(
        &mut self,
        project: &Project,
        command: RuntimeCommand,
    ) -> Result<(), CommandError> {
        let revision = self.revision.next()?;
        match command {
            RuntimeCommand::TrackStop { track } => {
                let id = project.track(track)?.id;
                self.playing.retain(|playing| playing.track != id);
            }
            RuntimeCommand::SceneLaunch { scene } => {
                let index = project.scene_index(scene)?;
                self.playing = project
                    .tracks
                    .iter()
                    .filter_map(|track| {
                        let clip = track.clips.get(index)?.as_ref()?;
                        Some(Playing {
                            track: track.id,
                            clip: clip.id,
                        })
                    })
                    .collect();
            }
            RuntimeCommand::ClipLaunch { track, scene } => {
                let (track, clip) = project.clip(track, scene)?;
                let launched = Playing {
                    track: track.id,
                    clip: clip.id,
                };
                self.playing.retain(|playing| playing.track != track.id);
                self.playing.push(launched);
            }
        }
        self.playing.sort_by_key(|playing| playing.track);
        self.revision = revision;
        Ok(())
    }

    /// プロジェクトが変わったあとに呼ぶ。もうないトラックやクリップを指す行を消す (そのトラックは止まる)。
    /// 行を足すことはないので、これで鳴り出すものはない。
    pub(crate) fn reconcile(&mut self, project: &Project) {
        self.playing.retain(|playing| {
            project
                .tracks
                .iter()
                .find(|track| track.id == playing.track)
                .is_some_and(|track| track.clips.iter().flatten().any(|c| c.id == playing.clip))
        });
    }
}
