use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::aftermath::Aftermath;
use crate::audio_clip::ClipCatalog;
use crate::change::{apply_all, Change, Direction};
use crate::command::{Command, CommandError, Route};
use crate::difference::Pending;
use crate::envelope::EnvelopeError;
use crate::exits::Exits;
use crate::history::{
    Dial, Grouping, History, InvalidHistory, Position, HISTORY_BYTE_BUDGET, MAX_GESTURE_BYTES,
};
use crate::identity::Identity;
use crate::ids::{AssetId, HostRef, IdAllocator, LineHome, Revision, MAX_COUNTER};
use crate::macros;
use crate::macros::MacroTarget;
use crate::mixer::MixCatalog;
use crate::names;
use crate::overrides::{hands_of, Hand};
use crate::parameters::Catalog;
use crate::performed::{Laying, Performed};
use crate::project::{InvalidProject, Location, Project};
use crate::runtime::{Before, LaunchReport, Runtime};
use crate::song::MAX_PARTS;
use crate::target::LineTargetRef;
use crate::value_error::ValueError;
#[cfg(feature = "proptest")]
use crate::{
    ids::{Host, TrackId},
    racks::Rack,
};

/// プロジェクトと Undo/Redo 履歴、それに再生の状態 ([`Runtime`])。
///
/// 保存ファイルの中身は、ここから再生の状態を除いたもの。再生の状態は JSON に書かれず、
/// 読んだ直後のセッションでは何も鳴っていない。Undo の履歴に入るのもプロジェクトだけ。
///
/// プロジェクトも再生の状態も、外から読めるだけで、書き換えられない。変えるには [`Session::dispatch`] を通す。
///
/// 新しいセッションは、空 ([`Session::default`]) かデモ ([`Session::demo`]) から始める。
/// すでにあるセッションのプロジェクトから、別のセッションを作り直す手段はない。作り直すと、
/// 次に配る ID と revision が巻き戻り、消えたものの ID をもう一度配ってしまうため。
/// セッションを写すには `clone`、ファイルを介すなら `aoto-file` (カウンタごと保存される) を使う。
///
/// ```compile_fail,E0599
/// let session = aoto_core::Session::demo();
/// let rebuilt = aoto_core::Session::new(session.project().clone());
/// ```
///
/// ```compile_fail,E0599
/// let project = aoto_core::Session::demo().into_project();
/// ```
///
/// ```
/// let session = aoto_core::Session::demo();
/// let copy = session.clone();
/// assert_eq!(copy.project(), &aoto_core::Project::demo());
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    project: Project,
    /// Undo / Redo の履歴。プロジェクトの写しではなく、変更を持つ ([`crate::history`])。
    pub(crate) history: History,
    revision: Revision,
    /// 次に配る ID。履歴の外にあるので、Undo しても戻らない (消えたものの ID を、別のものが使うことはない)。
    next_id: IdAllocator,
    /// 再生の状態。保存しない (読んだセッションは、何も鳴っていない状態から始まる)。
    #[serde(skip)]
    runtime: Runtime,
    /// 最後の編集で、手が触った値 ([`Session::hands`])。保存しない。
    #[serde(skip)]
    hands: LastHands,
    /// 最後の編集が、頼まれたことのほかに起こしたこと ([`Session::aftermath`])。保存しない。
    #[serde(skip)]
    aftermath: Aftermath,
    /// [`Session::unjoined_steps`]。保存しない。
    #[serde(skip)]
    unjoined: u64,
    /// [`Session::bar`]。保存しない。
    #[serde(skip)]
    barred: Barred,
}

/// いま片付けている中身。セッションの外で起きていることなので、比べるときは見ない。
#[derive(Debug, Clone, Default)]
struct Barred(BTreeSet<Identity>);

impl PartialEq for Barred {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// 実行の途中の段が、これより大きくなったら、途中でも前と後の違いにする (バイト)。
const PENDING_BYTES: usize = 64 * 1024 * 1024;

/// 最後の編集で手が触った値。いま起きたことの知らせで、セッションの中身ではないので、比べるときは見ない: 保存して開いたものは、
/// 保存する前と同じ。
#[derive(Debug, Clone, Default)]
struct LastHands(Vec<Hand>);

impl PartialEq for LastHands {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Default for Session {
    /// 空のプロジェクト。履歴は空、revision は 0、ID は 1 から配る。
    fn default() -> Self {
        Self::starting_from(Project::default())
    }
}

/// ある時点のプロジェクトと、その revision、再生の状態。`show` やコマンドの結果として返すもの。
/// JSON では、プロジェクトの項目と同じ階層に `revision` と `runtime` が並ぶ。
///
/// 2 つの表示のどちらが新しいかは、`revision` が大きいほう、同じなら `runtime.revision` が大きいほう
/// ([`Runtime`] の「revision」)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProjectView {
    pub revision: Revision,
    #[serde(flatten)]
    pub project: Project,
    /// 何が鳴っているか。
    pub runtime: Runtime,
    /// デバイスのパラメータの決まり (範囲・単位・既定値) の一覧。プロジェクトによらず同じ。
    #[cfg_attr(feature = "ts", ts(as = "Vec<crate::ParamDescriptor>"))]
    pub parameters: Catalog,
    /// ストリップとマスターの値の決まりの一覧。プロジェクトによらず同じ。
    #[cfg_attr(feature = "ts", ts(as = "Vec<crate::MixDescriptor>"))]
    pub mix_parameters: MixCatalog,
    /// オーディオクリップの値の決まりの一覧。プロジェクトによらず同じ。
    #[cfg_attr(feature = "ts", ts(as = "Vec<crate::ClipParamDescriptor>"))]
    pub clip_parameters: ClipCatalog,
}

/// つまみの動きを書いた線 1 つ ([`Session::draw`])。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawn {
    /// 線を書くコマンド ([`Command::EnvelopeSet`])。
    pub command: Command,
    /// 触り始める前の、履歴の位置。
    pub since: Position,
}

