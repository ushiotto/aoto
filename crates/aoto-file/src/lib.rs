//! プロジェクトファイル (`.aoto`) の読み書き。CLI のファイルモードとアプリが同じ形式を使う。
//!
//! 中身は、版つきの封筒に入った [`Session`] (プロジェクト + Undo/Redo 履歴) の JSON ([`format`])。
//! 履歴ごと保存するので、開き直しても Undo できる。再生の状態 (何が鳴っているか) は保存しない。
//! 読んだ直後は何も鳴っておらず、Undo / Redo で鳴り出すこともない。
//! 古い版のファイルは、読むときにいまの版まで上げる ([`migrations`])。保存はいつもいまの版で書く。

pub mod format;
pub mod migrations;
mod unique;
pub mod validation;

use std::io::Read;
use std::path::{Path, PathBuf};

use aoto_core::{Command, CommandClass, CommandError, Generation, Revision, Session};

pub use format::{FormatError, CURRENT_VERSION};
pub use validation::{InvalidFile, MAX_FILE_BYTES};

/// 読み書きの失敗。表示するとファイル名つきの文になる。
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{}: {source}", path.display())]
    Format { path: PathBuf, source: FormatError },
    #[error("{}: {source}", path.display())]
    Invalid { path: PathBuf, source: InvalidFile },
    #[error("{}: not a file name", path.display())]
    NotAFileName { path: PathBuf },
    #[error("this project has no file yet: give a path to save to")]
    NoFileYet,
    #[error(transparent)]
    Encode(serde_json::Error),
}

impl FileError {
    fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Self + '_ {
        |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }

    fn format(path: &Path) -> impl FnOnce(FormatError) -> Self + '_ {
        |source| Self::Format {
            path: path.to_owned(),
            source,
        }
    }

    fn invalid(path: &Path) -> impl FnOnce(InvalidFile) -> Self + '_ {
        |source| Self::Invalid {
            path: path.to_owned(),
            source,
        }
    }
}

/// プロジェクトファイルを読む。古い版のファイルは、いまの版まで上げて読む ([`format::decode`])。
/// コマンドでは作れない中身のファイルは断る ([`validation`])。ファイルそのものは書き換えない。
///
/// # Errors
///
/// ファイルが読めないとき、大きすぎるとき、中身が aoto のプロジェクトでないとき、
/// いまの aoto より新しい版のとき、プロジェクトや履歴にコマンドでは作れない値があるとき。
pub fn load(path: &Path) -> Result<Session, FileError> {
    let text = read_within_limit(path)?;
    let session = format::decode(&text).map_err(FileError::format(path))?;
    validation::validate(&session).map_err(FileError::invalid(path))?;
    Ok(session)
}

/// 上限 ([`MAX_FILE_BYTES`]) を超えるファイルは、中身を読み込む前に断る。
fn read_within_limit(path: &Path) -> Result<String, FileError> {
    let size = |bytes: u64| validation::check_size(bytes).map_err(FileError::invalid(path));
    let file = std::fs::File::open(path).map_err(FileError::io(path))?;
    size(file.metadata().map_err(FileError::io(path))?.len())?;
    // 大きさを確かめたあとで伸びるファイルや、大きさを答えないファイルも上限で止める。
    let mut text = String::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(FileError::io(path))?;
    size(text.len() as u64)?;
    Ok(text)
}

/// ファイルがなければ空のプロジェクトを返す (CLI のファイルモード用)。
///
/// # Errors
///
/// ファイルはあるのに [`load`] が失敗したとき。
pub fn load_or_default(path: &Path) -> Result<Session, FileError> {
    if path.exists() {
        load(path)
    } else {
        Ok(Session::default())
    }
}

