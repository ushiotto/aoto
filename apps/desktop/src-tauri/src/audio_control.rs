//! 音声の流れの持ち主。何を開くか・開けなかったらどうするか・いつ開き直すか・何を知らせるかを、ここで決める。
//!
//! デバイスには [`Backend`] を通してしか触らないので、ここにあるものはすべて、デバイスなしで検査できる
//! (`audio_tests.rs` が、テスト用の層 `audio_devices::mock` と、にせの時計で動かす)。
//!
//! # 状態
//!
//! ```text
//!             launch / audio_restart / audio_set            流れが届けた知らせ (刻みで読む)
//!  stopped ─────────────────────────────▶ running ──────────────────────────────▶ failed(理由)
//!     │ audio_set (設定を覚えるだけ)        ▲   ▲   デバイスがいない → device_lost         │
//!     └────────────────────────────────────┘   │   レートが外から変わった・既定が替わった │
//!                                              │   チャンネル数が外から変わった           │
//!                                              │     → invalidated                      │
//!                                              └── 開き直し (1 度めはすぐ。だめなら 250 ms から倍々に待って、
//!                                                  合わせて MAX_ATTEMPTS 回。使い切ったら audio_restart を待つ)
//! ```
//!
//! - **流れは、いつも 1 つまで。** 新しい流れを開く前に、前の流れを止める。`running` なのは、流れを持っているときだけ。
//! - **止まったと確かめてから、次を開く。** 取っ手を捨てただけでは、止まったことにしない (デバイスの層は、コールバックを
//!   すぐ壊すとは限らない。`audio.rs` の「流れを止めるとき」): 止めるよう頼み、取っ手を捨て、コールバックが「止まった」と
//!   答えるのを [`CLOSE_WAIT`] まで待つ。答えたら、コールバックが持っていたエンジン・計画の受け口・残っていた計画を
//!   ここで引き取って解放し、再生位置を読む。答えなければ、次の流れは開かない (`failed(not_stopped)`。刻みのたびに
//!   確かめ直し、答えたら、ふつうの開き直しの手順で開く)。前の流れと次の流れが、同時に音を出すことはない。
//! - **流れ 1 つに、受け渡しの対を 1 つ。** 計画は、どれもここ (制御側) で解放される。開き直すたびに、新しい対・新しい
//!   エンジンを作り、いまの文書の計画を、開いたレートで作って渡す。
//! - **続きは、位置と「どこまで当てたか」で引き継ぐ。** 止まった流れのエンジンが最後に当てた文書と世代、位置、カウントインを
//!   どこまで数えたか ([`Resume`]) を、新しい流れのエンジンに渡す ([`stream::carry_over`]、`Engine::resume`)。だから、流れが
//!   ないあいだの頭出し・停止・別の文書は、次の流れの最初のコールバックで効き、数えている途中のカウントインは残りを数える。
//!   位置は、拍そのもの (tick に満たない端数まで。それより前の拍のイベントは、もう起きている)。フレームの数に
//!   直してから渡さないので、新しい流れが鳴り出す前にテンポを変えても、拍は動かず、つなぎ目のノートを 2 度発音することも
//!   ない。鳴っていた音は、流れを止めたところで切れる (フェードはしない)。新しいエンジンは、その拍で鳴っているはずの
//!   ノートを途中から鳴らし、フィルターなどのデバイスの状態は、まっさらから始まる。
//! - **止まっているあいだも、編集はできる。** 流れがなければ、計画は作らない。開けたときに、そのときの文書を鳴らす。
//! - **位置の訂正は、変更 1 つにつき 1 度。** 依頼への答えは、音声スレッドがその変更を当てる前に作る。だから、位置に関わる
//!   変更 (と、流れの開け閉め) のあとは、当たったと確かめた刻みで、画面に位置を 1 度だけ知らせる
//!   ([`Controller::take_correction`])。フレームごと・拍ごとの知らせはない。
//! - **立て直し。** デバイスがいなくなったら `failed(device_lost)`。設定が「既定についていく」なら、いまの既定の出力を開く。
//!   デバイスを固定してあれば、ほかへは移らず、同じデバイスが戻るのを待つ。既定についていく流れは、既定が替わったら
//!   そちらへ移る。レートが外から変えられたら、デバイスのいまのレートで開き直す (選んであるレートへ、勝手に戻さない。
//!   覚えているのは、そのデバイスについてだけ: ほかのデバイスへ移ったら、選んであるレートで開く)。
//!   選んであるレート・バッファ・出力チャンネルの組を、移った先のデバイスが受け付けなければ、デバイスの既定 (組は `1/2`) で
//!   開く (設定は変えない)。チャンネル数が外から変えられたときも、同じ手順で開き直す。どちらも、受け付けるデバイスに
//!   戻ったときには、選んであるもので開く。
//! - **出力チャンネルの組だけを替えるときは、流れを止めない** ([`Link::route`])。次のコールバックが、頭から新しい組に書く:
//!   音は途切れず、位置も、鳴っているノートも、デバイスの状態もそのまま。ほかの項目も替わるなら、ほかの設定と同じく
//!   開き直す。
//! - **デバイスの層が知らせてこないことは、自分で見る** (`audio_devices.rs` の先頭)。刻みのたびに、動いている流れの
//!   デバイスのいまのレートとチャンネル数を読んで、開いたときのものと比べる。開いたあとで、既定の出力を 1 度確かめる。開き直しを
//!   使い切ったあと、設定が「既定についていく」なら、刻みのたびに既定の出力を読み、替わったら、もう 1 度だけ試す
//!   (つなぎ直したヘッドホンは、開き直しを頼まなくても戻る。固定したデバイスは、`audio_restart` を待つ)。
//!   どれも、デバイス 1 つを尋ねるだけで、一覧は調べない。
//! - **開き直しの回数は、設定ごと。** 設定を変えて開けたら、数え直す。
//! - **断った依頼は、何も変えない** (状態も、状態の番号も、開き直しの予定も)。`audio_set` は、デバイスの一覧に照らして
//!   検査してから、流れに触る。流れが動いていないときは、開けなければ断る (止めた流れが無いので、何も変わっていない)。
//! - **受け付けたのに開けなかったときは、断りではなく、答えで知らせる** ([`AudioOutcome::Reverted`])。動いていた流れを
//!   1 度止めているので、「何も変わっていない」とは言えない: 設定は変えず、前の設定で開き直す (それも開けなければ
//!   `failed` になり、開き直しを予定する)。
//! - **入力は、録音しているか、聞いているあいだだけ開く** ([`Inputs`])。出力の流れとは別に 1 つまでで、録音とモニターで分け合い、入力の設定だけを変えても、
//!   出している音は止まらない (次の録音から効く)。出力の流れを止める・開き直すと、録音はそこで終わる: 曲の位置を決める時計が、
//!   そこで途切れる。入力がいなくなっても、出力には触らない。
//! - **入力の音をスピーカーに出すのは、頼まれた文書のあいだだけ** ([`Controller::listen`])。頼まれたことを覚えているのは、ここ
//!   ([`Controller`] の `consents`) だけで、ファイルにも設定にも書かない: 起動したあと・文書を開いたあとは、いつも「頼まれていない」。
//!   トラックに保存してある `auto`・`in` は、頼まれたあとに、どこで聞くかを決めるだけ。入力を使えなくなったときも、頼まれていない
//!   ところへ戻る (つなぎ直したマイクが、誰も見ていないところで鳴り出さない)。
//! - **設定ファイルに書くのは、`App` の錠の外** ([`Controller::take_unsaved`] / [`Controller::saved`]。`state.rs` の
//!   `AppState::save_preferences`)。ディスクまで届くのを待つあいだ、編集を止めない。
//!
//! どの移り変わりも、出来事 ([`AudioEvent`]) として状態に残り、画面には `notify` で、CLI には `audio-status` で届く。
//! 解決するまで消えない注意 (設定ファイルが読めなかった・書けなかった) は、出来事とは別に、状態の `warnings` に出し続ける。