impl Session {
    /// 画面確認用のデモプロジェクト ([`Project::demo`]) から始める。履歴は空、revision は 0。
    #[must_use]
    pub fn demo() -> Self {
        Self::starting_from(Project::demo())
    }

    /// まだどのセッションにも属していない `project` から始める。ID は、`project` にあるものの続きから配る。
    fn starting_from(project: Project) -> Self {
        let next_id = IdAllocator::after(project.max_id());
        Self {
            project,
            history: History::default(),
            revision: Revision::default(),
            next_id,
            runtime: Runtime::default(),
            aftermath: Aftermath::default(),
            hands: LastHands::default(),
            unjoined: 0,
            barred: Barred::default(),
        }
    }

    /// 履歴のない写し。編集が通るかを、当ててみて確かめるためのもの: 同じ編集は、同じ ID の、同じプロジェクトになる。
    ///
    /// 上限までたまった履歴 (小さな編集が 10 万回ほど) は、写すのに 5〜10 ミリ秒かかる。
    #[must_use]
    pub fn without_history(&self) -> Self {
        Self {
            history: self.history.emptied(),
            project: self.project.clone(),
            revision: self.revision,
            next_id: self.next_id,
            runtime: self.runtime.clone(),
            hands: LastHands::default(),
            aftermath: Aftermath::default(),
            unjoined: self.unjoined,
            barred: self.barred.clone(),
        }
    }

    /// まとめて実行した段を、前と後の違いにできず、並べたまま残した回数 (このセッションを作るか開くかしてから)。
    ///
    /// いつも 0 のはず。0 でなければ、履歴は正しいまま大きくなっている: 違いの作り方 (`difference.rs`) の間違い。
    #[must_use]
    pub const fn unjoined_steps(&self) -> u64 {
        self.unjoined
    }

    /// 最後の編集 (Undo を含む) で、手が触った、トラックの値 ([`crate::Override`] の始まりと同じ決まり)。触った順。
    #[must_use]
    pub fn hands(&self) -> &[Hand] {
        &self.hands.0
    }

    /// `commands` を実行する手。通らないコマンドのものは、入らない。
    pub fn hands_of<'a>(&'a self, commands: &'a [Command]) -> impl Iterator<Item = Hand> + 'a {
        let hands = commands.iter().enumerate();
        hands.flat_map(|(index, own)| hands_of(&self.project, index, own))
    }

    /// `commands` が、手の動きを添えられる並びか: どれもつまみを動かすコマンドで、同じつまみを 2 度は動かさない。2 度動かすと、どの動きが
    /// どちらのものか決まらず、つまみでないコマンドの動きには、書くところがない。
    ///
    /// # Errors
    ///
    /// そうでないとき。
    pub fn check_hands(&self, commands: &[Command]) -> Result<(), CommandError> {
        let mut known: Vec<Hand> = Vec::with_capacity(commands.len());
        for (index, command) in commands.iter().enumerate() {
            if !command.turns_a_knob() {
                return Err(ValueError::NotAKnob { command: index + 1 }.into());
            }
            // 通らないコマンドは、実行のときに断られる。
            for hand in hands_of(&self.project, index, command) {
                let same = |own: &&Hand| (own.track, own.target) == (hand.track, hand.target);
                if let Some(first) = known.iter().find(same) {
                    return Err(ValueError::SameKnob {
                        first: first.command + 1,
                        second: index + 1,
                    }
                    .into());
                }
                known.push(hand);
            }
        }
        Ok(())
    }

    /// 最後の編集が、頼まれたことのほかに起こしたこと (外れたもの、置いてきたもの、もとに残ったもの)。次の編集 (Undo を含む) で空になる。
    #[must_use]
    pub const fn aftermath(&self) -> &Aftermath {
        &self.aftermath
    }

