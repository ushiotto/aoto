//! 開いている 1 つのプロジェクト。

use std::path::{Path, PathBuf};

use aoto_core::{
    ClipId, Command, CommandError, Drawn, Generation, Hand, LineTarget, Performed, Position,
    Revision, Session,
};
use aoto_engine::plan::Dub;
use aoto_file::assets::Ready;
use aoto_file::recovery::{Entry, Landing, Origin, Recovered};
use aoto_file::{
    Belief, Contents, FileError, Files, Identity, KeyHome, LeftFile, LibraryHome, SoundHome,
    Target, LOCK_WAIT,
};
use aoto_ipc::{
    DocumentId, Expected, NotReopened, RecoveredNotes, RecoveredPerformance, RecoveredWork,
};
use aoto_pcm::Samples;

use crate::jobs::{Disk, COMMIT_WAIT};
use crate::{Acknowledged, Error};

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
    /// `base` のほかに、ファイルにあるかもしれない中身 ([`Origin::also`])。最後まで通った保存で、なくなる。
    also: Vec<Landing>,
    /// いま錠の外で `path` に書いている保存の、始めたときの位置。済むまでは、ファイルが前のままか、これになったか、分からない。
    writing: Vec<Position>,
    /// 前の起動の作業を取り戻した文書なら、その結果 (どの記録の、どこまでか)。
    recovered: Option<RecoveredWork>,
    /// 起動のときに開き直せなかった、前回のプロジェクト。文書の中身ではない: 編集しても、取り消しても変わらない。
    not_reopened: Option<NotReopened>,
    /// サンプラーが鳴らす音のうち、読み込んであるもの。プロジェクトの一部ではない (ファイルにも Undo にも入らない):
    /// 鳴らす側が、文書と一緒に受け取るためのもの。
    samples: Samples,
    /// 録っている途中の、まだ置いていないノート。[`samples`](Self::samples) と同じく、鳴らす側に渡すためだけのもの。
    dub: Option<Dub>,
    /// アプリが自分で書いた線 (`writing.rs`) だけが変えた revision の範囲。前のものを前提にした依頼も、通す。
    overtaken: Option<Overtaken>,
}

