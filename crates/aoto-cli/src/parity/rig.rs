//! 同じ依頼を、`--live`・直の `App::execute`・ファイルモードで実行し、比べる。

use super::*;

pub(crate) const FIX: &str =
    "状態を変える経路は aoto_app::App::execute だけです。CLI (crates/aoto-cli/src/main.rs) は \
    依頼を作って aoto_app::execute_on_file か起動中のアプリに渡すだけにし、ここで見つかった違いは \
    crates/aoto-app か、CLI の書き方 (parity/words.rs) を直してください。";

/// 同じ依頼を 3 通りに実行する台: 起動中のアプリへの `aoto --live`、手本の `App::execute`、
/// プロジェクトファイルへの `aoto --project`。どれも同じ中身 (デモ) から始め、別々のフォルダを使う。
pub(crate) struct Rig {
    pub(crate) live: LiveApp,
    pub(crate) live_side: Side,
    pub(crate) direct: App,
    pub(crate) direct_side: Side,
    pub(crate) file_side: Side,
    /// ファイルモードが書き換えているプロジェクトファイル。アプリが別のプロジェクトに替わるたびに、別のファイルにする。
    pub(crate) file: PathBuf,
    pub(crate) files_used: usize,
    pub(crate) _workspace: Workspace,
}

/// 前の起動が残した記録を `file` に置く: デモから始めて、テンポを 2 度変えたところで落ちた、まだ保存していなかった文書。
pub(crate) fn left_by_a_crash(file: &Path) {
    use aoto_file::recovery::{Entry, Journal, Origin};
    let session = Session::demo();
    let origin = Origin {
        path: None,
        base: None,
        saved: Some(session.position()),
    };
    let mut journal = Journal::create(&aoto_file::Disk, file, &origin, &session).expect("journal");
    for bpm in [101.0, 102.0] {
        let entry = Entry::Dispatch {
            command: Command::TempoSet { bpm },
            gesture: None,
        };
        journal.append(&aoto_file::Disk, &entry).expect("append");
    }
    // 最後に書いた時刻も一覧に出る。どの側の記録も、同じ時刻にそろえる。
    let written = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    std::fs::File::options()
        .write(true)
        .open(file)
        .and_then(|journal| journal.set_modified(written))
        .expect("the time of the last write");
}

/// テスト 1 回ぶんの作業フォルダ。
pub(crate) struct Workspace {
    pub(crate) dir: PathBuf,
}

impl Workspace {
    pub(crate) fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aoto-cli-parity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        Self { dir }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    pub(crate) fn start() -> Self {
        let workspace = Workspace::new();
        let side = |name: &str| Side::new(workspace.dir.join(name));
        let (live_side, direct_side, file_side) = (side("live"), side("direct"), side("file"));
        // どちらのアプリにも、前の起動が残した同じ記録が 2 つある (まだ保存していなかった文書の作業)。
        let recovery = |name: &str| {
            let dir = workspace.dir.join(name);
            // フォルダは、アプリが作るとおりに作る (この利用者だけのフォルダ。aoto のものだという印つき)。
            drop(App::with_recovery(Session::default(), &dir, |_| {}));
            for journal in &JOURNALS[..2] {
                left_by_a_crash(&dir.join(format!("{journal}.journal")));
            }
            dir
        };
        let app = recovering_app(&recovery("live-recovery"))
            .with_library(Ok(live_side.library()))
            .with_sounds(Ok(live_side.sounds()));
        let live = LiveApp::serving(workspace.dir.join("app.sock"), app);
        let direct = recovering_app(&recovery("direct-recovery"));
        let mut direct = direct
            .with_library(Ok(direct_side.library()))
            .with_sounds(Ok(direct_side.sounds()));

        let open = Request::Open {
            path: SEED.into(),
            expected: Expected::NOTHING,
        };
        let on_live = arguments(&live_side.resolve(&open));
        run_with(&cli(&["--live"], &on_live), &live.socket).expect("open");
        direct.execute(&direct_side.resolve(&open)).expect("open");
        let mut rig = Self {
            live,
            live_side,
            direct,
            direct_side,
            file: file_side.path(SEED),
            file_side,
            files_used: 0,
            _workspace: workspace,
        };
        rig.follow(Some(&open));
        rig
    }

    /// アプリが別のプロジェクトに替わったので、ファイルモードも別のファイルで続ける。
    /// 開いたのなら、アプリが開いたファイルの写し。新規なら、まだないファイル (空のプロジェクトとして読まれる)。
    /// アプリのメモリの中身は写さない: そろえ直すと、ファイルモードが書き損ねた履歴が隠れる。
    pub(crate) fn follow(&mut self, opened: Option<&Request>) {
        self.files_used += 1;
        self.file = self
            .file_side
            .path(&format!("project-{}.aoto", self.files_used));
        if let Some(Request::Open { path, .. }) = opened.map(|open| self.live_side.resolve(open)) {
            // 音声ファイルのフォルダも、プロジェクトと一緒に写す。
            let assets = |file: &Path| PathBuf::from(format!("{}.assets", file.display()));
            for entry in std::fs::read_dir(assets(&path))
                .into_iter()
                .flatten()
                .flatten()
            {
                let to = assets(&self.file);
                std::fs::create_dir_all(&to).expect("assets");
                std::fs::copy(entry.path(), to.join(entry.file_name())).expect("copy");
            }
            std::fs::copy(path, &self.file).expect("copy");
        }
    }

    /// ファイルモードのファイルの、いまの中身。まだなければ、空のプロジェクトを保存したときの中身。
    pub(crate) fn file_bytes(&self) -> Vec<u8> {
        std::fs::read(&self.file).unwrap_or_else(|_| saved_form(&Session::default()))
    }

    /// 依頼を 1 つ、CLI を通さずに実行する。返すのは、そのあとのセッション。
    pub(crate) fn direct(&mut self, request: &Request) -> &Session {
        let document = self.direct.document().id();
        let request = aim(&self.direct_side.resolve(request), document);
        // 表には、断られる依頼も載っている。
        let _ = self.direct.execute(&request);
        self.direct.document().session()
    }
}