    /// 新しいものを `new` 個足す編集を、あと 1 つ受けられるか。revision・履歴の位置・ID のどれかが尽きるなら、エラー。
    ///
    /// ファイルを置いてから編集するとき ([`crate::Command::AssetAdd`]) に、置く前に確かめる。
    ///
    /// # Errors
    ///
    /// どれかが尽きるとき ([`CommandError::Exhausted`])。
    pub fn check_room_for_edit(&self, new: usize) -> Result<(), CommandError> {
        self.revision.next()?;
        self.history.fresh_position()?;
        let mut ids = self.next_id;
        (0..new).try_for_each(|_| ids.allocate::<AssetId>().map(|_| ()))
    }

    /// いまのプロジェクト。
    #[must_use]
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// いまの再生の状態 (何が鳴っているか)。
    #[must_use]
    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    /// いまのプロジェクトの revision。
    ///
    /// 成功した編集 ([`crate::CommandClass::Edit`]) 1 つごとに 1 増える。失敗したコマンドでは変わらない。
    /// 再生のコマンド (起動・停止) では変わらない: プロジェクトを変えないので。そちらは
    /// [`Runtime::revision`] が数える。
    /// Undo / Redo も成功した編集なので、中身が前と同じに戻っても revision は戻らずに増える。
    /// revision は「中身の名前」ではなく「何番めに見えた状態か」で、大きいほうが必ず新しい。
    /// ファイルにも保存されるので、開き直しても続きから数える。
    #[must_use]
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// いまのプロジェクトと revision、再生の状態の写し。
    #[must_use]
    pub fn view(&self) -> ProjectView {
        ProjectView {
            revision: self.revision,
            project: self.project.clone(),
            runtime: self.runtime.clone(),
            parameters: Catalog,
            mix_parameters: MixCatalog,
            clip_parameters: ClipCatalog,
        }
    }

    /// カウンタ (revision と、次に配る ID) が、コマンドで到達できる範囲にあるか。
    ///
    /// # Errors
    ///
    /// 上限 ([`MAX_COUNTER`]) を超えているとき。
    pub fn validate_counters(&self) -> Result<(), InvalidProject> {
        let whole = |problem: String| InvalidProject {
            location: Location::Project,
            problem,
        };
        if self.revision.get() > MAX_COUNTER {
            return Err(whole(format!(
                "the revision is {}, but it can be at most {MAX_COUNTER}",
                self.revision
            )));
        }
        let next = self.next_id.next();
        if !(1..=MAX_COUNTER + 1).contains(&next) {
            return Err(whole(format!(
                "the next id is {next}, but it must be between 1 and {}",
                MAX_COUNTER + 1
            )));
        }
        Ok(())
    }

    /// `project` (いまのプロジェクト) の ID が、すべてこのセッションが配ったものか。
    ///
    /// # Errors
    ///
    /// まだ配っていない ID (次に配る ID 以上のもの) を持っているとき。そのまま使うと、あとで同じ ID を配ってしまう。
    pub fn validate_ids_of(&self, project: &Project) -> Result<(), InvalidProject> {
        let next = self.next_id.next();
        match project.max_id().filter(|max| *max >= next) {
            Some(max) => Err(InvalidProject {
                location: Location::Project,
                problem: format!(
                    "it uses id {max}, but the next id to hand out is {next}: ids at or above it are not in use yet"
                ),
            }),
            None => Ok(()),
        }
    }

    /// 履歴の変更を、端から端まで適用して確かめる (ファイルから読んだセッションのためのもの)。
    /// いまのプロジェクトは、先に [`Project::validate`] と [`Session::validate_ids_of`] を通しておく。
    ///
    /// # Errors
    ///
    /// 変更がその時点の状態に合わないとき、適用した結果がコマンドでは作れない値になるとき、
    /// 履歴の途中で ID の指すものが替わっているとき、位置の番号が重なっているとき。
    pub fn validate_history(&self) -> Result<(), InvalidHistory> {
        self.history.validate(&self.project, self.next_id.next())
    }

    /// このセッションが指しうるアセットの中身すべて: いまのプロジェクトのものと、Undo / Redo で戻ってきうるもの。
    /// 別の場所へ保存するときに持っていくもの、使われていないファイルを消すときに残すものは、これで決まる。
    #[must_use]
    pub fn asset_contents(&self) -> std::collections::BTreeSet<crate::Identity> {
        let current = self.project.assets.iter().map(|asset| &asset.source);
        let sources = current.chain(self.history.assets());
        sources.map(|source| source.content).collect()
    }