/// `path` のプロジェクトファイルを書き換える権利。持っているあいだ、ほかの aoto (別のプロセスも) は
/// 同じファイルを書き換えられず、[`lock`] で待つ。手放す (drop する) と、待っていた 1 つが進む。
///
/// 排他は、隣に置く `.<ファイル名>.lock` に対して掛ける。プロジェクトファイルそのものは保存のたびに
/// 別のファイルで置き換わるので、掛ける相手にできない。lock ファイルは消さずに残す
/// (消すと、消す前に開いたプロセスと、消したあとに作ったプロセスが、別々のファイルに掛けてしまう)。
struct WriteLock {
    _file: std::fs::File,
}

/// `path` と同じフォルダの、`.<ファイル名><suffix>`。
fn sibling(path: &Path, suffix: &str) -> Result<PathBuf, FileError> {
    let name = path.file_name().ok_or_else(|| FileError::NotAFileName {
        path: path.to_owned(),
    })?;
    let mut hidden = std::ffi::OsString::from(".");
    hidden.push(name);
    hidden.push(suffix);
    Ok(path.with_file_name(hidden))
}

/// `path` を書き換える権利を、取れるまで待って取る。
fn lock(path: &Path) -> Result<WriteLock, FileError> {
    let lock_path = sibling(path, ".lock")?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .map_err(FileError::io(&lock_path))?;
    file.lock().map_err(FileError::io(&lock_path))?;
    Ok(WriteLock { _file: file })
}

/// プロジェクトファイルを読み、`change` で書き換え、保存する。ファイルがなければ空のプロジェクトから始める。
///
/// 保存されるのはプロジェクトと履歴だけ。`change` の中で再生のコマンド ([`CommandClass::Runtime`]) を実行しても、
/// ファイルには何も残らない (CLI は、ファイルに対する再生のコマンドを、ここへ来る前に断る)。
///
/// 読む前から保存し終えるまで、ファイルを排他する。同じファイルを同時に書き換えようとした別の aoto は、
/// こちらが保存し終えたあとの中身を読む。だから、同じ revision を前提にした書き換え
/// ([`Session::dispatch_expecting`]) が 2 つ重なっても、成功するのは 1 つだけで、成功した変更が黙って消えることはない。
///
/// # Errors
///
/// [`load`] か [`save`] が失敗したとき、`change` が失敗したとき。`change` が失敗したら、ファイルは書き換えない。
pub fn edit<T, E: From<FileError>>(
    path: &Path,
    change: impl FnOnce(&mut Session) -> Result<T, E>,
) -> Result<T, E> {
    let _lock = lock(path)?;
    let mut session = load_or_default(path)?;
    let value = change(&mut session)?;
    write(path, &session)?;
    Ok(value)
}

/// いまの版 ([`CURRENT_VERSION`]) で保存する。途中で失敗しても元のファイルを壊さないよう、隣に書いてから置き換える。
/// ほかの aoto が同じファイルを [`edit`] しているあいだは、それが終わるのを待つ。
///
/// # Errors
///
/// `path` がファイル名で終わっていないとき、書き込めないとき、[`load`] が読める大きさを超えるとき。
/// 元のファイルはそのまま残る。
pub fn save(path: &Path, session: &Session) -> Result<(), FileError> {
    let _lock = lock(path)?;
    write(path, session)
}