/// 手が書いた線だけが変えた、revision の範囲。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Overtaken {
    first: Revision,
    last: Revision,
    /// 書いた線。
    lines: Vec<(ClipId, LineTarget)>,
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
            also: Vec::new(),
            writing: Vec::new(),
            recovered: None,
            not_reopened: None,
            samples: Samples::NONE,
            dub: None,
            overtaken: None,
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

    /// サンプラーが鳴らす音のうち、読み込んであるもの。ここにない音のトラックは、無音で鳴らす。
    #[must_use]
    pub fn samples(&self) -> &Samples {
        &self.samples
    }

    pub(crate) fn lend(&mut self, samples: Samples) {
        self.samples = samples;
    }

    /// クリップに重ねて鳴らす、まだ置いていないノート。プロジェクトにも、Undo にも、ファイルにも入っていない。
    #[must_use]
    pub fn dub(&self) -> Option<&Dub> {
        self.dub.as_ref()
    }

    pub(crate) fn dub_over(&mut self, dub: Option<Dub>) {
        self.dub = dub;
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
        let only_written = |seen: Revision| {
            let own = self.overtaken.as_ref().filter(|own| own.last == actual);
            own.is_some_and(|own| own.first <= seen && seen <= actual)
        };
        match expected.revision {
            Some(revision) if revision != actual && !only_written(revision) => {
                Err(CommandError::StaleRevision {
                    expected: revision,
                    actual,
                }
                .into())
            }
            _ => Ok(()),
        }
    }

    /// アプリが、つまみの動きを `lines` に書いた。その前の revision は `before`。頼む側がまだ `before` を見ていても、そのあと
    /// 変わったのは、手が書いた線だけなので、断らない。
    pub(crate) fn overtake(&mut self, before: Revision, lines: Vec<(ClipId, LineTarget)>) {
        let last = self.session.revision();
        let known = self.overtaken.take().filter(|own| own.last == before);
        let mut own = known.unwrap_or(Overtaken {
            first: before,
            last,
            lines: Vec::new(),
        });
        own.last = last;
        own.lines.extend(lines);
        self.overtaken = Some(own);
    }

    pub(crate) fn overtaken(&self) -> Option<&Overtaken> {
        self.overtaken.as_ref()
    }

    /// 書いた線を、なかったことにする。`session` と `overtaken` は、書く前のもの。
    pub(crate) fn give_back(&mut self, session: Session, overtaken: Option<Overtaken>) {
        self.session = session;
        self.overtaken = overtaken;
    }

    /// つまみの動きを書いた線を入れる ([`Session::draw`])。
    ///
    /// # Errors
    ///
    /// [`Session::draw`] が失敗したとき。その場合は何も変わらない。
    pub(crate) fn draw(
        &mut self,
        lines: &[Drawn],
        launches: &Acknowledged,
    ) -> Result<(), CommandError> {
        let run = |session: &mut Session| session.draw(lines);
        self.session
            .with_settled_launches(&launches.report, launches.idle, run)
    }

    /// 演奏したものを曲に並べる ([`Session::perform`])。
    ///
    /// # Errors
    ///
    /// [`Session::perform`] が失敗したとき。その場合は何も変わらない。
    pub(crate) fn perform(
        &mut self,
        performed: &[Performed],
        lines: &[Drawn],
        launches: &Acknowledged,
    ) -> Result<(), CommandError> {
        let run = |session: &mut Session| session.perform(performed, lines).map(|_| ());
        self.session
            .with_settled_launches(&launches.report, launches.idle, run)
    }

    /// 弾いたノートを置く ([`Session::note`])。
    ///
    /// # Errors
    ///
    /// [`Session::note`] が失敗したとき。その場合は何も変わらない。
    pub(crate) fn note(
        &mut self,
        noted: &aoto_core::Noted,
        launches: &Acknowledged,
    ) -> Result<(), CommandError> {
        let run = |session: &mut Session| session.note(noted).map(|_| ());
        self.session
            .with_settled_launches(&launches.report, launches.idle, run)
    }

    /// `contents` を指す編集を断る ([`Session::bar`])。
    pub(crate) fn bar(&mut self, contents: std::collections::BTreeSet<Identity>) {
        self.session.bar(contents);
    }

    /// 手が `hands` に触った ([`Session::take_over`])。
    pub(crate) fn take_over(&mut self, hands: &[Hand]) {
        self.session.take_over(hands);
    }

    /// そのとき書いた線。そのあとほかの編集があれば、`None`。
    pub(crate) fn written_since(&self) -> Option<&[(ClipId, LineTarget)]> {
        let own = self.overtaken.as_ref()?;
        (own.last == self.session.revision()).then_some(&own.lines)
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
    ///
    /// 錠の外で保存を書いているあいだは、いまの状態が、前に保存したものとも、書いているものとも同じときだけ「変更なし」:
    /// 前に保存したところまで取り消しても、ファイルは、もう書いているほうになっているかもしれない。
    #[must_use]
    pub fn dirty(&self) -> bool {
        let now = self.session.position();
        Some(now) != self.saved || self.writing.iter().any(|own| *own != now)
    }

    /// この文書の、復旧用の記録の出どころ: どのファイルの、どの中身から続く作業か。
    pub(crate) fn origin(&self) -> Origin {
        Origin {
            path: self.path.clone(),
            base: self.base,
            saved: self.saved,
            also: self.also.clone(),
        }
    }

    /// 前の起動の作業を取り戻した文書なら、その結果。
    #[must_use]
    pub fn recovered(&self) -> Option<&RecoveredWork> {
        self.recovered.as_ref()
    }

    /// 起動のときに開き直せなかった、前回のプロジェクト。
    pub(crate) fn not_reopened(&self) -> Option<&NotReopened> {
        self.not_reopened.as_ref()
    }

    pub(crate) fn could_not_reopen(&mut self, note: NotReopened) {
        self.not_reopened = Some(note);
    }

    /// いまの文書に替わる、次の文書の名前。
    pub(crate) fn next_id(&self) -> DocumentId {
        self.id.next()
    }

    /// 前の起動の記録から取り戻した状態を、いまの文書にする。再生は止まり、世代が進む。
    /// `matches` は、記録が始まったときのファイルの中身が、いまのファイルと同じか。違うなら、どの位置も「保存済み」ではない。
    /// `journal` は、取り戻した記録の名前。
    pub(crate) fn recover(&mut self, journal: DocumentId, recovered: Recovered, matches: bool) {
        let Recovered {
            origin,
            session,
            entries,
            performance,
            notes,
            torn,
        } = recovered;
        *self = Self {
            base: origin.base,
            saved: origin.saved.filter(|_| matches),
            also: origin.also,
            recovered: Some(RecoveredWork {
                journal,
                entries,
                dropped_last_entry: torn,
                performance: performance.map(|own| RecoveredPerformance {
                    placed: own.laying.placed,
                    knobs: own.lines,
                    knobs_left_out: own.lines_left_out,
                    problem: own.problem.as_ref().map(ToString::to_string),
                    why: own.problem.map(Box::new),
                }),
                notes: notes.map(|own| {
                    let at = own.as_ref().ok();
                    RecoveredNotes {
                        notes: at.map_or(0, |at| at.notes),
                        scene: at.map(|at| at.scene),
                        problem: own.as_ref().err().map(ToString::to_string),
                        why: own.err().map(Box::new),
                    }
                }),
            }),
            ..self.replaced_by(session, origin.path)
        };
    }

    /// コマンドを実行する。前提は、先に [`Document::expect`] で確かめておく。
    /// `gesture` は、ジェスチャーの合言葉 ([`Session::dispatch_with`])。`launches` は、音声スレッドが当てた起動の依頼
    /// (当て終わったものを、先に消す)。
    ///
    /// # Errors
    ///
    /// [`Session::dispatch_with`] が失敗したとき。その場合は何も変わらない。
    pub(crate) fn dispatch(
        &mut self,
        command: &Command,
        gesture: Option<&str>,
        launches: &Acknowledged,
    ) -> Result<(), CommandError> {
        let run = |session: &mut Session| session.dispatch_with(command, None, gesture);
        self.session
            .with_settled_launches(&launches.report, launches.idle, run)
    }

    /// パッドで押したコマンドを実行する ([`Session::press`])。
    ///
    /// # Errors
    ///
    /// [`Session::press`] が失敗したとき。その場合は何も変わらない。
    pub(crate) fn press(
        &mut self,
        command: &Command,
        at: u64,
        launches: &Acknowledged,
    ) -> Result<(), CommandError> {
        let run = |session: &mut Session| session.press(command, at);
        self.session
            .with_settled_launches(&launches.report, launches.idle, run)
    }

    /// 編集コマンドの並びを、1 つのまとまりとして実行する ([`Session::transact`])。
    ///
    /// # Errors
    ///
    /// [`Session::transact`] が失敗したとき。その場合は何も変わらない。
    pub(crate) fn transact(
        &mut self,
        commands: &[Command],
        gesture: Option<&str>,
        launches: &Acknowledged,
    ) -> Result<(), CommandError> {
        let run = |session: &mut Session| session.transact(commands, None, gesture);
        self.session
            .with_settled_launches(&launches.report, launches.idle, run)
    }

    /// 空のプロジェクトにする。保存していない変更は捨てる。再生は止まり、世代が進む。
    pub(crate) fn reset(&mut self) {
        *self = self.replaced_by(Session::default(), None);
    }

    /// ファイルを開く。再生の状態はファイルに入っていないので、開いた直後は何も鳴っていない
    /// (前のプロジェクトで鳴っていたものも止まる)。世代が進む。
    /// `session` と `identity` は、`path` から読んだもの ([`crate::App::ahead`])。
    pub(crate) fn open(&mut self, path: &Path, session: Session, identity: Identity) {
        *self = Self {
            base: Some(identity),
            ..self.replaced_by(session, Some(path.to_owned()))
        };
    }

    /// 開いているファイルと、読んだか保存したときの中身。
    #[must_use]
    pub fn file(&self) -> (Option<PathBuf>, Option<Identity>) {
        (self.path.clone(), self.base)
    }

    /// `path` に保存するとき、ディスクにあると信じている中身。
    pub(crate) fn belief(&self, path: &Path, overwrite: Option<Identity>) -> Belief {
        let own = self.path.as_deref() == Some(path);
        match (overwrite, self.base.filter(|_| own)) {
            (Some(acknowledged), _) => Belief::Holds(acknowledged),
            (None, Some(base)) => Belief::Holds(base),
            (None, None) => Belief::Absent,
        }
    }

    /// いま `path` に保存したら書く中身の指紋。大きすぎるなら断る (ディスクには触らない)。長い準備の前に確かめるもの。
    pub(crate) fn writing(&self, path: &Path) -> Result<Identity, FileError> {
        aoto_file::writing(path, &self.session)
    }

    /// `path` への保存を始める: これから書く中身と、それを記録に書き留めるもの。
    ///
    /// 続いているジェスチャーは、ここで終わる (ファイルにも残らない): 保存した状態は、いつも履歴の段の境目にあり、
    /// 保存のあとの編集が、同じ合言葉でも、保存の前の段にまとまらない (Undo で、保存した状態に戻れる)。このあとで保存が断られても、
    /// 終わったまま: 記録には、もう始まったと書いてある。
    ///
    /// # Errors
    ///
    /// 大きすぎるとき。その場合は何も変わらない (ジェスチャーも続いたまま)。
    pub(crate) fn begin_save(&mut self, path: &Path) -> Result<(Contents, Entry), FileError> {
        let contents = self
            .session
            .end_gesture_with(|session| aoto_file::contents(path, session))?;
        let saving = Entry::Saving {
            path: path.to_owned(),
            writing: contents.identity(),
            saved: self.session.position(),
        };
        Ok((contents, saving))
    }

    /// いま `path` に書いている保存は、`writing` の位置のものだけ。
    pub(crate) fn is_written_by(&mut self, writing: Vec<Position>) {
        self.writing = writing;
    }

    /// 始めた保存 `saving` が、いまのファイルに書くかもしれないと、覚える。
    pub(crate) fn may_hold(&mut self, saving: &Entry) {
        let mut origin = self.origin();
        origin.see(saving);
        self.also = origin.also;
    }

    /// 始めた保存 ([`Document::begin_save`]) の `contents` を、`path` に書く。
    ///
    /// 保存は、ディスクにあると信じている中身を添えて頼む ([`Belief`]): いま開いているファイルなら、読んだ・前に保存した
    /// ときの指紋。別の場所なら「そこにファイルはない」。違っていたら、何も書かずに断られる。
    /// `overwrite` は、確かめたうえで置き換える版の指紋: ファイルがいまもその中身のときだけ、置き換える
    /// (この文書のファイルでも、別の場所でも)。「何があっても置き換える」はない。
    ///
    /// # Errors
    ///
    /// [`aoto_file::save()`] が失敗したとき。その場合は何も変わらない。
    ///
    /// 例外は [`FileError::NotDurable`] (置き換えは済んだが、書き出しを確かめられなかった): ファイルは、もう新しい中身。
    /// だから、開いているファイルと、その中身の指紋は、ディスクにいまあるものに合わせる (次の保存が、自分の書き込みと
    /// 競合しない)。「保存済み」にはしない: もう 1 度保存するまで、保存していない変更がある扱いのまま。電源が切れれば、前の中身が
    /// 戻るかもしれないので、それも覚えておく。
    ///
    /// `ready` は、準備で済ませたこと: 保存先を比べた結果 (そのときのままなら、読み直さない) と、保存先に写し終えた
    /// 音声ファイル。音声ファイルには、プロジェクトファイルより先に名前を付ける。
    /// 持っていけなかったものは、`left` に入る。
    /// `files` は、保存が頼むファイルシステム (ふだんは本物のディスク)。
    pub(crate) fn save(
        &mut self,
        files: &dyn Files,
        (path, contents): (&Path, &Contents),
        overwrite: Option<Identity>,
        ready: Option<(Target, Ready<Disk>)>,
        left: &mut Vec<LeftFile>,
    ) -> Result<(), FileError> {
        let belief = ready
            .as_ref()
            .map_or_else(|| self.belief(path, overwrite), |own| own.0.belief());
        let saved = match ready {
            Some((target, ready)) => {
                let own = (&self.session, contents);
                aoto_file::save_bringing(files, COMMIT_WAIT, path, own, target, ready, left)
            }
            None => aoto_file::save_contents(files, LOCK_WAIT, path, contents, belief),
        };
        let position = self.session.position();
        let (written, saved_at, outcome) = match saved {
            Ok(written) => (Some(written), Some(position), Ok(())),
            Err(error) => (error.written(), None, Err(error)),
        };
        if let Some(written) = written {
            self.took(&Tried {
                path,
                belief,
                written,
                saved: saved_at,
            });
        }
        outcome
    }

    /// 保存 `tried` が、ファイルを置き換えた。文書のファイルを、ディスクにいまあるものにする。書き出しを確かめられなかったなら
    /// ([`Tried::saved`] がない)、「保存済み」にはせず、前の中身が戻るかもしれないことも覚える ([`Document::save`])。
    pub(crate) fn took(&mut self, tried: &Tried<'_>) {
        let Tried {
            path,
            belief,
            written,
            saved,
        } = *tried;
        let own = self.path.as_deref() == Some(path);
        if saved.is_some() {
            self.also.clear();
        } else {
            let mut origin = self.origin();
            if !own {
                origin.also.clear();
            }
            let before = match belief {
                Belief::Holds(before) => Some(before),
                Belief::Absent | Belief::Unchecked => None,
            };
            let same = own && self.base == before;
            origin.may_hold(Landing {
                content: before,
                saved: self.saved.filter(|_| same),
            });
            self.also = origin.also;
        }
        self.path = Some(path.to_owned());
        self.base = Some(written);
        self.saved = saved;
        self.not_reopened = None;
    }
}