    /// `contents` のファイルを、いま片付けている: 空に戻すまで、それを指す編集は断る ([`CommandError::SoundLeaving`])。
    ///
    /// Undo / Redo は、断らない。履歴だけが指すものも、片付けるものに入りうるが、失うものはない。仕事の前から履歴にあるなら、ファイルは、
    /// あれば仕事がそのまま使っていて (片付けるのは、仕事が置いたものだけ)、なければ、仕事がなかったときと同じ、ないまま。仕事の
    /// あいだに履歴に入ったなら、1 度はプロジェクトが指していたので、呼び手が残す。
    pub fn bar(&mut self, contents: BTreeSet<Identity>) {
        self.barred = Barred(contents);
    }

    /// `edit` がする変更。片付けている中身を指すなら断る。変更が指す中身は、履歴が数えるのと同じところ ([`Change::assets`]) から見るので、
    /// 音を指すコマンドを足しても、ここは漏れない。
    fn planned(
        &self,
        edit: &Command,
        next_id: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let planned = self.project.plan(edit, next_id)?;
        // 抜くほうは、指さない。替えるほうは、替えたあとのものだけ。
        let adds = |own: &&Change| !matches!(own, Change::AssetRemoved { .. });
        let named = planned.iter().filter(adds);
        let named = named.filter_map(|own| own.assets().into_iter().flatten().last());
        for source in named {
            if self.barred.0.contains(&source.content) {
                let name = source.name.clone();
                return Err(CommandError::SoundLeaving { name });
            }
        }
        Ok(planned)
    }

    /// Undo できる回数。
    #[must_use]
    pub fn undo_depth(&self) -> usize {
        self.history.undo_depth()
    }

    /// Redo できる回数。
    #[must_use]
    pub fn redo_depth(&self) -> usize {
        self.history.redo_depth()
    }

    /// 履歴 (Undo と Redo) が占める大きさの見積もり (バイト)。編集のあとは [`HISTORY_BYTE_BUDGET`] 以下
    /// (直前の編集 1 つだけで超えるときを除く)。プロジェクトの大きさではなく、変更の大きさで決まる。
    #[must_use]
    pub fn history_bytes(&self) -> usize {
        self.history.bytes()
    }

    /// いまの状態の、履歴の中での位置。同じ位置なら、プロジェクトの中身も同じ。
    ///
    /// 編集のたびに新しい位置になり、Undo / Redo で前後の位置へ動く。保存した時点の位置と比べれば、
    /// 保存してから変わったかどうかが分かる。revision とは別の数 (revision は Undo / Redo でも増える)。
    #[must_use]
    pub fn position(&self) -> Position {
        self.history.position()
    }

    /// 続いているジェスチャーを終えた状態で `write` を呼ぶ。`write` が失敗したら、ジェスチャーは続いたまま (何も変わらない)。
    ///
    /// 保存した状態を、あとの編集とまとめないためのもの: ジェスチャーを切らずに保存すると、保存の直後に同じ合言葉で
    /// 続けた編集が、保存の前の段にまとまり、保存した状態が Undo で通れなくなる。プロジェクトも revision も位置も変わらない。
    ///
    /// # Errors
    ///
    /// `write` が失敗したとき、その失敗をそのまま返す。通ったら、`write` が返したもの (保存した中身の指紋など) を返す。
    pub fn end_gesture_with<T, E>(
        &mut self,
        write: impl FnOnce(&Self) -> Result<T, E>,
    ) -> Result<T, E> {
        let open = self.history.take_gesture();
        let written = write(self);
        if written.is_err() {
            self.history.resume_gesture(open);
        }
        written
    }

    /// コマンドを実行する。
    ///
    /// 編集 ([`crate::CommandClass::Edit`]) はプロジェクトを変え、Undo の履歴に残り、revision を進める。
    /// 再生 ([`crate::CommandClass::Runtime`]) は再生の状態だけを変える。プロジェクトも履歴も revision も変わらない。
    ///
    /// プロジェクトが変わると (Undo / Redo を含む)、もうないクリップを鳴らしていたトラックは止まる。
    /// プロジェクトが変わったことで、新しく鳴り出すことはない。
    ///
    /// # Errors
    ///
    /// 指したものが存在しない、値が範囲外、戻す履歴がない、などのとき。その場合、状態は一切変わらない。
    pub fn dispatch(&mut self, command: &Command) -> Result<(), CommandError> {
        self.dispatch_with(command, None, None)
    }

    /// コマンドを実行する。`expected_revision` があれば、いまのプロジェクトの revision がそれと同じときだけ実行する。
    ///
    /// 画面や外のプログラムは、自分が見ていた状態の revision を添えることで、
    /// 「見ていない変更のあとの状態」にコマンドを当ててしまうことを防げる。
    /// 再生のコマンドでも同じ (番号で指したクリップが、見ていたものと同じであることを確かめられる)。
    ///
    /// # Errors
    ///
    /// revision が違うとき ([`CommandError::StaleRevision`])、[`Session::dispatch`] が失敗するとき。
    /// その場合、状態は一切変わらない。
    pub fn dispatch_expecting(
        &mut self,
        command: &Command,
        expected_revision: Option<Revision>,
    ) -> Result<(), CommandError> {
        self.dispatch_with(command, expected_revision, None)
    }

