//! 開いている 1 つのプロジェクト。

use std::path::{Path, PathBuf};

use aoto_core::{Command, CommandError, Generation, Position, Revision, Session};
use aoto_file::FileError;

/// アプリが開いている 1 つのプロジェクト。どのファイルか、保存していない変更があるかを覚えている。
///
/// 外からは読めるだけ。作るのも変えるのも [`crate::App`] だけで、変える入口は [`crate::App::execute`] しかない
/// (`Default` を付けない: 付けると、外で作れてしまう)。
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    session: Session,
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
    /// まだどのファイルにも結びついていないプロジェクト。
    pub(crate) fn unsaved(session: Session) -> Self {
        Self {
            saved: session.position(),
            session,
            generation: Generation::FIRST,
            path: None,
        }
    }

    /// `path` から読んだばかりのプロジェクト。
    pub(crate) fn read_from(path: &Path, session: Session) -> Self {
        Self {
            path: Some(path.to_owned()),
            ..Self::unsaved(session)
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
        *self = Self {
            generation: self.generation.next(),
            ..Self::unsaved(Session::default())
        };
    }

    /// ファイルを開く。再生の状態はファイルに入っていないので、開いた直後は何も鳴っていない
    /// (前のプロジェクトで鳴っていたものも止まる)。世代が進む。
    ///
    /// # Errors
    ///
    /// [`aoto_file::load`] が失敗したとき。その場合は何も変わらない。
    pub(crate) fn open(&mut self, path: &Path) -> Result<(), FileError> {
        let session = aoto_file::load(path)?;
        *self = Self {
            generation: self.generation.next(),
            ..Self::read_from(path, session)
        };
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
