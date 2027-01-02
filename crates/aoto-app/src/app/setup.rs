//! アプリを作る。

use crate::document::Document;
use crate::drive::Drive;
use crate::jobs::{Jobs, Line, Worker};
use crate::lane::Lane;
use crate::recording::{Recordings, Scribe};
use crate::recovery::{Journalist, Recovery};
use crate::samples::{Library, SampleLoader};
use crate::sound_side::Publish;
use crate::sounds::{Scanner, Scans};
use crate::speaker::Speaker;
use crate::{jobs, note_recording, song_recording, writing, App, Sound};
use aoto_core::Session;
use aoto_file::{Disk, Files, LibraryHome, SoundHome};
use std::path::Path;
use std::sync::Arc;

#[cfg(doc)]
use crate::{SAMPLE_BUDGET_BYTES, SYNC_EVERY};
#[cfg(doc)]
use aoto_ipc::{Protection, View};

impl App {
    /// `session` を、まだ保存していない文書として開いた状態から始める。
    ///
    /// `publish` は、音を鳴らす側へいまの状態を渡すためのもの ([`Sound::publish`])。ここで 1 度 (最初の状態)、そのあとは
    /// プロジェクト・再生の状態・世代のどれかが変わりうる依頼が通るたびに、ちょうど 1 度呼ばれる
    /// (失敗した依頼、読むだけの依頼、保存、音声の依頼では呼ばれない)。渡す先がなければ `|_| {}`。
    /// 音声の依頼は、どれも断る (音声デバイスを持つ側をつなぐのは [`App::with_sound`])。
    ///
    /// `publish` は [`App::execute`] の中から、`App` を `&mut` で借りたまま呼ばれる
    /// (アプリ本体では、`App` を入れた `Mutex` を持ったまま)。だから、`publish` の中では:
    ///
    /// - **`App` に戻らない。** 同じ `App` の `execute` や `document` を呼ぶ (その `Mutex` を取る) と、自分を待って止まる。
    /// - **待たない。** ファイル・通信・ほかのロックを待つあいだ、画面と CLI からの依頼がすべて止まる。
    ///
    /// 受け取った文書から要るものを写して、待たずに置ける場所 (待たない列など) に置くだけにする。
    ///
    /// 保存していない編集は、書き留めない ([`Protection::Off`])。書き留めるアプリは [`App::with_recovery`]。
    #[must_use]
    pub fn new(session: Session, publish: impl FnMut(&Document) + Send + 'static) -> Self {
        Self::with_sound(session, Publish(publish))
    }

    /// [`App::new`] と同じ。`sound` は、音声の依頼も受ける、音を鳴らす側 (アプリ本体の、音声デバイスを持つ側)。
    #[must_use]
    pub fn with_sound(session: Session, sound: impl Sound + 'static) -> Self {
        Self::opening(
            Arc::new(Disk),
            Document::unsaved(session),
            NO_RECOVERY_FOLDER,
            sound,
        )
    }

    /// [`App::with_sound`] に加えて、保存していない編集を `recovery` (フォルダ) に書き留める ([`App::with_recovery`])。
    /// フォルダを決められなかったのなら、その理由を渡す: 書き留めずに動き、応答にその理由を出す ([`App::unprotected`])。
    /// アプリ本体が使う。
    #[must_use]
    pub fn with_sound_and_recovery(
        session: Session,
        sound: impl Sound + 'static,
        recovery: Result<&Path, &str>,
    ) -> Self {
        match recovery {
            Ok(recovery) => {
                let mut app = Self::with_sound(session, sound);
                app.recovery = Recovery::open(recovery, Arc::new(Disk));
                app.recovery_area = Some(recovery.to_owned());
                app.hold_assets();
                app
            }
            Err(reason) => Self::opening(Arc::new(Disk), Document::unsaved(session), reason, sound),
        }
    }