    /// コマンドを実行する。`gesture` があれば、その合言葉のジェスチャーの一部として実行する。
    ///
    /// つまみを動かしているあいだの編集のように、細かい編集がいくつも続くとき、呼ぶ側は同じ合言葉を付ける。
    /// 直前の履歴が同じ合言葉の編集で、今回が同じものの同じパラメータの書き換え (テンポ、同じトラックの Gain、
    /// 同じノートの位置、同じクリップの長さ、など) なら、履歴は 1 段のまま、あとの値だけが替わる:
    /// Undo 1 回で、ジェスチャーの前に戻る。つまみの値だけを書き換えるバッチどうしも、あとのバッチが前のつまみをすべて含めば、同じようにまとまる。
    /// そうでなければ (別のパラメータ、ほかのバッチ、足す・消す編集)、
    /// ふつうの編集と同じく新しい段になる。どちらでも revision は 1 進む。決まりの全体は [`crate::history`] の「ジェスチャー」。
    /// 合言葉は呼ぶ側が決める (コアは時計を持たない)。
    ///
    /// 続いている合言葉は、セッションと一緒に保存される。ファイルを 1 コマンドずつ編集する CLI は、
    /// 起動のたびに別のプロセスになるが、同じ合言葉を続けて付ければ 1 段にまとまる (そういう決まり)。
    /// ジェスチャーを切るのは、合言葉のない編集、別の合言葉の編集、Undo / Redo。再生のコマンドでは切れない。
    /// 保存した状態の上にまとめたくない呼び手 (アプリの「保存」) は、[`Session::end_gesture_with`] で切る。
    ///
    /// # Errors
    ///
    /// [`Session::dispatch_expecting`] が失敗するとき、合言葉が空か長すぎる ([`MAX_GESTURE_BYTES`]) とき、
    /// 合言葉を編集ではないコマンドに付けたとき ([`CommandError::GestureNeedsEdit`])。その場合、状態は一切変わらない。
    pub fn dispatch_with(
        &mut self,
        command: &Command,
        expected_revision: Option<Revision>,
        gesture: Option<&str>,
    ) -> Result<(), CommandError> {
        self.expect_revision(expected_revision)?;
        names::check(command)?;
        self.replay(command, gesture)
    }

    /// 前に通ったコマンドを、もう 1 度当てる (復旧用の記録)。[`Session::dispatch_with`] と同じだが、名前の決まり
    /// ([`crate::MAX_NAME_BYTES`] など) だけは確かめない: 決まりのなかったころに通った編集で、作業を取り戻せなくしない。
    ///
    /// # Errors
    ///
    /// [`Session::dispatch_with`] が、名前のほかのわけで失敗するとき。その場合、状態は一切変わらない。
    pub fn replay(&mut self, command: &Command, gesture: Option<&str>) -> Result<(), CommandError> {
        let not_in_a_gesture = || match gesture {
            Some(_) => Err(CommandError::GestureNeedsEdit),
            None => Ok(()),
        };
        match command.route() {
            Route::Edit(_) => {
                self.commit(std::slice::from_ref(command), Grouping::Gesture(gesture))
            }
            Route::Runtime(runtime) => {
                not_in_a_gesture()?;
                self.runtime.apply(&self.project, runtime, None)
            }
            Route::Undo => {
                not_in_a_gesture()?;
                self.step(History::undo)
            }
            Route::Redo => {
                not_in_a_gesture()?;
                self.step(History::redo)
            }
        }
    }

    /// パッドで押した再生のコマンドを実行する。[`Session::dispatch`] と同じで、起動の依頼が、押した時刻 `pressed`
    /// (ホストの時計、ナノ秒) を持つところだけが違う ([`crate::LaunchRequest::pressed`])。編集には、時刻は関わらない。
    ///
    /// # Errors
    ///
    /// [`Session::dispatch`] が失敗するとき。その場合、状態は一切変わらない。
    pub fn press(&mut self, command: &Command, pressed: u64) -> Result<(), CommandError> {
        match command.route() {
            Route::Runtime(runtime) => self.runtime.apply(&self.project, runtime, Some(pressed)),
            Route::Edit(_) | Route::Undo | Route::Redo => self.dispatch(command),
        }
    }

    /// 音声エンジンの報告にしたがって、用の済んだ起動・停止の依頼を消し、フォローアクションで進んだぶんを書き写す。何を鳴らすかも、プロジェクトも、どの revision も変えない。
    /// `idle` は、受け取るエンジンがいまは無い (音声の流れが開いていない) とき。
    pub fn settle_launches(&mut self, report: &LaunchReport, idle: bool) {
        self.runtime = self.runtime.settled(&self.project, report, idle);
    }

