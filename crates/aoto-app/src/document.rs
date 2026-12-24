//! 開いている 1 つのプロジェクト。

use std::path::{Path, PathBuf};

use aoto_core::{Command, CommandError, Generation, Position, Revision, Session};
use aoto_file::FileError;
use aoto_ipc::{DocumentId, Expected};

use crate::Error;

/// アプリが開いている 1 つのプロジェクト。どのファイルか、保存していない変更があるかを覚えている。
///
/// 外からは読めるだけ。作るのも変えるのも [`crate::App`] だけで、変える入口は [`crate::App::execute`] しかない
/// (`Default` を付けない: 付けると、外で作れてしまう)。
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    session: Session,
    /// どの文書か。新規と開くのたびに変わる。画面と CLI に見せ、依頼の前提 ([`Expected`]) と比べる。
    id: DocumentId,
    /// いまのプロジェクトが、開いてから何番めの文書か。新規と開くのたびに変わる。
    /// エンジンには、プロジェクトと一緒にこれを渡す (`Engine::render`)。
    generation: Generation,
    /// 開いている (最後に保存した) ファイル。まだ保存していなければ `None`。
    path: Option<PathBuf>,
    /// 最後に保存・読み込みしたとき (まだなら、作ったとき) の、履歴の中での位置。
    /// いまの位置がこれと違えば、保存していない変更がある ([`Document::dirty`])。
    saved: Position,
}

impl Document {
    /// まだどのファイルにも結びついていないプロジェクト。起動したアプリの、最初の文書。
    pub(crate) fn unsaved(session: Session) -> Self {
        Self::first(DocumentId::fresh(), session, None)
    }

    /// プロジェクトファイル `path` を、アプリなしで読んだもの (CLI のファイルモード)。
    /// どの文書かは、ファイルの場所で決まる ([`file_document`])。
    pub(crate) fn on_file(path: &Path, session: Session) -> Self {
        Self::first(file_document(path), session, Some(path.to_owned()))
    }

    fn first(id: DocumentId, session: Session, path: Option<PathBuf>) -> Self {
        Self {
            saved: session.position(),
            session,
            id,
            generation: Generation::FIRST,
            path,
        }
    }

    /// いまの文書に替わる、次の文書。
    fn replaced_by(&self, session: Session, path: Option<PathBuf>) -> Self {
        Self {
            generation: self.generation.next(),
            ..Self::first(self.id.next(), session, path)
        }
    }

    /// プロジェクトと Undo/Redo の履歴、再生の状態。
    #[must_use]
    pub fn session(&self) -> &Session {
        &self.session
    }

    pub(crate) fn into_session(self) -> Session {
        self.session
    }

    /// いまのプロジェクトが、どの文書のものか。別のプロジェクトに替わる (新規・開く) たびに変わる。
    #[must_use]
    pub fn generation(&self) -> Generation {
        self.generation
    }

    /// どの文書か。[`Document::generation`] と一緒に変わる。こちらは画面と CLI に見せる名前で、
    /// アプリを起動し直しても、前の起動のどの文書とも重ならない。
    #[must_use]
    pub fn id(&self) -> DocumentId {
        self.id
    }

    /// 依頼の前提 (文書と revision) が、いまと同じか。
    ///
    /// # Errors
    ///
    /// 文書が違うとき ([`Error::StaleDocument`])、revision が違うとき ([`CommandError::StaleRevision`])。
    pub(crate) fn expect(&self, expected: Expected) -> Result<(), Error> {
        if let Some(document) = expected.document.filter(|document| *document != self.id) {
            return Err(Error::StaleDocument {
                expected: document,
                actual: self.id,
            });
        }
        let actual = self.session.revision();
        match expected.revision {
            Some(revision) if revision != actual => Err(CommandError::StaleRevision {
                expected: revision,
                actual,
            }
            .into()),
            _ => Ok(()),
        }
    }