/// ファイルを置き換えた保存。
pub(crate) struct Tried<'a> {
    pub(crate) path: &'a Path,
    /// 置き換える前に、ディスクにあると信じていた中身。
    pub(crate) belief: Belief,
    pub(crate) written: Identity,
    /// 書いた状態の、履歴の中での位置。ディスクに届いたと確かめられなかったら `None`。
    pub(crate) saved: Option<Position>,
}

/// アプリなしで読み書きするプロジェクトファイル (CLI のファイルモード) の、場所。
///
/// 場所は、作るときに 1 度だけ決める: フォルダのシンボリックリンクをたどったもの (ファイルがまだなくても決まるよう、
/// たどるのはフォルダまで)。読むのも、書くのも、文書の名前を決めるのも、この 1 つの場所から
/// (別々に決め直すと、そのあいだにリンクを付け替えられて、あるファイルの中身に別のファイルの名前が付く)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFile {
    path: PathBuf,
    /// プリセットの依頼が使うライブラリ。
    library: Result<LibraryHome, String>,
    sounds: Result<SoundHome, String>,
    keys: Result<KeyHome, String>,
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
        let library = Err(crate::app::NO_LIBRARY.to_owned());
        let sounds = Err(crate::app::NO_SOUNDS.to_owned());
        Self {
            path,
            library,
            sounds,
            keys: Err(crate::app::NO_KEYS.to_owned()),
        }
    }

    /// 音のフォルダの設定と索引の場所を教える。[`crate::App::with_sounds`] と同じ。
    #[must_use]
    pub fn with_sounds(self, sounds: Result<SoundHome, String>) -> Self {
        Self { sounds, ..self }
    }

    /// 利用者のライブラリの場所を教える。[`crate::App::with_library`] と同じ。
    #[must_use]
    pub fn with_library(self, library: Result<LibraryHome, String>) -> Self {
        Self { library, ..self }
    }

    /// キーの割り当てのファイルの場所を教える。[`crate::App::with_keys`] と同じ。
    #[must_use]
    pub fn with_keys(self, keys: Result<KeyHome, String>) -> Self {
        Self { keys, ..self }
    }

    pub(crate) fn keys(&self) -> Result<KeyHome, String> {
        self.keys.clone()
    }

    pub(crate) fn sounds(&self) -> Result<SoundHome, String> {
        self.sounds.clone()
    }

    pub(crate) fn library(&self) -> Result<LibraryHome, String> {
        self.library.clone()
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