    /// 報告 `report` のところまで進んだ、再生の状態。セッションは変えない: 読むだけの答え (画面と CLI が見るもの、
    /// いま鳴っているものの書き出し) を、鳴っているものの表示と同じ報告から作るため。
    #[must_use]
    pub fn runtime_as_of(&self, report: &LaunchReport) -> Runtime {
        self.runtime.settled(&self.project, report, false)
    }

    /// 用の済んだ依頼を消してから ([`settle_launches`](Self::settle_launches))、`run` を実行する。`run` が失敗したら、
    /// 消した依頼も戻す: 失敗した依頼は、何も変えない。
    ///
    /// # Errors
    ///
    /// `run` が失敗したとき。
    pub fn with_settled_launches<T, E>(
        &mut self,
        report: &LaunchReport,
        idle: bool,
        run: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        let before = self.runtime.clone();
        self.settle_launches(report, idle);
        let result = run(self);
        if result.is_err() {
            self.runtime = before;
        }
        result
    }

    /// 編集コマンドの並びを、1 つのまとまり (トランザクション) として実行する。
    ///
    /// コマンドは順に適用され、あとのコマンドは前のコマンドの結果を見る (足したトラックに、続けてクリップを置ける)。
    /// すべて通ったときだけ確定し、そのとき履歴は 1 段、revision は 1、再生の状態の合わせ直しも 1 度だけ:
    /// Undo 1 回で、まとまりの前に戻る。1 つでも通らなければ、何も変わらない (途中まで適用したぶんも戻る)。
    ///
    /// `expected_revision` と `gesture` は [`Session::dispatch_with`] と同じ。
    ///
    /// # Errors
    ///
    /// 並びが空のとき ([`CommandError::EmptyBatch`])、通らないコマンドがあるとき
    /// (コマンドが 2 つ以上なら、[`CommandError::InBatch`] が何番めかと理由を持つ。編集ではないコマンドは [`CommandError::NotAnEdit`])、
    /// revision が違うとき、合言葉が空か長すぎるとき。その場合、状態は一切変わらない。
    pub fn transact(
        &mut self,
        commands: &[Command],
        expected_revision: Option<Revision>,
        gesture: Option<&str>,
    ) -> Result<(), CommandError> {
        self.expect_revision(expected_revision)?;
        for (index, command) in commands.iter().enumerate() {
            names::check(command).map_err(|error| match commands {
                [_] => error,
                _ => CommandError::InBatch {
                    position: index + 1,
                    source: Box::new(error),
                },
            })?;
        }
        self.replay_batch(commands, gesture)
    }

    /// 前に通ったまとまりを、もう 1 度当てる。[`Session::transact`] と、[`Session::replay`] と同じところだけが違う。
    ///
    /// # Errors
    ///
    /// [`Session::transact`] が、名前のほかのわけで失敗するとき。その場合、状態は一切変わらない。
    pub fn replay_batch(
        &mut self,
        commands: &[Command],
        gesture: Option<&str>,
    ) -> Result<(), CommandError> {
        if commands.is_empty() {
            return Err(CommandError::EmptyBatch);
        }
        self.commit(commands, Grouping::Gesture(gesture))
    }

    /// つまみの動きを書いた線 `lines` を入れる。どの線も、触り始める前の位置よりあとの、同じつまみの書き換えと合わせて、全部で Undo の
    /// 1 段になる ([`crate::history`] の「つまみの動きを書いた線」)。続いているジェスチャーは、ここで終わる。
    ///
    /// # Errors
    ///
    /// 線を書くコマンドではないとき、[`Session::transact`] が失敗するとき。その場合、状態は一切変わらない。
    pub fn draw(&mut self, lines: &[Drawn]) -> Result<(), CommandError> {
        if lines.is_empty() {
            return Err(CommandError::EmptyBatch);
        }
        let mut turned = Vec::with_capacity(lines.len());
        for Drawn { command, since } in lines {
            let Command::EnvelopeSet { track, target, .. } = command else {
                return Err(CommandError::NotAnEdit);
            };
            let track = track.track().ok_or(EnvelopeError::OnMaster)?;
            turned.extend(self.turned(track.into(), *target, *since)?);
        }
        let commands: Vec<Command> = lines.iter().map(|own| own.command.clone()).collect();
        self.commit(&commands, Grouping::Since(&turned))
    }