    /// 開いている (最後に保存した) ファイル。まだ保存していなければ `None`。
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// 保存していない変更があるか: いまの履歴の位置が、最後に保存・読み込みしたときの位置と違うか。
    ///
    /// 編集すると違う位置になる。Undo / Redo で保存したときの位置に戻れば、また「変更なし」になる。
    /// 保存したときの位置に戻れなくなったら (そこから Undo して別の編集をした、古い履歴として捨てられた)、
    /// 次に保存するまで「変更あり」のまま。再生 (起動・停止) は位置を変えないので、変わらない。
    /// revision からは決めない (revision は Undo / Redo でも増える)。
    #[must_use]
    pub fn dirty(&self) -> bool {
        self.session.position() != self.saved
    }

    /// コマンドを実行する。`expected_revision` があれば、いまの revision がそれと同じときだけ実行する。
    /// `gesture` は、ジェスチャーの合言葉 ([`Session::dispatch_with`])。
    ///
    /// # Errors
    ///
    /// [`Session::dispatch_with`] が失敗したとき。その場合は何も変わらない。
    pub(crate) fn dispatch(
        &mut self,
        command: &Command,
        expected_revision: Option<Revision>,
        gesture: Option<&str>,
    ) -> Result<(), CommandError> {
        self.session
            .dispatch_with(command, expected_revision, gesture)
    }

    /// 編集コマンドの並びを、1 つのまとまりとして実行する ([`Session::transact`])。
    ///
    /// # Errors
    ///
    /// [`Session::transact`] が失敗したとき。その場合は何も変わらない。
    pub(crate) fn transact(
        &mut self,
        commands: &[Command],
        expected_revision: Option<Revision>,
        gesture: Option<&str>,
    ) -> Result<(), CommandError> {
        self.session.transact(commands, expected_revision, gesture)
    }

    /// 空のプロジェクトにする。保存していない変更は捨てる。再生は止まり、世代が進む。
    pub(crate) fn reset(&mut self) {
        *self = self.replaced_by(Session::default(), None);
    }

    /// ファイルを開く。再生の状態はファイルに入っていないので、開いた直後は何も鳴っていない
    /// (前のプロジェクトで鳴っていたものも止まる)。世代が進む。
    ///
    /// # Errors
    ///
    /// [`aoto_file::load`] が失敗したとき。その場合は何も変わらない。
    pub(crate) fn open(&mut self, path: &Path) -> Result<(), FileError> {
        let session = aoto_file::load(path)?;
        *self = self.replaced_by(session, Some(path.to_owned()));
        Ok(())
    }

    /// 保存する。`path` がなければ、いま開いているファイルに上書きする。
    ///
    /// # Errors
    ///
    /// 保存先がまだ決まっていないとき、[`aoto_file::save`] が失敗したとき。その場合は何も変わらない。
    pub(crate) fn save(&mut self, path: Option<&Path>) -> Result<(), FileError> {
        let path = path
            .or(self.path.as_deref())
            .ok_or(FileError::NoFileYet)?
            .to_owned();
        aoto_file::save(&path, &self.session)?;
        self.path = Some(path);
        self.saved = self.session.position();
        Ok(())
    }
}

/// プロジェクトファイル `path` を、アプリなしで読み書きするとき (CLI のファイルモード) の文書の名前。
///
/// ファイルの場所から決まる: 同じファイルなら、いつ実行しても同じ名前。別のファイルなら別の名前。
/// 場所は、フォルダのシンボリックリンクをたどったもので比べる (ファイルがまだなくても決まるよう、たどるのはフォルダまで)。
///
/// ファイルの中身が別のプロジェクトに置き換えられたこと (上書きコピーなど) は、名前からは分からない。
/// 分かるのは、起動中のアプリの文書だけ ([`Document::id`])。
#[must_use]
pub fn file_document(path: &Path) -> DocumentId {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let located = match (absolute.parent(), absolute.file_name()) {
        (Some(folder), Some(name)) => std::fs::canonicalize(folder)
            .map(|folder| folder.join(name))
            .unwrap_or(absolute),
        _ => absolute,
    };
    DocumentId::named(located.as_os_str().as_encoded_bytes())
}