/// 排他を取ったあとの保存。
fn write(path: &Path, session: &Session) -> Result<(), FileError> {
    let text = format::encode(session).map_err(FileError::Encode)?;
    // 開き直せないファイルは作らない。
    validation::check_size(text.len() as u64).map_err(FileError::invalid(path))?;
    let temp = sibling(path, &format!(".{}.tmp", std::process::id()))?;
    let result = std::fs::write(&temp, text).and_then(|()| std::fs::rename(&temp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result.map_err(FileError::io(path))
}

/// アプリが開いている 1 つのプロジェクト。どのファイルか、保存していない変更があるかを覚えている。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Document {
    pub session: Session,
    /// いまのプロジェクトが、開いてから何番めの文書か。[`Document::reset`] と [`Document::open`] のたびに変わる。
    /// エンジンには、プロジェクトと一緒にこれを渡す (`Engine::render`)。
    generation: Generation,
    /// 開いている (最後に保存した) ファイル。まだ保存していなければ `None`。
    pub path: Option<PathBuf>,
    /// 最後に保存・読み込みしてから、プロジェクトに変更があるか。再生 (起動・停止) では変わらない。
    pub dirty: bool,
}

impl Document {
    /// まだどのファイルにも結びついていないプロジェクト。
    #[must_use]
    pub fn unsaved(session: Session) -> Self {
        Self {
            session,
            generation: Generation::FIRST,
            path: None,
            dirty: false,
        }
    }

    /// いまのプロジェクトが、どの文書のものか。別のプロジェクトに替わる ([`Document::reset`]、[`Document::open`]) たびに変わる。
    #[must_use]
    pub fn generation(&self) -> Generation {
        self.generation
    }

    /// コマンドを実行する。
    ///
    /// # Errors
    ///
    /// [`Session::dispatch`] が失敗したとき。その場合は何も変わらない。
    pub fn dispatch(&mut self, command: &Command) -> Result<(), CommandError> {
        self.dispatch_expecting(command, None)
    }

    /// コマンドを実行する。`expected_revision` があれば、いまの revision がそれと同じときだけ実行する。
    ///
    /// 編集は「保存していない変更」になる。再生のコマンドは、保存するものを変えないので、ならない。
    ///
    /// # Errors
    ///
    /// [`Session::dispatch_expecting`] が失敗したとき。その場合は何も変わらない。
    pub fn dispatch_expecting(
        &mut self,
        command: &Command,
        expected_revision: Option<Revision>,
    ) -> Result<(), CommandError> {
        self.session
            .dispatch_expecting(command, expected_revision)?;
        match command.class() {
            CommandClass::Edit => self.dirty = true,
            CommandClass::Runtime => {}
        }
        Ok(())
    }

    /// 空のプロジェクトにする。保存していない変更は捨てる。再生は止まり、世代が進む。
    pub fn reset(&mut self) {
        *self = Self {
            generation: self.generation.next(),
            ..Self::default()
        };
    }

    /// ファイルを開く。再生の状態はファイルに入っていないので、開いた直後は何も鳴っていない
    /// (前のプロジェクトで鳴っていたものも止まる)。世代が進む。
    ///
    /// # Errors
    ///
    /// [`load`] が失敗したとき。その場合は何も変わらない。
    pub fn open(&mut self, path: &Path) -> Result<(), FileError> {
        let session = load(path)?;
        *self = Self {
            session,
            generation: self.generation.next(),
            path: Some(path.to_owned()),
            dirty: false,
        };
        Ok(())
    }

    /// 保存する。`path` がなければ、いま開いているファイルに上書きする。
    ///
    /// # Errors
    ///
    /// 保存先がまだ決まっていないとき、[`save`] が失敗したとき。
    pub fn save(&mut self, path: Option<&Path>) -> Result<(), FileError> {
        let path = path
            .or(self.path.as_deref())
            .ok_or(FileError::NoFileYet)?
            .to_owned();
        save(&path, &self.session)?;
        self.path = Some(path);
        self.dirty = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aoto_core::{Command, Project};

    /// テストの `edit` が返すエラー (ファイルの失敗も、コマンドの失敗も入る)。
    type AnyError = Box<dyn std::error::Error + Send + Sync>;

    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("aoto-file-{name}-{}.aoto", std::process::id()))
    }

    #[test]
    fn a_saved_session_loads_back_with_its_undo_history() {
        let path = temp("roundtrip");
        let mut session = Session::demo();
        session
            .dispatch(&Command::TempoSet { bpm: 140.0 })
            .expect("tempo");
        save(&path, &session).expect("save");
        let mut back = load(&path).expect("load");
        let _ = std::fs::remove_file(&path);
        assert_eq!(back, session);
        back.dispatch(&Command::Undo).expect("undo");
        assert_eq!(back.project().tempo, 174.0);
    }

    #[test]
    fn saving_replaces_the_file_and_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("aoto-file-dir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("song.aoto");
        save(&path, &Session::default()).expect("first");
        save(&path, &Session::demo()).expect("second");
        // 一覧の順は OS によって違うので、並べてから比べる。
        let names: std::collections::BTreeSet<_> = std::fs::read_dir(&dir)
            .expect("list")
            .flatten()
            .map(|e| e.file_name())
            .collect();
        let names: Vec<_> = names.into_iter().collect();
        let loaded = load(&path).expect("load");
        let _ = std::fs::remove_dir_all(&dir);
        // 残るのは、プロジェクトファイルと、排他のための lock ファイルだけ (書きかけのファイルは残らない)。
        assert_eq!(names, [".song.aoto.lock", "song.aoto"]);
        assert_eq!(loaded.project(), &Project::demo());
    }

    #[test]
    fn a_document_is_a_new_generation_whenever_it_becomes_another_project() {
        let path = temp("generation");
        let mut doc = Document::unsaved(Session::demo());
        let first = doc.generation();
        doc.dispatch(&Command::TempoSet { bpm: 99.0 })
            .expect("tempo");
        doc.save(Some(&path)).expect("save");
        assert_eq!(
            doc.generation(),
            first,
            "編集と保存では、同じプロジェクトのまま"
        );
        assert!(doc.open(&temp("missing")).is_err());
        assert_eq!(
            doc.generation(),
            first,
            "開けなければ、同じプロジェクトのまま"
        );

        doc.open(&path).expect("open");
        let _ = std::fs::remove_file(&path);
        let opened = doc.generation();
        assert_ne!(opened, first);
        doc.reset();
        assert!(doc.generation() != opened && doc.generation() != first);
    }

    #[test]
    fn of_edits_racing_from_the_same_revision_exactly_one_is_saved() {
        const WRITERS: usize = 16;
        let dir = std::env::temp_dir().join(format!("aoto-file-race-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("song.aoto");
        save(&path, &Session::demo()).expect("save");

        for round in 0..5 {
            let expected = load(&path).expect("load").revision();
            let start = std::sync::Barrier::new(WRITERS);
            let results: Vec<Result<aoto_core::ProjectView, String>> =
                std::thread::scope(|scope| {
                    let writers: Vec<_> = (0..WRITERS)
                        .map(|writer| {
                            let (path, start) = (&path, &start);
                            scope.spawn(move || {
                                let command = Command::TrackRename {
                                    track: 1.into(),
                                    name: format!("W{round}-{writer}"),
                                };
                                start.wait();
                                edit(path, |session| -> Result<_, AnyError> {
                                    session.dispatch_expecting(&command, Some(expected))?;
                                    Ok(session.view())
                                })
                                .map_err(|error| error.to_string())
                            })
                        })
                        .collect();
                    writers
                        .into_iter()
                        .map(|writer| writer.join().expect("join"))
                        .collect()
                });
            let won: Vec<_> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
            assert_eq!(won.len(), 1, "{results:?}");
            assert!(results
                .iter()
                .filter_map(|r| r.as_ref().err())
                .all(|error| error.contains("expected revision")));
            assert_eq!(&load(&path).expect("load").view(), won[0]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_edit_that_fails_leaves_the_file_alone() {
        let path = temp("edit-fails");
        save(&path, &Session::demo()).expect("save");
        let before = std::fs::read(&path).expect("read");
        let result = edit(&path, |session| -> Result<(), AnyError> {
            session.dispatch(&Command::TempoSet { bpm: 99.0 })?;
            Err("changed my mind".into())
        });
        let after = std::fs::read(&path).expect("read");
        let _ = std::fs::remove_file(&path);
        assert_eq!(result.expect_err("refused").to_string(), "changed my mind");
        assert_eq!(after, before);
    }

    #[test]
    fn a_failed_save_keeps_the_error_readable_and_the_old_file_intact() {
        let missing = std::env::temp_dir().join("aoto-no-such-dir/song.aoto");
        let error = save(&missing, &Session::default())
            .expect_err("no directory")
            .to_string();
        assert!(error.contains("song.aoto"), "{error}");
    }

    #[test]
    fn files_that_are_not_projects_are_refused() {
        let path = temp("garbage");
        std::fs::write(&path, "not json").expect("write");
        let error = load(&path).expect_err("garbage").to_string();
        let _ = std::fs::remove_file(&path);
        assert!(error.contains("not an aoto project"), "{error}");
        assert!(load(&temp("missing")).is_err());
        assert_eq!(
            load_or_default(&temp("missing")).expect("no file"),
            Session::default()
        );
    }

    #[test]
    fn a_document_tracks_its_file_and_unsaved_changes() {
        let path = temp("document");
        let other = temp("document-copy");
        let mut doc = Document::unsaved(Session::demo());
        assert!(doc.save(None).is_err(), "no file yet");
        assert!(!doc.dirty);

        // 起動は、保存するものを変えない。
        doc.dispatch(&Command::SceneLaunch { scene: 3.into() })
            .expect("launch");
        assert!(!doc.dirty);
        doc.dispatch(&Command::TrackSetGain {
            track: 1.into(),
            db: -3.0,
        })
        .expect("gain");
        assert!(doc.dirty);
        assert!(doc
            .dispatch(&Command::TrackRemove { track: 99.into() })
            .is_err());
        doc.save(Some(&path)).expect("save as");
        assert_eq!(
            (doc.path.as_deref(), doc.dirty),
            (Some(path.as_path()), false)
        );
        // 失敗した編集は、保存していない変更にならない。
        assert!(doc
            .dispatch(&Command::TrackRemove { track: 99.into() })
            .is_err());
        assert!(!doc.dirty);

        // 2 回目からは場所を言わなくても同じファイルに保存される。
        doc.dispatch(&Command::TempoSet { bpm: 99.0 })
            .expect("tempo");
        doc.save(None).expect("save");
        doc.save(Some(&other)).expect("save a copy");
        assert_eq!(doc.path.as_deref(), Some(other.as_path()));

        let mut opened = Document::default();
        opened.open(&path).expect("open");
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&other);
        assert_eq!(opened.session.project().tempo, 99.0);
        assert!(!opened.dirty);
        // 保存したときは鳴っていたが、開いた直後は止まっている。Undo 履歴は残る (起動は履歴に入らない)。
        assert_ne!(doc.session.runtime().playing(), []);
        assert_eq!(opened.session.runtime().playing(), []);
        assert_eq!(opened.session.undo_depth(), 2);
    }

    #[test]
    fn opening_or_resetting_stops_what_the_previous_project_was_playing() {
        let path = temp("stops");
        save(&path, &Session::demo()).expect("save");
        let playing = || {
            let mut doc = Document::unsaved(Session::demo());
            doc.dispatch(&Command::SceneLaunch { scene: 3.into() })
                .expect("launch");
            assert_ne!(doc.session.runtime().playing(), []);
            doc
        };
        let mut opened = playing();
        let before = opened.generation();
        opened.open(&path).expect("open");
        let _ = std::fs::remove_file(&path);
        assert_eq!(opened.session.runtime(), &aoto_core::Runtime::default());
        assert_ne!(opened.generation(), before);

        let mut reset = playing();
        reset.reset();
        assert_eq!(reset.session.runtime(), &aoto_core::Runtime::default());
        assert_ne!(reset.generation(), before);
    }

    #[test]
    fn a_failed_open_changes_nothing_and_reset_forgets_the_file() {
        let path = temp("reset");
        let mut doc = Document::unsaved(Session::demo());
        doc.save(Some(&path)).expect("save");
        doc.dispatch(&Command::TempoSet { bpm: 99.0 })
            .expect("tempo");
        let before = doc.clone();
        assert!(doc.open(&temp("missing")).is_err());
        assert_eq!(doc, before);
        doc.reset();
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            (&doc.session, &doc.path, doc.dirty),
            (&Session::default(), &None, false)
        );
    }
}
