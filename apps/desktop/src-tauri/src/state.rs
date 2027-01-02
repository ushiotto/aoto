//! アプリの持ちもの ([`AppState`]) と、その錠。

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use aoto_app::{App, MovingFeed, Withheld};
use aoto_core::Session;
use aoto_ipc::{
    Meters, MovingChange, Numbered, Numbers, Opened, PlayheadChange, Request, View, Windowed,
};

use crate::audio_control::Controller;
use crate::seeing::Seeing;
use crate::{audio_control, deck, jobs, midi, performing, reopening, silence};

pub struct AppState {
    pub app: Mutex<Held>,
    /// 音声の流れの持ち主。`App` の中の口 (`audio_control::Port`) と、刻みが分け合う。
    /// 取る順番は、いつも `app` が先 (`App::execute` が、`app` を持ったままここを取るため)。
    pub audio: Arc<Mutex<Controller>>,
    /// MIDI の入力の持ち主。取る順番は `app` が先で、`audio` とは同時に持たない。
    pub midi: Arc<Mutex<midi::Controller>>,
    /// 割り当てたつまみ・パッドに届いたものと、それを当てる側 ([`deck`])。
    pub deck: Arc<deck::Deck>,
    pub hand: deck::Hand,
    /// 設定ファイルに書いているあいだ持つ錠。書く順番を決めるだけのもの (`app` も `audio` も、持ったまま書かない)。
    pub saving: Mutex<()>,
    /// 進んでいる仕事を、どこからの、どの依頼が始めたか。`app` を持ったまま書くので、仕事が終わるより先に入っている。
    pub started: Mutex<Vec<jobs::Started>>,
    /// 画面に渡したクリップの中身の覚え。画面に渡すもの (答えも、知らせも) は、どれもここを通る。取る順番は、いつも `app` が先。
    pub opened: Mutex<Opened>,
    /// 画面が、録っている演奏の全体を頼んだか。
    pub wanted: performing::Wanted,
    /// 画面が、線の動かしている先の並びを頼んだか。
    pub moving_wanted: AtomicBool,
    /// 画面が止めた音と、替えた設定 ([`silence`])。中の錠は、`app` を持ったまま取ってよい。
    pub silence: silence::Silence,
    /// 前回のプロジェクトを覚えるところ ([`reopening`])。
    pub last: reopening::Desk,
    /// 開く・取り戻すファイルと、書く先を見ている場所 ([`crate::looking`])。
    pub looking: Arc<crate::looking::Places>,
    /// 画面への答えに載せる音声ファイルの状態を見る側 ([`crate::seeing`])。
    pub seeing: Seeing,
}

/// `app` の錠の中にあるもの: アプリと、そこから取り出した表示に番号を付ける側。番号は、錠を持っている者だけが、取り出した順に付けられる。
pub struct Held {
    pub app: App,
    pub numbers: Numbers,
}

impl Held {
    /// 依頼を実行する。答えは、`app` の錠を放してから取り出す ([`Withheld::wait`])。
    pub fn run<'r>(
        &mut self,
        order: impl Into<aoto_app::Order<'r>>,
    ) -> Withheld<Result<Numbered, aoto_app::Error>> {
        let numbers = &mut self.numbers;
        let view = self.app.execute_apart(order);
        view.map(|view| Ok(numbers.number(view?)))
    }

    /// 依頼の答えではなく、ひとりでに変わったことの知らせ (割り当てたつまみ、書いた線) に、変わった順に番号を付ける。
    /// 取り出す ([`Withheld::as_news`]) のは、`app` の錠を放してから。
    pub fn number(
        &mut self,
        told: Vec<(Withheld<View>, Request)>,
    ) -> Vec<(Withheld<Numbered>, Request)> {
        let numbered = told.into_iter();
        numbered
            .map(|(view, request)| (view.map(|view| self.numbers.number(view)), request))
            .collect()
    }
}

impl std::ops::Deref for Held {
    type Target = App;

    fn deref(&self) -> &App {
        &self.app
    }
}

impl std::ops::DerefMut for Held {
    fn deref_mut(&mut self) -> &mut App {
        &mut self.app
    }
}

impl AppState {
    /// `session` を開いた状態から始める。音声スレッドへ渡すのは、ここで `App` につなぐ `audio` の 1 か所だけ:
    /// 変更が通るたびに、世代・プロジェクト・再生の状態を 1 つの計画にまとめて送る。音声の依頼も、同じ口へ届く。
    /// 流れは、まだ開かない ([`AppState::launch_audio`])。
    ///
    /// `recovery` は、保存していない編集を書き留めるフォルダ (`App::with_recovery`)。決められなかったのなら、その理由:
    /// 書き留めずに動き、どの答えにも、その理由つきで「書き留めていない」と出る (`View.protection`)。
    pub fn starting_from(
        session: Session,
        audio: Controller,
        recovery: Result<&Path, &str>,
    ) -> Self {
        let deck = Arc::<deck::Deck>::default();
        let midi = midi::Controller::new(audio.hub(), Arc::clone(&deck), audio.midi().clone());
        let midi = Arc::new(Mutex::new(midi));
        let audio = Arc::new(Mutex::new(audio));
        let port = audio_control::Port {
            audio: Arc::clone(&audio),
            midi: Arc::clone(&midi),
            deck: Arc::clone(&deck),
        };
        Self {
            app: Mutex::new(Held {
                app: App::with_sound_and_recovery(session, port, recovery),
                numbers: Numbers::default(),
            }),
            audio,
            midi,
            deck,
            hand: deck::Hand::default(),
            saving: Mutex::new(()),
            started: Mutex::new(Vec::new()),
            opened: Mutex::default(),
            wanted: performing::Wanted::default(),
            moving_wanted: AtomicBool::new(false),
            silence: silence::Silence::default(),
            last: reopening::Desk::default(),
            looking: Arc::default(),
            seeing: Seeing::default(),
        }
    }