mod inputs;
mod port;
mod readings;
mod requests;
mod resolve;
mod stream;

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aoto_app::{AudioAsk, Document, Play, SoundFiles};
use aoto_core::Generation;
use aoto_core::SongTime;
use aoto_engine::exchange::{Capacity, Sender};
use aoto_engine::jot::Jot;
use aoto_engine::launch::Launches;
use aoto_engine::loudness::heard::Loud;
use aoto_engine::marks::PlayedMark;
use aoto_engine::meters::Follower;
use aoto_engine::plan::{Crowded, Planner, RenderPlan, Stamp};
use aoto_engine::preview::Booth;
use aoto_engine::transport::{Resume, TransportPlan};
use aoto_ipc::{
    AudioEvent, AudioEventKind, AudioRefusal, AudioReport, AudioRetry, AudioSettings, AudioState,
    AudioStatus, AudioStream, AudioWarning, MidiInputs, Monitoring,
};

use crate::audio::{Link, Returned};
use crate::audio_devices::{Backend, Stream};
use crate::audio_input::Inputs;
use crate::consent::Consents;
use crate::live::Hub;
use crate::long_sounds::LongSounds;
use crate::preferences::{Preferences, Settings};
use crate::previews::Previews;
use crate::scroll::Reader;

pub use port::Port;
pub use resolve::Resolved;
#[cfg(test)]
pub use resolve::{resolve, Fit};
#[cfg(test)]
pub use stream::{broken_frames, carry_over, delay_before, refused_notes};