    /// [`App::new`] と同じ。保存していない編集を書き留めない理由 (`reason`) を、応答に出す
    /// ([`Protection::Off`])。記録のフォルダを決められなかったアプリ本体が使う。
    #[must_use]
    pub fn unprotected(
        session: Session,
        reason: &str,
        publish: impl FnMut(&Document) + Send + 'static,
    ) -> Self {
        Self::opening(
            Arc::new(Disk),
            Document::unsaved(session),
            reason,
            Publish(publish),
        )
    }

    /// [`App::new`] に加えて、保存していない編集を `recovery` (フォルダ) に書き留める。
    ///
    /// フォルダは、このアプリだけのもの (プロジェクトファイルの隣ではなく、アプリの状態を置く場所)。
    /// 起動したときにそこにあった記録は、前の起動が残した、保存していない作業として [`View::recovery`] に並ぶ。
    ///
    /// - **大きさ。** 記録 1 つは、セッション 1 つぶん (プロジェクトファイルの大きさの上限まで) + 編集の行
    ///   (`aoto_file::recovery::LOG_LIMIT_BYTES` を超えたら、いまの状態から始め直す)。いまの文書の記録は 1 つで、
    ///   保存・新規・開くで消える。前の起動の記録は、取り戻すか捨てるまで残る。
    /// - **失われうる範囲。** 通った編集は、依頼に答える前に記録へ渡す。アプリのプロセスが落ちただけなら、通った編集は
    ///   1 つも失われない。電源が切れたときは、最後にディスクへ書き出したあとの編集が失われうる: 書き出すのは
    ///   編集 [`SYNC_EVERY`] 個ごとと、[`App::flush`] を呼んだとき。
    /// - 記録を書くのは、依頼を実行するスレッド (制御側)。音声スレッドは触らない。
    ///
    /// フォルダを使えなければ (作れない、aoto の記録のフォルダではない、ほかのアプリが使っている)、記録なしで動く
    /// ([`App::protection`] が [`Protection::Off`] と、その理由を言う)。
    #[must_use]
    pub fn with_recovery(
        session: Session,
        recovery: &Path,
        publish: impl FnMut(&Document) + Send + 'static,
    ) -> Self {
        Self::with_recovery_on(session, recovery, Disk, publish)
    }

    /// [`App::with_recovery`] を、ファイルシステム (`files`) を決めて行う: 記録の読み書きも、プロジェクトファイルの保存も、
    /// これに頼む。テストが、失敗を差し込んだものや、操作を数えるものを渡す。
    #[must_use]
    pub fn with_recovery_on(
        session: Session,
        recovery: &Path,
        files: impl Files + Clone + Send + Sync + 'static,
        publish: impl FnMut(&Document) + Send + 'static,
    ) -> Self {
        let mut app = Self::new(session, publish);
        app.recovery = Recovery::open(recovery, Arc::new(files.clone()));
        app.recovery_area = Some(recovery.to_owned());
        let mut app = app.with_files(files);
        app.hold_assets();
        app
    }

    /// ファイルの中身を、`files` を通して読み書きする (復旧用の記録は、作ったときのまま)。テストが、止まるディスクを渡すために使う。
    #[must_use]
    pub fn with_files(mut self, files: impl Files + Send + Sync + 'static) -> Self {
        self.files = Drive::new(Arc::new(files));
        self
    }

    /// `document` を開いた状態から始める。フォルダを押さえるのも、`files` を通す。
    pub(crate) fn opening(
        files: jobs::Disk,
        document: Document,
        unprotected: &str,
        sound: impl Sound + 'static,
    ) -> Self {
        let mut app = Self {
            document,
            sequence: 0,
            loads: None,
            sound: Speaker::new(sound),
            recovery: Err(unprotected.to_owned()),
            files: Drive::new(files),
            jobs: Jobs::new(),
            quitting: false,
            keeping: None,
            leaving: Vec::new(),
            going: aoto_file::assets::Going::default(),
            recovery_area: None,
            library: Library::new(),
            picture: None,
            waiting_look: None,
            looks: std::sync::Arc::default(),
            recordings: Recordings::new(),
            performing: song_recording::Performing::default(),
            notes: note_recording::NoteRecordings::default(),
            home: Err(NO_LIBRARY.to_owned()),
            sounds: Err(NO_SOUNDS.to_owned()),
            keys: Err(NO_KEYS.to_owned()),
            scans: Scans::default(),
            reads: Lane::new(Line::Reads),
            searches: Lane::new(Line::Searches),
            saves: crate::saves::Saves::default(),
            exports: Lane::new(Line::Exports),
            writer: writing::Writer::default(),
        };
        app.hold_assets();
        app.sound.publish(&mut app.document, &mut app.notes);
        app
    }

