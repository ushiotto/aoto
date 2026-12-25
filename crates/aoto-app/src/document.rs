//! 開いている 1 つのプロジェクト。

use std::path::{Path, PathBuf};

use aoto_core::{Command, CommandError, Generation, Position, Revision, Session};
use aoto_file::recovery::{Origin, Recovered};
use aoto_file::{Belief, FileError, Identity};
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
    /// `path` のファイルを読んだ・最後に保存したときの、中身の指紋。保存は、ファイルがいまもこの中身のときだけ通る
    /// (違えば、ほかの誰かがそのあいだに保存している)。
    base: Option<Identity>,
    /// 最後に保存・読み込みしたとき (まだなら、作ったとき) の、履歴の中での位置。
    /// いまの位置がこれと違えば、保存していない変更がある ([`Document::dirty`])。
    /// `None` は、ファイルと同じ状態がどこにもない (いまのファイルのものではない記録から取り戻した): 保存するまで「変更あり」。
    saved: Option<Position>,
}

impl Document {
    /// まだどのファイルにも結びついていないプロジェクト。起動したアプリの、最初の文書。
    pub(crate) fn unsaved(session: Session) -> Self {
        Self::first(DocumentId::fresh(), session, None)
    }

    /// プロジェクトファイル `file` を、アプリなしで読んだもの (CLI のファイルモード)。
    /// どの文書かは、ファイルの場所で決まる ([`ProjectFile::document`])。
    pub(crate) fn on_file(file: &ProjectFile, session: Session) -> Self {
        Self::first(file.document(), session, Some(file.path().to_owned()))
    }

    fn first(id: DocumentId, session: Session, path: Option<PathBuf>) -> Self {
        Self {
            saved: Some(session.position()),
            session,
            id,
            generation: Generation::FIRST,
            path,
            base: None,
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
        Some(self.session.position()) != self.saved
    }

    /// この文書の、復旧用の記録の出どころ: どのファイルの、どの中身から続く作業か。
    pub(crate) fn origin(&self) -> Origin {
        Origin {
            path: self.path.clone(),
            base: self.base,
            saved: self.saved,
        }
    }

    /// いまの文書に替わる、次の文書の名前。
    pub(crate) fn next_id(&self) -> DocumentId {
        self.id.next()
    }

    /// 前の起動の記録から取り戻した状態を、いまの文書にする。再生は止まり、世代が進む。
    /// `matches` は、記録が始まったときのファイルの中身が、いまのファイルと同じか。違うなら、どの位置も「保存済み」ではない。
    pub(crate) fn recover(&mut self, recovered: Recovered, matches: bool) {
        let Recovered {
            origin, session, ..
        } = recovered;
        *self = Self {
            base: origin.base,
            saved: origin.saved.filter(|_| matches),
            ..self.replaced_by(session, origin.path)
        };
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
        let (session, identity) = aoto_file::load_identified(path)?;
        *self = Self {
            base: Some(identity),
            ..self.replaced_by(session, Some(path.to_owned()))
        };
        Ok(())
    }

    /// 保存する。`path` がなければ、いま開いているファイルに上書きする。
    ///
    /// 保存は、ディスクにあると信じている中身を添えて頼む ([`Belief`]): いま開いているファイルなら、読んだ・前に保存した
    /// ときの指紋。別の場所なら「そこにファイルはない」。違っていたら、何も書かずに断られる。
    /// `overwrite` なら、確かめずに置き換える。
    ///
    /// 続いているジェスチャーは、ここで終わる (ファイルにも残らない): 保存した状態は、いつも履歴の段の境目にあり、
    /// 保存のあとの編集が、同じ合言葉でも、保存の前の段にまとまらない (Undo で、保存した状態に戻れる)。
    ///
    /// # Errors
    ///
    /// 保存先がまだ決まっていないとき、[`aoto_file::save`] が失敗したとき。その場合は何も変わらない
    /// (ジェスチャーも続いたまま)。
    pub(crate) fn save(&mut self, path: Option<&Path>, overwrite: bool) -> Result<(), FileError> {
        let own = self.path.as_deref();
        let path = path.or(own).ok_or(FileError::NoFileYet)?.to_owned();
        let belief = match self.base.filter(|_| own == Some(path.as_path())) {
            _ if overwrite => Belief::Unchecked,
            Some(base) => Belief::Holds(base),
            None => Belief::Absent,
        };
        let written = self
            .session
            .end_gesture_with(|session| aoto_file::save(&path, session, belief))?;
        self.path = Some(path);
        self.base = Some(written);
        self.saved = Some(self.session.position());
        Ok(())
    }
}

/// アプリなしで読み書きするプロジェクトファイル (CLI のファイルモード) の、場所。
///
/// 場所は、作るときに 1 度だけ決める: フォルダのシンボリックリンクをたどったもの (ファイルがまだなくても決まるよう、
/// たどるのはフォルダまで)。読むのも、書くのも、文書の名前を決めるのも、この 1 つの場所から
/// (別々に決め直すと、そのあいだにリンクを付け替えられて、あるファイルの中身に別のファイルの名前が付く)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFile {
    path: PathBuf,
}

impl ProjectFile {
    /// `path` が、いま指している場所。
    #[must_use]
    pub fn at(path: &Path) -> Self {
        let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        let path = match (absolute.parent(), absolute.file_name()) {
            (Some(folder), Some(name)) => std::fs::canonicalize(folder)
                .map(|folder| folder.join(name))
                .unwrap_or(absolute),
            _ => absolute,
        };
        Self { path }
    }

    /// 決めた場所。読み書きは、ここに対して行う。
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 文書の名前。場所から決まる: 同じ場所なら、いつ実行しても同じ名前。別の場所なら別の名前。
    ///
    /// **名前が表すのは、場所だけ。** その場所のファイルが別のプロジェクトに置き換えられたこと (上書きコピー、
    /// 別のファイルへのリンクの付け替えなど) は、名前からは分からない。分かるのは、起動中のアプリの文書だけ
    /// ([`Document::id`])。
    #[must_use]
    pub fn document(&self) -> DocumentId {
        DocumentId::named(self.path.as_os_str().as_encoded_bytes())
    }
}

/// プロジェクトファイル `path` の、いまの場所から決まる文書の名前 ([`ProjectFile::document`])。
#[must_use]
pub fn file_document(path: &Path) -> DocumentId {
    ProjectFile::at(path).document()
}