#[cfg(doc)]
use aoto_app::Sound;
#[cfg(doc)]
use aoto_ipc::AudioOutcome;

/// 音声スレッドの手もとに同時に置ける計画の数。コールバック 1 回のあいだに通る依頼がこれより多いと、
/// あふれたぶんは制御側で待ち、いちばん新しいものだけが次に送られる。
const PLAN_CAPACITY: Capacity = Capacity::of::<16>();

/// まだ 1 度もデバイスを開いていないときに、計画を作る係が仮定するサンプルレート。
const DEFAULT_SAMPLE_RATE: u32 = 48_000;

/// 自分でやる開き直しの回数の上限 (1 度めは、すぐ)。使い切ったら、`audio_restart` を待つ。
pub const MAX_ATTEMPTS: u32 = 6;

/// 流れがこれだけ動き続けたら、開き直しの回数を数え直す (ミリ秒)。
/// これより短いあいだに知らせが続く (開いてはすぐ無効になる) ときは、回数を使い切って止まる。
pub const STABLE_MS: u64 = 5_000;

/// 流れの取っ手を捨ててから、コールバックが「止まった」と答えるのを待つ時間の上限。
/// ふつうは、取っ手を捨てた時点で答えている (待たない)。デバイスの層がコールバックを壊すのを遅らせているときは、
/// 次のコールバック (バッファ 1 つぶんの時間) で答える。
pub const CLOSE_WAIT: Duration = Duration::from_millis(500);

/// 画面に、位置を 1 度知らせる予定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Correction {
    /// 予定はない。
    Settled,
    /// 音声スレッドが、この計画か、それより新しいものを当てたら。
    After(Stamp),
    /// 流れが止まった: 次の刻みで。
    Now,
}

/// 計画のうち、再生位置の進み方を決めるもの。これが前に送った計画と違えば、当たったあとで位置を知らせる。
#[derive(Debug, Clone, PartialEq)]
struct Course {
    document: Generation,
    time: SongTime,
    transport: TransportPlan,
}

impl Course {
    fn of(plan: &RenderPlan) -> Self {
        Self {
            document: plan.generation(),
            time: plan.time().clone(),
            // メトロノームの音は、位置を変えない。
            transport: TransportPlan {
                click: false,
                click_gain: 0.0,
                ..*plan.transport()
            },
        }
    }
}