    /// `track` の `target` を書いた線と、合わせて 1 段にするつまみ: 先と、それを回すマクロ。
    fn turned(
        &self,
        track: HostRef,
        target: LineTargetRef,
        since: Position,
    ) -> Result<Vec<(Dial, Position)>, CommandError> {
        let own = self.project.chain(track)?;
        let target = match target.straight() {
            Ok(target) => self.project.line_target(track, target)?,
            // マクロを回した段は、位置と、先の値のすべてを書いている。
            Err(target) => {
                let turned = self.project.find_macro(track, target)?;
                let values = turned.targets.iter().map(MacroTarget::place);
                let dials = values.map(|target| Dial::value_of(own.id, target));
                let dials = dials.chain([Dial::Macro(turned.id)]);
                return Ok(dials.map(|own| (own, since)).collect());
            }
        };
        // 集める段は、ラックの表を変えていない。だから、いま先を回すマクロが、そのときに回したもの。
        let turning = macros::turning(own.racks, target).map(|own| Dial::Macro(own.id));
        let dials = [Some(Dial::value_of(own.id, target)), turning];
        Ok(dials
            .into_iter()
            .flatten()
            .map(|own| (own, since))
            .collect())
    }

    /// 演奏したもの `performed` を、曲に並べる ([`crate::performed`])。`lines` は、そのあいだのつまみの動きを書いた、曲の時間の線。
    /// どの線も、触り始める前の位置よりあとの、同じつまみの書き換えと合わせて ([`Session::draw`] と同じ)、全部で Undo の 1 段。
    /// 続いているジェスチャーは、ここで終わる。
    ///
    /// # Errors
    ///
    /// 変わるものが 1 つもないとき ([`CommandError::EmptyBatch`])、曲の上限を超えるとき、`lines` に、曲の線を書くのではないコマンドか、
    /// 通らないものがあるとき。その場合、状態は一切変わらない。
    pub fn perform(
        &mut self,
        performed: &[Performed],
        lines: &[Drawn],
    ) -> Result<Laying, CommandError> {
        let revision = self.revision.next()?;
        let position = self.history.fresh_position()?;
        let before = Before::of(&self.project, self.next_id.next());
        let parts = self.project.parts();
        let mut next_id = self.next_id;
        let mut turned = Vec::with_capacity(lines.len());
        for Drawn { command, since } in lines {
            let Command::EnvelopeSet {
                track,
                scene: LineHome::Song,
                target,
                ..
            } = command
            else {
                return Err(CommandError::NotAnEdit);
            };
            turned.extend(self.turned(*track, *target, *since)?);
        }
        let (mut changes, laying) = self.project.performed(performed, &mut next_id)?;
        apply_all(&changes, &mut self.project, Direction::Forward)?;
        for Drawn { command, .. } in lines {
            let planned = match command.route() {
                Route::Edit(edit) => self.planned(edit, &mut next_id),
                Route::Undo | Route::Redo | Route::Runtime(_) => Err(CommandError::NotAnEdit),
            };
            let applied = planned.and_then(|planned| {
                apply_all(&planned, &mut self.project, Direction::Forward).map(|()| planned)
            });
            match applied {
                Ok(planned) => changes.extend(planned),
                Err(error) => {
                    apply_all(&changes, &mut self.project, Direction::Back)?;
                    return Err(error);
                }
            }
        }
        if changes.iter().all(Change::changes_nothing) {
            return Err(CommandError::EmptyBatch);
        }
        let now = self.project.parts();
        if now > MAX_PARTS && now > parts {
            apply_all(&changes, &mut self.project, Direction::Back)?;
            return Err(CommandError::TooManyParts { found: now });
        }
        self.next_id = next_id;
        let grouping = if turned.is_empty() {
            Grouping::Gesture(None)
        } else {
            Grouping::Since(&turned)
        };
        self.history
            .record(position, changes, grouping, HISTORY_BYTE_BUDGET);
        self.project_changed(revision, &before);
        Ok(laying)
    }

    /// 手が `hands` に触った: いま鳴っている線から、手のものにする ([`crate::Override`])。値を変えた編集なら、もうなっている。
    pub fn take_over(&mut self, hands: &[Hand]) {
        self.runtime.take_over(&self.project, hands);
    }

    fn expect_revision(&self, expected_revision: Option<Revision>) -> Result<(), CommandError> {
        match expected_revision.filter(|expected| *expected != self.revision) {
            Some(expected) => Err(CommandError::StaleRevision {
                expected,
                actual: self.revision,
            }),
            None => Ok(()),
        }
    }

