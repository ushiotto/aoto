//! プロジェクトファイル (`.aoto`) の読み書き。CLI のファイルモードとアプリが同じ形式を使う。
//!
//! 中身は、版つきの封筒に入った [`Session`] (プロジェクト + Undo/Redo 履歴) の JSON ([`format`])。
//! 履歴ごと保存するので、開き直しても Undo できる。再生の状態 (何が鳴っているか) は保存しない。
//! 読んだ直後は何も鳴っておらず、Undo / Redo で鳴り出すこともない。
//! 古い版のファイルは、読むときにいまの版まで上げる ([`migrations`])。保存はいつもいまの版で書く。

pub mod format;
pub mod migrations;
mod unique;
mod v4;
pub mod validation;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use aoto_core::Session;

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

/// 書きかけを置く名前を、いくつまで試すか。
const TEMPORARY_ATTEMPTS: u32 = 1024;

/// 書きかけを置く、`attempt` 番めの名前 (`path` と同じフォルダ。置き換えは同じフォルダの中でしかできない)。
fn temporary_sibling(path: &Path, attempt: u32) -> Result<PathBuf, FileError> {
    let pid = std::process::id();
    if attempt == 0 {
        sibling(path, &format!(".{pid}.tmp"))
    } else {
        sibling(path, &format!(".{pid}.{attempt}.tmp"))
    }
}

/// 書きかけを置くファイルを、`path` の隣に新しく作る。すでにある名前は使わず、別の名前を試す。
/// だから、返したファイルはこの呼び出しが作ったもので、ほかの誰のものでもない。
fn create_temporary(path: &Path) -> Result<(PathBuf, std::fs::File), FileError> {
    let mut taken = None;
    for attempt in 0..TEMPORARY_ATTEMPTS {
        let temporary = temporary_sibling(path, attempt)?;
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => taken = Some(error),
            Err(error) => return Err(FileError::io(path)(error)),
        }
    }
    let error = taken.unwrap_or_else(|| std::io::ErrorKind::AlreadyExists.into());
    Err(FileError::io(path)(error))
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
/// 保存されるのはプロジェクトと履歴だけ。`change` の中で再生のコマンド ([`aoto_core::CommandClass::Runtime`]) を実行しても、
/// ファイルには何も残らない (`aoto_app::execute_on_file` は、ファイルに対する再生のコマンドを、ここへ来る前に断る)。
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

/// いまの版 ([`CURRENT_VERSION`]) で保存する。途中で失敗しても元のファイルを壊さないよう、隣に新しく作ったファイルに書いてから置き換える。
/// ほかの aoto が同じファイルを [`edit`] しているあいだは、それが終わるのを待つ。
///
/// # Errors
///
/// `path` がファイル名で終わっていないとき、書き込めないとき、[`load`] が読める大きさを超えるとき。
/// 元のファイルも、ほかのファイルも、そのまま残る。失敗しても増えうるのは、排他のための `.<ファイル名>.lock` だけ。
pub fn save(path: &Path, session: &Session) -> Result<(), FileError> {
    let _lock = lock(path)?;
    write(path, session)
}

/// 排他を取ったあとの保存。
///
/// この呼び出しが新しく作ったファイルに書き、それを `path` に置き換える。失敗したら、作ったファイルだけを消す。
/// 書きかけを置く名前にすでにファイルがあっても、それには触らない (消さない、書かない、置き換えない)。
fn write(path: &Path, session: &Session) -> Result<(), FileError> {
    let text = format::encode(session).map_err(FileError::Encode)?;
    // 開き直せないファイルは作らない。
    validation::check_size(text.len() as u64).map_err(FileError::invalid(path))?;
    let (temporary, mut file) = create_temporary(path)?;
    let result = file.write_all(text.as_bytes()).and_then(|()| {
        drop(file);
        std::fs::rename(&temporary, path)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result.map_err(FileError::io(path))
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

    /// `dir` の下のファイルすべてと、その中身。
    fn listing(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(dir)
            .expect("list")
            .flatten()
            .filter(|entry| entry.path().is_file())
            .map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    std::fs::read(entry.path()).expect("read"),
                )
            })
            .collect()
    }

    // 独立レビュー (#79): 書きかけを置く名前に別のファイルがあると、保存がその中身を消していた。
    // その名前が保存済みの曲へのハードリンクだと、失敗した別名保存が曲を書き換えた。
    #[test]
    fn writing_never_touches_a_file_that_already_has_the_temporary_name() {
        let dir = std::env::temp_dir().join(format!("aoto-file-collide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder.aoto")).expect("dir");
        let song = dir.join("song.aoto");
        let first = format!(".song.aoto.{}.tmp", std::process::id());
        assert_eq!(
            temporary_sibling(&song, 0).expect("name"),
            dir.join(&first),
            "ほかのテスト (aoto-app/tests/execute.rs) も、最初に試す名前がこれだと決めて衝突を作っている"
        );
        std::fs::write(dir.join(&first), "someone else's").expect("occupy");

        // 成功する保存も、`edit` も、その名前のファイルに触らない。書きかけも残さない。
        save(&song, &Session::demo()).expect("save");
        edit(&song, |session| -> Result<(), AnyError> {
            session.dispatch(&Command::TempoSet { bpm: 120.0 })?;
            Ok(())
        })
        .expect("edit");
        let saved = std::fs::read(&song).expect("read");
        let files = listing(&dir);
        let expected = [
            (".song.aoto.lock".to_owned(), Vec::new()),
            (first.clone(), b"someone else's".to_vec()),
            ("song.aoto".to_owned(), saved.clone()),
        ];
        assert_eq!(files, expected.into());

        // 失敗する保存 (保存先がフォルダ) も同じ。その名前が曲へのハードリンクでも、曲は変わらない。
        let folder = dir.join("folder.aoto");
        let link = temporary_sibling(&folder, 0).expect("name");
        std::fs::hard_link(&song, &link).expect("hard link");
        let mut files = listing(&dir);
        let mut changed = load(&song).expect("load");
        changed
            .dispatch(&Command::TempoSet { bpm: 145.0 })
            .expect("tempo");
        save(&folder, &changed).expect_err("a folder");
        assert_eq!(std::fs::read(&song).expect("read"), saved);
        assert_eq!(std::fs::read(&link).expect("read"), saved);
        // 増えてよいのは、排他のためのファイルだけ。
        files.insert(".folder.aoto.lock".to_owned(), Vec::new());
        assert_eq!(listing(&dir), files);
        let _ = std::fs::remove_dir_all(&dir);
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
}