/// 流れ 1 つの、制御側が持つもの。流れ 1 つにつき 1 組で、使い回さない。
struct Wire {
    /// 計画を送る口。コールバックが持っていた受け口を引き取って解放したあとで、捨てる。
    sender: Sender<RenderPlan>,
    link: Arc<Link>,
    /// コールバックが止まるときに返してくるもの (エンジンと、計画の受け口) の口。
    returned: Returned,
    sample_rate: u32,
}

/// 動いている流れ。
struct Live {
    /// 捨てると、デバイスの層に、止めるよう頼んだことになる。
    stream: Box<dyn Stream>,
    wire: Wire,
    resolved: Resolved,
    /// この流れのメーターを読む。読めなかったときのために、前に読めた値を持つ。
    meters: Follower,
}

/// 止まった流れの残り。デバイスの層がコールバックを壊すまで、ここで持っておく: 先に捨てると、最後の参照が
/// デバイスの層に残り、コールバックを壊すスレッドが解放することになる。
struct Retired {
    link: Arc<Link>,
    returned: Returned,
}

impl Retired {
    /// デバイスの層が、もう何も持っていないか (ここで捨てれば、ここで解放される)。
    fn released(&self) -> bool {
        Arc::strong_count(&self.link) == 1 && self.returned.is_released()
    }
}

/// 自分でやる開き直しの勘定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Recovery {
    /// 数え直してから、やった回数。
    made: u32,
    /// 次にやる時刻 (ミリ秒)。予定がなければ `None`。
    due: Option<u64>,
    /// 流れがこの時刻まで動き続けたら、回数を数え直す。
    stable_at: Option<u64>,
}

/// 開き直しを使い切ったあと、既定の出力が替わるのを見ているか。
enum Watch {
    /// 見ていない。
    Off,
    /// 見ている。中身は、使い切ったときの既定の出力 (無ければ `None`)。
    Since(Option<String>),
}

/// 音声の流れの持ち主。`App` の `Mutex` の中から呼ぶ (文書を受け取るため)。
pub struct Controller {
    /// 弾いた音の、送る側。流れを開くたびに、新しい列をつなぐ。
    hub: Arc<Hub>,
    /// 使う MIDI の入力。ここでは、設定ファイルに書くために覚えているだけ (開くのは [`crate::midi`])。
    midi: MidiInputs,
    backend: Box<dyn Backend>,
    preferences: Preferences,
    /// いまの時刻 (ミリ秒。進むだけ)。
    clock: Box<dyn Fn() -> u64 + Send>,
    /// 状態が変わるたびに、変わったあとの状態を受け取る。
    notify: Box<dyn FnMut(&AudioStatus) + Send>,
    settings: AudioSettings,
    state: AudioState,
    /// 起動したか。する前は、設定を変えても流れを開かない。
    launched: bool,
    live: Option<Live>,
    /// 止めるよう頼んだのに、止まったと答えていない流れ。あるあいだは、次の流れを開かない。
    stopping: Option<Wire>,
    /// 止まった流れのうち、デバイスの層が、まだコールバックを壊していないもの。
    retired: Vec<Retired>,
    /// 入力 (録音とモニター)。
    inputs: Inputs,
    /// 曲に録っている演奏の、印を読む口。
    marks: Option<Reader<PlayedMark>>,
    /// 弾いた鍵の、印を読む口。
    jots: Option<Reader<Jot>>,
    /// 入力の音をスピーカーに出してよいか ([`crate::consent`])。
    consents: Consents,
    /// 試し聞き。
    previews: Previews,
    /// マスターの聞こえる大きさ。流れを開き直しても続ける。
    loud: Loud,
    /// 最後に知らせた、聞いているかの状態。
    told_monitoring: Monitoring,
    /// 最後に送った計画の遅れ (フレーム)。
    ahead: u32,
    /// 止まったという答えを待つ時間の上限 ([`CLOSE_WAIT`])。
    close_wait: Duration,
    planner: Planner,
    /// 少しずつ読む音。流れを開くたびに、新しい口をつなぐ。
    long: Arc<LongSounds>,
    /// どの文書の音声ファイルが、どこにあるか。刻みごとに確かめ直す。
    sound_files: Option<(Generation, SoundFiles)>,
    /// 少しずつ読む音の、うまくいっていないこと。刻みごとに確かめ、変わったら知らせる。
    long_now: aoto_ipc::LongSounds,
    /// 少しずつ読む音を、次に見直す時刻 (ミリ秒)。文書か流れが替わったら、すぐ。
    look_ahead_at: u64,
    /// いまの文書をまだ送っていないなら、その理由 (計画を作れなかった)。
    unsent: Option<Crowded>,
    /// 最後に止まった流れが残したものと、そのレート。どの流れも計画を当てていなければ `None`。
    resume: Option<(Resume, u32)>,
    /// 最後に送った計画の、位置の進み方。
    course: Option<Course>,
    correction: Correction,
    /// 最後に画面へ知らせたときの、鳴っている・待っているもの。変わったら、また知らせる。
    told: Launches,
    recovery: Recovery,
    /// レートが外から変えられたデバイス: そのデバイスの立て直しでは、選んであるレートではなく、デバイスのいまのレートで
    /// 開く。利用者が設定し直すか、開き直すまで。
    follow_device_rate: Option<String>,
    /// 開き直しを使い切ったときの、既定の出力 (設定が「既定についていく」のときだけ)。これが替わったら、もう 1 度だけ試す。
    watched_default: Watch,
    xruns: u32,
    serial: u32,
    events: VecDeque<AudioEvent>,
    /// 設定ファイルが読めなかったので、既定の設定で始めた。設定ファイルに書けるまで、出し続ける。
    preferences_reset: bool,
    /// 設定ファイルに書けなかった。書けるまで、出し続ける。
    preferences_not_saved: bool,
    /// まだ設定ファイルに書いていない設定。
    unsaved: Option<Settings>,
}

