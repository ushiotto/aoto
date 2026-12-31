//! 手で弾いたノートを、クリップにする。録り終えたときも、落ちたあとに取り戻すときも、置き方はここだけで決まる。
//!
//! 録っているあいだに、行き先は変わりうる。ID で探し、なければ、弾いたものを捨てない順に選ぶ:
//!
//! 1. 重ねていたクリップがあれば、そこに足す。ほかのトラックや行へ動いていても、同じクリップ。いまの長さより後ろのノートは入れない。
//! 2. 頼まれたスロットが空いていれば、そこに新しいクリップ。
//! 3. 同じトラックの、その次に空いているスロット (下まで行ったら、上から)。
//! 4. どこも空いていなければ、新しいシーンを足して、そこ。
//!
//! トラックがなければ、置けない。

use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError};
use crate::ids::{ClipId, ClipRef, SceneId, TrackId};
use crate::notes::NewNote;
use crate::project::{Project, Track};
use crate::session::Session;

/// 弾いたノートと、その行き先。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Noted {
    pub track: TrackId,
    pub scene: SceneId,
    /// 重ねているクリップ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<ClipId>,
    /// 新しいクリップの名前と長さ (拍)。
    pub name: String,
    pub beats: f64,
    pub notes: Vec<NewNote>,
}

/// 置いたところと、入れた数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotedAt {
    pub track: TrackId,
    /// クリップのある行 (1 始まり)。
    pub scene: usize,
    pub notes: usize,
    /// 頼まれたところ (か、重ねていたクリップ) か。
    pub as_asked: bool,
    /// そのために、シーンを足したか。
    pub new_scene: bool,
}

/// スロットにあるクリップと、そのトラック、行 (0 始まり)。
fn slot_of(project: &Project, clip: ClipId) -> Option<(&Track, usize)> {
    project.tracks.iter().find_map(|track| {
        let here = |own: &Option<_>| own.as_ref().is_some_and(|own: &crate::Clip| own.id == clip);
        Some((track, track.clips.iter().position(here)?))
    })
}

impl Noted {
    /// `project` に置くためのコマンドと、置くところ。
    ///
    /// # Errors
    ///
    /// トラックがないとき ([`CommandError::NoSuchTrack`])、入れるノートがないとき ([`CommandError::EmptyBatch`])。
    pub fn commands(&self, project: &Project) -> Result<(Vec<Command>, NotedAt), CommandError> {
        let over = self.into.and_then(|clip| slot_of(project, clip));
        let within = |beats: f64| -> Vec<NewNote> {
            let notes = self.notes.iter().filter(|own| own.start < beats);
            notes.copied().collect()
        };
        if let Some((track, row)) = over {
            let length = track.clips.get(row).and_then(Option::as_ref);
            let notes = within(length.map_or(self.beats, |own| own.length_beats));
            if notes.is_empty() {
                return Err(CommandError::EmptyBatch);
            }
            let at = NotedAt {
                track: track.id,
                scene: row + 1,
                notes: notes.len(),
                as_asked: true,
                new_scene: false,
            };
            let clip = self
                .into
                .map_or((row + 1).into(), |clip| ClipRef::Clip { clip });
            let add = Command::NotesAdd {
                track: track.id.into(),
                scene: clip,
                notes,
            };
            return Ok((vec![add], at));
        }
        let track = project.tracks.iter().find(|own| own.id == self.track);
        let track = track.ok_or(CommandError::NoSuchTrack(self.track.into()))?;
        let notes = within(self.beats);
        if notes.is_empty() {
            return Err(CommandError::EmptyBatch);
        }
        let rows = project.scenes.len();
        let asked = project.scenes.iter().position(|own| own.id == self.scene);
        let from = asked.unwrap_or(0);
        let is_free = |row: &usize| track.clips.get(*row).is_none_or(Option::is_none);
        let found = (from..rows).chain(0..from).find(is_free);
        let row = found.unwrap_or(rows);
        let scene = (row + 1).into();
        let mut commands = Vec::with_capacity(4);
        if found.is_none() {
            commands.push(Command::SceneAdd {
                name: self.name.clone(),
            });
        }
        let at = NotedAt {
            track: track.id,
            scene: row + 1,
            notes: notes.len(),
            as_asked: self.into.is_none() && asked == Some(row),
            new_scene: found.is_none(),
        };
        let track = track.id.into();
        commands.push(Command::ClipSet {
            track,
            scene,
            name: self.name.clone(),
        });
        commands.push(Command::ClipSetLength {
            track,
            scene: scene.into(),
            beats: self.beats,
        });
        commands.push(Command::NotesAdd {
            track,
            scene: scene.into(),
            notes,
        });
        Ok((commands, at))
    }
}

impl Session {
    /// 弾いたノートを置く。1 つの編集で、Undo 1 回で戻る。続いているジェスチャーは、ここで終わる。
    ///
    /// # Errors
    ///
    /// [`Noted::commands`] か、そのコマンドが通らないとき。その場合、状態は一切変わらない。
    pub fn note(&mut self, noted: &Noted) -> Result<NotedAt, CommandError> {
        let (commands, at) = noted.commands(self.project())?;
        self.replay_batch(&commands, None)?;
        Ok(at)
    }
}