    /// 復旧用の記録の頭 (文書のまるごと) を書くことを `journalist` に任せる ([`Journalist`])。[`App::execute_apart`] で受けた編集は、
    /// 錠の外で書き終えるまで答えない。任せる先のないアプリは、編集の中で書く。記録を使わないアプリでは、何もしない。
    #[must_use]
    pub fn with_journalist(mut self, journalist: impl Journalist + 'static) -> Self {
        if let Ok(recovery) = &mut self.recovery {
            recovery.hand_to(Box::new(journalist));
        }
        self
    }

    /// 長い仕事の準備を `worker` に任せる ([`Worker`])。任せる先のないアプリは、依頼の中で続けて行う。
    #[must_use]
    pub fn with_worker(mut self, worker: impl Worker + 'static) -> Self {
        self.jobs.worker = Some(Box::new(worker));
        self
    }

    /// 利用者のライブラリの場所を教える (決められなかったのなら、その理由)。教えていないアプリは、プリセットの依頼を断る:
    /// テストが、利用者の本物のフォルダに触ることはない。
    #[must_use]
    pub fn with_library(mut self, home: Result<LibraryHome, String>) -> Self {
        self.home = home;
        self
    }

    /// 音のフォルダの設定と索引の場所を教える (決められなかったのなら、その理由)。教えていないアプリは、音のフォルダの依頼を断る。
    #[must_use]
    pub fn with_sounds(mut self, home: Result<SoundHome, String>) -> Self {
        self.sounds = home;
        self
    }

    /// 音のフォルダを見る仕事を `scanner` に任せる ([`Scanner`])。任せる先のないアプリは、依頼の中で続けて行う。
    #[must_use]
    pub fn with_scanner(mut self, scanner: impl Scanner + 'static) -> Self {
        self.scans.scanner = Some(Box::new(scanner));
        self
    }

    /// 録音を書くことを `scribe` に任せる ([`Scribe`])。任せる先のないアプリは、録音の依頼を断る。
    #[must_use]
    pub fn with_scribe(mut self, scribe: impl Scribe + 'static) -> Self {
        self.recordings.scribe = Some(Box::new(scribe));
        self
    }

    /// サンプラーが鳴らす音の読み込みを `loader` に任せる ([`SampleLoader`])。いま要る音は、合わせて `budget` バイトまで
    /// (アプリでは [`SAMPLE_BUDGET_BYTES`])。すぐに、いまの文書の音を読みはじめる。
    /// 任せる先のないアプリは、音を読み込まない (サンプラーのトラックは無音で、[`View::samples`] は空)。
    #[must_use]
    pub fn with_loader(mut self, loader: impl SampleLoader + 'static, budget: u64) -> Self {
        self.library.load_with(loader, budget);
        self.load_samples(false);
        self
    }
}

/// [`App::new`] で作ったアプリが、編集を書き留めない理由。
pub(crate) const NO_RECOVERY_FOLDER: &str = "this aoto was started without a recovery folder";

/// [`App::with_library`] を呼んでいないアプリが、プリセットを扱わない理由。
pub(crate) const NO_LIBRARY: &str = "this aoto was started without one";

/// [`App::with_sounds`] を呼んでいないアプリが、音のフォルダを扱わない理由。
pub(crate) const NO_SOUNDS: &str = "this aoto was started without a place to keep the list of them";

/// [`App::with_keys`] を呼んでいないアプリが、キーの割り当てを扱わない理由。
pub(crate) const NO_KEYS: &str = "this aoto was started without a place to keep them";