/// いまの UNIX 時刻 (ミリ秒)。画面の言う時刻 (`Date.now()`) と同じ時計。
fn unix_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let since = since.map_or(0, |since| since.as_millis());
    u64::try_from(since).unwrap_or(u64::MAX)
}

impl Controller {
    /// 設定ファイルを読んで、止まった状態から始める。読めなければ、既定の設定で始めて、出来事と注意に残す。
    pub fn new(
        backend: impl Backend + 'static,
        preferences: Preferences,
        clock: impl Fn() -> u64 + Send + 'static,
    ) -> Self {
        let loaded = preferences.load();
        let mut controller = Self {
            hub: Arc::new(Hub::default()),
            midi: loaded.settings.midi,
            backend: Box::new(backend),
            preferences,
            clock: Box::new(clock),
            notify: Box::new(|_| {}),
            settings: loaded.settings.audio,
            state: AudioState::Stopped,
            launched: false,
            live: None,
            stopping: None,
            retired: Vec::new(),
            inputs: Inputs::default(),
            marks: None,
            jots: None,
            consents: Consents::default(),
            previews: Previews::new(loaded.settings.preview),
            loud: Loud::default(),
            told_monitoring: Monitoring::default(),
            ahead: 0,
            close_wait: CLOSE_WAIT,
            planner: Planner::new(DEFAULT_SAMPLE_RATE),
            long: Arc::default(),
            sound_files: None,
            long_now: aoto_ipc::LongSounds::default(),
            look_ahead_at: 0,
            unsent: None,
            resume: None,
            told: Launches::default(),
            course: None,
            correction: Correction::Settled,
            recovery: Recovery::default(),
            follow_device_rate: None,
            watched_default: Watch::Off,
            xruns: 0,
            serial: 0,
            events: VecDeque::new(),
            preferences_reset: false,
            preferences_not_saved: false,
            unsaved: None,
        };
        if let Some(warning) = loaded.warning {
            crate::report(format_args!("preferences reset to the defaults: {warning}"));
            controller.preferences_reset = true;
            controller.note(AudioEventKind::PreferencesReset);
        }
        controller
    }

