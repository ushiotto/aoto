//! 読み込んだプロジェクトファイルの検査。
//!
//! ファイルは [`aoto_core::Command`] を通らずに入ってくるので、コマンドでは作れない中身
//! (範囲外の値、シーン数と合わないスロット、長すぎる履歴、2 度使われた ID、まだ配っていない ID など) をここで断る。
//! 値の範囲そのものは `aoto-core` が持っていて ([`Project::validate`])、ここには書かない。

use std::collections::{BTreeMap, BTreeSet};

use aoto_core::{InvalidProject, Location, Project, Session, MAX_HISTORY};

/// プロジェクトファイルの大きさの上限 (バイト)。これより大きいファイルは読まないし、書かない。
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// ファイルの中の、どのプロジェクトか。番号は 1 始まりで、ファイルに並んでいる順。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Snapshot {
    Current,
    Undo(usize),
    Redo(usize),
}

impl std::fmt::Display for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Current => write!(f, "current project"),
            Self::Undo(n) => write!(f, "undo history entry {n}"),
            Self::Redo(n) => write!(f, "redo history entry {n}"),
        }
    }
}

/// プロジェクトファイルとして受け付けられない理由。
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum InvalidFile {
    #[error("the file is {bytes} bytes, but a project file holds at most {MAX_FILE_BYTES} bytes")]
    TooLarge { bytes: u64 },
    #[error(
        "not a valid aoto project: the undo and redo history hold {undo} + {redo} entries, but at most {MAX_HISTORY} in total are allowed"
    )]
    HistoryTooDeep { undo: usize, redo: usize },
    #[error("not a valid aoto project: {snapshot}: {problem}")]
    Project {
        snapshot: Snapshot,
        problem: InvalidProject,
    },
}

/// ファイルの大きさが上限に収まっているか。
///
/// # Errors
///
/// [`MAX_FILE_BYTES`] を超えるとき。
pub fn check_size(bytes: u64) -> Result<(), InvalidFile> {
    if bytes > MAX_FILE_BYTES {
        return Err(InvalidFile::TooLarge { bytes });
    }
    Ok(())
}

/// いまのプロジェクトと、Undo / Redo 履歴のすべてのプロジェクトを検査する。
///
/// # Errors
///
/// 履歴がコマンドで作れる長さ ([`MAX_HISTORY`]) を超えるとき、
/// どれかのプロジェクトが [`Project::validate`] を通らないとき、
/// revision や次に配る ID が範囲の外のとき、どれかのプロジェクトがまだ配っていない ID を使っているとき、
/// 履歴の途中で ID の指すものが替わっているとき ([`validate_history`])。
pub fn validate(session: &Session) -> Result<(), InvalidFile> {
    let (undo, redo) = (session.undo_history(), session.redo_history());
    if undo.len() + redo.len() > MAX_HISTORY {
        return Err(InvalidFile::HistoryTooDeep {
            undo: undo.len(),
            redo: redo.len(),
        });
    }
    let check = |snapshot: Snapshot, project: &Project| {
        project
            .validate()
            .and_then(|()| session.validate_ids_of(project))
            .map_err(|problem| InvalidFile::Project { snapshot, problem })
    };
    session
        .validate_counters()
        .map_err(|problem| InvalidFile::Project {
            snapshot: Snapshot::Current,
            problem,
        })?;
    check(Snapshot::Current, session.project())?;
    for (index, project) in undo.iter().enumerate() {
        check(Snapshot::Undo(index + 1), project)?;
    }
    for (index, project) in redo.iter().enumerate() {
        check(Snapshot::Redo(index + 1), project)?;
    }
    validate_history(session)
}

/// ID を持つものの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Scene,
    Track,
    Clip,
    Note,
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Scene => "scene",
            Self::Track => "track",
            Self::Clip => "clip",
            Self::Note => "note",
        })
    }
}