    /// 編集の並びを適用し、すべて通ったら確定する。確定の前に、失敗しうることをすべて済ませる:
    /// 番号 (revision・位置・ID) の確保、どのコマンドも編集であること、すべてのコマンドの検査と適用。
    /// 確定は、確保した番号を書き込み、履歴に 1 段残し、再生の状態を 1 度合わせ直すだけで、失敗しない。
    ///
    /// 途中の状態は `self.project` に直に作る (プロジェクトの写しを作らない)。通らないコマンドがあれば、
    /// それまでの変更を逆向きに適用して元に戻す。ID・revision・履歴・再生の状態は、確定まで触らない。
    fn commit(&mut self, commands: &[Command], grouping: Grouping<'_>) -> Result<(), CommandError> {
        let gesture = match grouping {
            Grouping::Gesture(gesture) => gesture,
            Grouping::Since(_) => None,
        };
        if gesture.is_some_and(|key| key.is_empty() || key.len() > MAX_GESTURE_BYTES) {
            return Err(ValueError::GestureKey.into());
        }
        let revision = self.revision.next()?;
        let position = self.history.fresh_position()?;
        let before = Before::of(&self.project, self.next_id.next());
        let parts = self.project.parts();
        let mut next_id = self.next_id;
        let mut pending = Pending::new(PENDING_BYTES);
        let mut aftermath = Aftermath::default();
        let exits = Exits::of(&self.project);
        let mut hands = Vec::new();
        for (index, command) in commands.iter().enumerate() {
            let touched = hands_of(&self.project, index, command);
            let applied = match command.route() {
                Route::Edit(edit) => self.planned(edit, &mut next_id).and_then(|planned| {
                    aftermath.note(&self.project, command, &planned);
                    apply_all(&planned, &mut self.project, Direction::Forward).map(|()| planned)
                }),
                Route::Undo | Route::Redo | Route::Runtime(_) => Err(CommandError::NotAnEdit),
            };
            match applied {
                Ok(planned) => {
                    aftermath.note_after(&self.project, command);
                    // 割り当てたつまみは、同じ回しで動かしたほかの先も、いまの値のまま並べて送る。それは、動かしたことにしない。
                    let moved = |own: &Hand| commands.len() == 1 || own.moved_in(&self.project);
                    hands.extend(touched.into_iter().map(|own| Hand {
                        moved: moved(&own),
                        ..own
                    }));
                    pending.add(planned, &self.project);
                }
                Err(error) => {
                    apply_all(pending.changes(), &mut self.project, Direction::Back)?;
                    return Err(match commands {
                        [_] => error,
                        _ => CommandError::InBatch {
                            position: index + 1,
                            source: Box::new(error),
                        },
                    });
                }
            }
        }
        // 中身の数は、まとまりの最後の姿で見る。前から超えている文書でも、増やさない編集は通す。
        let now = self.project.parts();
        if now > MAX_PARTS && now > parts {
            apply_all(pending.changes(), &mut self.project, Direction::Back)?;
            return Err(CommandError::TooManyParts { found: now });
        }
        let (changes, unjoined) = pending.close(&self.project, commands.len() > 1);
        self.unjoined += unjoined;
        self.next_id = next_id;
        self.history
            .record(position, changes, grouping, HISTORY_BYTE_BUDGET);
        self.project_changed(revision, &before);
        aftermath.note_whole(&exits, &self.project);
        let turned: Vec<Hand> = hands.iter().filter(|own| own.moved).copied().collect();
        self.runtime.take_over(&self.project, &turned);
        self.aftermath = aftermath;
        self.hands = LastHands(hands);
        Ok(())
    }

    /// テスト用: `host` のラックの表を `make` が作るものにする、Undo できる 1 段。
    ///
    /// コマンドでは作れない形と、決まりに合わない表のため。`proptest` を有効にしたときだけあるので、アプリと CLI からは呼べない
    /// (`aoto-harness` の `no_product_crate_turns_on_the_test_generators`)。
    #[cfg(feature = "proptest")]
    pub(crate) fn put_racks(
        &mut self,
        host: Host<TrackId>,
        before: Vec<Rack>,
        make: impl FnOnce(&mut IdAllocator) -> Result<Vec<Rack>, CommandError>,
    ) -> Result<(), CommandError> {
        let revision = self.revision.next()?;
        let position = self.history.fresh_position()?;
        let mut next_id = self.next_id;
        let changes = vec![Change::Racks {
            track_id: host,
            before,
            after: make(&mut next_id)?,
        }];
        let was = Before::of(&self.project, self.next_id.next());
        apply_all(&changes, &mut self.project, Direction::Forward)?;
        self.next_id = next_id;
        let grouping = Grouping::Gesture(None);
        self.history
            .record(position, changes, grouping, HISTORY_BYTE_BUDGET);
        self.project_changed(revision, &was);
        Ok(())
    }

    /// Undo か Redo を 1 つ行う。
    fn step(
        &mut self,
        step: impl FnOnce(&mut History, &mut Project) -> Result<(), CommandError>,
    ) -> Result<(), CommandError> {
        let revision = self.revision.next()?;
        let before = Before::of(&self.project, self.next_id.next());
        step(&mut self.history, &mut self.project)?;
        self.project_changed(revision, &before);
        Ok(())
    }

    /// プロジェクトを変えたあとに必ず通る (確定 1 つにつき 1 度)。revision を進め、もうないクリップを鳴らしていたトラックを止め、
    /// 消えたトラックを記録する。`before` は、変える前にあったもの ([`Before::of`])。
    fn project_changed(&mut self, revision: Revision, before: &Before) {
        self.revision = revision;
        self.aftermath = Aftermath::default();
        self.hands = LastHands::default();
        self.runtime.reconcile(before, &self.project);
    }
}