    /// 状態が変わるたびに呼ぶもの (画面に知らせる)。`App` にもここにも戻らないこと。
    pub fn on_change(&mut self, notify: impl FnMut(&AudioStatus) + Send + 'static) {
        self.notify = Box::new(notify);
    }

    /// 止まったという答えを待つ時間の上限を変える (テストが、待たせない・長く待たせるために使う)。
    #[cfg(test)]
    pub const fn wait_for_stop(&mut self, wait: Duration) {
        self.close_wait = wait;
    }

    /// いまの状態。
    #[must_use]
    pub fn status(&self) -> AudioStatus {
        let warnings = [
            (self.preferences_reset, AudioWarning::PreferencesReset),
            (
                self.preferences_not_saved,
                AudioWarning::PreferencesNotSaved,
            ),
        ];
        AudioStatus {
            serial: self.serial,
            state: self.state,
            settings: self.settings.clone(),
            stream: self.live.as_ref().map(|live| AudioStream {
                device: live.resolved.config.device.clone(),
                name: live.resolved.name.clone(),
                follows_default: live.resolved.config.as_default,
                sample_rate: live.resolved.config.sample_rate,
                channels: live.resolved.config.channels,
                pair: live.resolved.pair,
                buffer_frames: live.stream.buffer_frames(),
            }),
            xruns: self.xruns,
            retry: self.recovery.due.map(|_| AudioRetry {
                attempt: self.recovery.made.saturating_add(1),
                attempts: MAX_ATTEMPTS,
            }),
            events: self.events.iter().copied().collect(),
            warnings: warnings
                .into_iter()
                .filter_map(|(raised, warning)| raised.then_some(warning))
                .collect(),
            long_sounds: self.long_now.clone(),
            monitoring: self.monitoring(),
            preview: self.previews.status(),
        }
    }

    /// 試し聞きと、いま動いている流れの、声の口。
    pub fn previews(&mut self) -> (&mut Previews, Option<&mut Booth>) {
        let live = self.live.as_mut();
        let booth = live.and_then(|live| live.wire.returned.booth());
        (&mut self.previews, booth)
    }

    /// 取り込んでいない音を、`document` のあいだ鳴らし始める ([`Sound::play`])。
    ///
    /// # Errors
    ///
    /// [`Previews::play`] と同じ。
    pub fn play(
        &mut self,
        play: Play,
        over: bool,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        let (previews, booth) = self.previews();
        previews.play(booth, play, over, document.generation())?;
        self.touch();
        let report = self.request(AudioAsk::Status, document)?;
        Ok(AudioReport {
            audible: Some(true),
            ..report
        })
    }

    /// 試し聞きが鳴っていれば、止める。
    pub fn hush(&mut self) {
        let (previews, booth) = self.previews();
        if previews.stop(booth) {
            self.touch();
        }
    }

    /// まだ解放していない計画が持つ、長い履歴の大きさ (バイト)。
    #[cfg(test)]
    pub fn history_bytes(&self) -> usize {
        self.planner.history_bytes()
    }

    /// 弾いた音の、送る側。
    pub fn hub(&self) -> Arc<Hub> {
        Arc::clone(&self.hub)
    }

    /// 使う MIDI の入力の設定。
    pub const fn midi(&self) -> &MidiInputs {
        &self.midi
    }

    /// 出来事を残して、知らせる。状態の項目を変えたあとで呼ぶ。
    fn note(&mut self, kind: AudioEventKind) {
        self.serial = self.serial.saturating_add(1);
        if self.events.len() >= AudioStatus::EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(AudioEvent {
            serial: self.serial,
            kind,
        });
        let status = self.status();
        (self.notify)(&status);
    }

    /// 出来事にはしない変化 (間に合わなかった回数、開き直しの予定、注意) を知らせる。
    fn touch(&mut self) {
        self.serial = self.serial.saturating_add(1);
        let status = self.status();
        (self.notify)(&status);
    }
}