    /// `App` に、口か場所を 1 つつなぐ。始める前に、組み立てるときだけ使う。
    pub fn with(self, join: impl FnOnce(App) -> App) -> Self {
        let held = self.app.into_inner();
        let Held { app, numbers } = held.unwrap_or_else(PoisonError::into_inner);
        let app = join(app);
        let app = Mutex::new(Held { app, numbers });
        Self { app, ..self }
    }

    pub fn app(&self) -> MutexGuard<'_, Held> {
        // 他スレッドの panic で poison されても、状態自体は 1 操作単位で一貫している。
        self.app.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// [`AppState::app`] と同じ。ただし、待つのは `limit` まで (アプリが終わる途中に使う)。
    pub fn app_within(&self, limit: Duration) -> Option<MutexGuard<'_, Held>> {
        let started = Instant::now();
        loop {
            match self.app.try_lock() {
                Ok(app) => return Some(app),
                Err(TryLockError::Poisoned(poisoned)) => return Some(poisoned.into_inner()),
                Err(TryLockError::WouldBlock) if started.elapsed() >= limit => return None,
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    /// 音声の流れを開いて、いまの文書を鳴らす。開けなくても、アプリは音なしで動き続ける (状態に理由が残る)。
    pub fn launch_audio(&self) {
        let app = self.app();
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .launch(app.document());
    }

    pub fn audio(&self) -> MutexGuard<'_, Controller> {
        self.audio.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn midi(&self) -> MutexGuard<'_, midi::Controller> {
        self.midi.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// まだ書いていない音声と MIDI の設定があれば、設定ファイルに書く。返すのは、書こうとしたか。
    ///
    /// ディスクまで届くのを待つ (`fsync`) あいだ、`app` の錠も `audio` の錠も持たない: 編集も、音声の刻みも止めない。
    /// `saving` を持ったまま、いちばん新しい設定を取り出して書くので、続けて変えても、最後に書かれるのは最後の設定。
    pub fn save_preferences(&self) -> bool {
        let _saving = self.saving.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((preferences, settings)) = self.audio().take_unsaved() else {
            return false;
        };
        let result = preferences.save(&settings);
        self.audio().saved(&result);
        true
    }

    /// いま出ている音の大きさ。いまは分からなければ `None` ([`Controller::meters`])。
    pub fn meters(&self) -> Option<Meters> {
        let app = self.app();
        self.audio().meters(app.document()).ok()
    }

    /// 画面に送る、線が動かしている値 ([`MovingFeed::next`])。窓が見えていなければ、錠も取らない。
    pub fn moving(&self, feed: &mut MovingFeed, visible: bool) -> Option<MovingChange> {
        if self.moving_wanted.swap(false, Ordering::AcqRel) || !visible {
            feed.forget();
        }
        visible.then(|| feed.next(&self.app())).flatten()
    }

    pub fn want_moving(&self) {
        self.moving_wanted.store(true, Ordering::Release);
    }

    /// つまみの動きを書いているところを進める ([`App::tend_writing`])。返すのは、画面に知らせるもの: 書いたものと、書かなかった理由。
    pub fn tend_writing(&self) -> (Vec<(Numbered, Request)>, Option<PlayheadChange>) {
        let mut app = self.app();
        let written = app.tend_writing();
        let (written, refused) = (app.number(written), app.writing_refused());
        drop(app);
        let written = written.into_iter();
        let written = written.map(|(view, request)| (self.seeing.finish(view), request));
        (written.collect(), refused)
    }

    /// 音声の片づけの刻みを 1 度 ([`Controller::tick`])。位置に関わる変更が当たっていたら (か、流れが止まったら)、
    /// 画面に知らせる位置を返す (変更 1 つにつき 1 度)。
    pub fn tick_audio(&self) -> Option<PlayheadChange> {
        let app = self.app();
        let moved = {
            let mut audio = self.audio();
            audio.tick(app.document());
            audio.keep_reading(app.sound_files(), app.document());
            audio.take_correction()
        };
        moved.then(|| app.playhead())
    }
}

impl AppState {
    pub fn opened(&self) -> MutexGuard<'_, Opened> {
        self.opened.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 画面に渡す表示 ([`Opened::show`])。
    pub fn for_window(&self, view: Numbered) -> Windowed {
        self.opened().show(view)
    }
}