/// ある状態の中の、ID を持つもの 1 つ。`parent` は、それが入っているもの (クリップならトラック、ノートならクリップ) の ID。
struct Entity {
    id: u64,
    kind: Kind,
    parent: Option<u64>,
    location: Location,
}

fn entities(project: &Project) -> Vec<Entity> {
    let mut all: Vec<Entity> = project
        .scenes
        .iter()
        .map(|scene| Entity {
            id: scene.id.get(),
            kind: Kind::Scene,
            parent: None,
            location: Location::Project,
        })
        .collect();
    for (track_index, track) in project.tracks.iter().enumerate() {
        let track_number = track_index + 1;
        all.push(Entity {
            id: track.id.get(),
            kind: Kind::Track,
            parent: None,
            location: Location::Track(track_number),
        });
        for (scene_index, clip) in track.clips.iter().enumerate() {
            let Some(clip) = clip else { continue };
            let scene_number = scene_index + 1;
            all.push(Entity {
                id: clip.id.get(),
                kind: Kind::Clip,
                parent: Some(track.id.get()),
                location: Location::Slot {
                    track: track_number,
                    scene: scene_number,
                },
            });
            all.extend(clip.notes.iter().enumerate().map(|(index, note)| Entity {
                id: note.id.get(),
                kind: Kind::Note,
                parent: Some(clip.id.get()),
                location: Location::Note {
                    track: track_number,
                    scene: scene_number,
                    note: index + 1,
                },
            }));
        }
    }
    all
}

/// 履歴を古い順 (Undo の先頭 → いま → Redo の末尾から先頭) にたどり、ID の指すものが途中で替わっていないかを見る。
///
/// コマンドが作る履歴では、ID は 1 つのものに付いたままで、消えたものの ID は 2 度と現れない。
/// 1 つ 1 つの状態が正しくても、これが崩れたファイルを開くと、Undo / Redo をまたいで持っていた ID が別のものを指す。
///
/// # Errors
///
/// 前の状態で消えた ID がまた現れたとき、ID の種類 (トラック、クリップなど) や、入っている先 (親) が変わったとき。
/// 同じ親の中で中身だけが別物に替わっていることは、ここでは分からない。
fn validate_history(session: &Session) -> Result<(), InvalidFile> {
    let undo = session.undo_history().iter().enumerate();
    let redo = session.redo_history().iter().enumerate().rev();
    let timeline = undo
        .map(|(index, project)| (Snapshot::Undo(index + 1), project))
        .chain(std::iter::once((Snapshot::Current, session.project())))
        .chain(redo.map(|(index, project)| (Snapshot::Redo(index + 1), project)));

    // これまでに現れた ID と、その種類・親。
    let mut known: BTreeMap<u64, (Kind, Option<u64>)> = BTreeMap::new();
    // 1 つ前の状態にあった ID。
    let mut alive: BTreeSet<u64> = BTreeSet::new();
    for (snapshot, project) in timeline {
        let now = entities(project);
        for entity in &now {
            let Entity {
                id, kind, parent, ..
            } = *entity;
            let refuse = |problem: String| InvalidFile::Project {
                snapshot,
                problem: InvalidProject {
                    location: entity.location,
                    problem,
                },
            };
            let Some((was_kind, was_parent)) = known.insert(id, (kind, parent)) else {
                continue;
            };
            if !alive.contains(&id) {
                return Err(refuse(format!(
                    "id {id} was removed earlier in the history, but it is back here: an id is never used again"
                )));
            }
            if was_kind != kind {
                return Err(refuse(format!(
                    "id {id} was a {was_kind} earlier in the history, but here it is a {kind}"
                )));
            }
            if was_parent != parent {
                let name = |parent: Option<u64>| {
                    parent.map_or_else(|| "nothing".to_owned(), |p| format!("id {p}"))
                };
                return Err(refuse(format!(
                    "id {id} belonged to {} earlier in the history, but here it belongs to {}",
                    name(was_parent),
                    name(parent)
                )));
            }
        }
        alive = now.iter().map(|entity| entity.id).collect();
    }
    Ok(())
}
