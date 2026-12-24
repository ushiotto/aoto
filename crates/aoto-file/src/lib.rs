//! プロジェクトファイル (`.aoto`) の読み書き。CLI のファイルモードとアプリが同じ形式を使う。
//!
//! 中身は、版つきの封筒に入った [`Session`] (プロジェクト + Undo/Redo 履歴) の JSON ([`format`])。
//! 履歴ごと保存するので、開き直しても Undo できる。
//! 古い版のファイルは、読むときにいまの版まで上げる ([`migrations`])。保存はいつもいまの版で書く。

pub mod format;
pub mod migrations;
mod unique;
pub mod validation;

use std::io::Read;
use std::path::{Path, PathBuf};

use aoto_core::{Command, CommandError, Revision, Session};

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

/// いまの版 ([`CURRENT_VERSION`]) で保存する。途中で失敗しても元のファイルを壊さないよう、隣に書いてから置き換える。
///
/// # Errors
///
/// `path` がファイル名で終わっていないとき、書き込めないとき、[`load`] が読める大きさを超えるとき。
/// 元のファイルはそのまま残る。
pub fn save(path: &Path, session: &Session) -> Result<(), FileError> {
    let text = format::encode(session).map_err(FileError::Encode)?;
    // 開き直せないファイルは作らない。
    validation::check_size(text.len() as u64).map_err(FileError::invalid(path))?;
    let name = path.file_name().ok_or_else(|| FileError::NotAFileName {
        path: path.to_owned(),
    })?;
    let mut temp_name = std::ffi::OsString::from(".");
    temp_name.push(name);
    temp_name.push(format!(".{}.tmp", std::process::id()));
    let temp = path.with_file_name(temp_name);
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
    /// 開いている (最後に保存した) ファイル。まだ保存していなければ `None`。
    pub path: Option<PathBuf>,
    /// 最後に保存・読み込みしてから変更があるか。
    pub dirty: bool,
}

impl Document {
    /// まだどのファイルにも結びついていないプロジェクト。
    #[must_use]
    pub fn unsaved(session: Session) -> Self {
        Self {
            session,
            path: None,
            dirty: false,
        }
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
        self.dirty = true;
        Ok(())
    }

    /// 空のプロジェクトにする。保存していない変更は捨てる。
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// ファイルを開く。
    /// 再生状態もファイルに入っているが、開いた瞬間に鳴り出さないよう止めた状態にする。
    ///
    /// # Errors
    ///
    /// [`load`] が失敗したとき。その場合は何も変わらない。
    pub fn open(&mut self, path: &Path) -> Result<(), FileError> {
        let mut session = load(path)?;
        session.stop_all();
        *self = Self {
            session,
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

    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("aoto-file-{name}-{}.aoto", std::process::id()))
    }

    #[test]
    fn a_saved_session_loads_back_with_its_undo_history() {
        let path = temp("roundtrip");
        let mut session = Session::new(Project::demo());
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
        save(&path, &Session::new(Project::demo())).expect("second");
        let names: Vec<_> = std::fs::read_dir(&dir)
            .expect("list")
            .flatten()
            .map(|e| e.file_name())
            .collect();
        let loaded = load(&path).expect("load");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(names, ["song.aoto"]);
        assert_eq!(loaded.project(), &Project::demo());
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
        let mut doc = Document::unsaved(Session::new(Project::demo()));
        assert!(doc.save(None).is_err(), "no file yet");
        assert!(!doc.dirty);

        doc.dispatch(&Command::SceneLaunch { scene: 3.into() })
            .expect("launch");
        assert!(doc.dirty);
        assert!(doc
            .dispatch(&Command::TrackRemove { track: 99.into() })
            .is_err());
        doc.save(Some(&path)).expect("save as");
        assert_eq!(
            (doc.path.as_deref(), doc.dirty),
            (Some(path.as_path()), false)
        );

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
        // 保存したときは鳴っていたが、開いた直後は止まっている。Undo 履歴は残る。
        assert!(doc
            .session
            .project()
            .tracks
            .iter()
            .any(|t| t.playing.is_some()));
        assert!(opened
            .session
            .project()
            .tracks
            .iter()
            .all(|t| t.playing.is_none()));
        assert_eq!(opened.session.undo_depth(), 2);
    }

    #[test]
    fn a_failed_open_changes_nothing_and_reset_forgets_the_file() {
        let path = temp("reset");
        let mut doc = Document::unsaved(Session::new(Project::demo()));
        doc.save(Some(&path)).expect("save");
        doc.dispatch(&Command::TempoSet { bpm: 99.0 })
            .expect("tempo");
        let before = doc.clone();
        assert!(doc.open(&temp("missing")).is_err());
        assert_eq!(doc, before);
        doc.reset();
        let _ = std::fs::remove_file(&path);
        assert_eq!(doc, Document::default());
    }
}
