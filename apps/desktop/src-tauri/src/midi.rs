//! MIDI の入力の持ち主。どの入力を開くか、つなぎ・抜きにどう応じるかを、ここで決める。
//!
//! 機器には [`Backend`] を通してしか触らないので、すべて機器なしで検査できる (`midi_tests.rs` と [`mock`])。
//!
//! - 使う入力は、アプリの設定 ([`MidiInputs`])。既定は、つながっているものすべて。
//! - つなぎ・抜きは、一覧を刻みで調べて気づく ([`Controller::refresh`])。
//! - 入力がなくなったら (抜かれた、使わない設定になった)、閉じてから、その入力の鍵を離す ([`LiveDeed::Release`])。
//!   閉じたあとに遅れて来たコールバックは、何も送らない ([`Intake::receive`])。
//! - 弾いた音は、`App` を通らない: 文書も再生の状態も変えないので、編集の実行を待たず、待たせもしない。
//!
//! 錠の順番は `App` → ここ。ここを持ったまま、`App` も音声の `Controller` も取らない。

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use aoto_app::MidiAsk;
use aoto_core::{MidiMessage, MidiParser};
use aoto_engine::live::{plays, LiveDeed, LiveSource};
use aoto_ipc::{AudioRefusal, AudioRefusalReason, MidiInputs, MidiPort, MidiPortState, MidiStatus};

use crate::live::Hub;

/// `midi-send` の入力の番号。機器の入力は 1 から。
const INJECTED: LiveSource = LiveSource(0);

/// つながっている入力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// つなぎ直しても変わらない名前。
    pub id: String,
    pub name: String,
}

/// MIDI の機器の層。
pub trait Backend: Send {
    /// つながっている入力。呼ぶたびに調べ直す。
    ///
    /// # Errors
    ///
    /// 一覧を取れないとき (説明の文)。
    fn inputs(&mut self) -> Result<Vec<Found>, String>;

    /// `id` の入力を開く。届いたバイト列を、`intake` に渡し続ける。返したものを捨てると閉じる。
    ///
    /// # Errors
    ///
    /// 開けないとき (説明の文)。
    fn open(&mut self, id: &str, intake: Intake) -> Result<Box<dyn Send>, String>;
}

/// 入力 1 つに届いたもの。コールバックが書き、状態を作るときに読む。
#[derive(Debug, Default)]
struct Activity {
    received: u32,
    last: Option<MidiMessage>,
    /// 閉じた。これより後に届いたものは捨てる。
    closed: bool,
}

type Shared = Arc<Mutex<Activity>>;

fn lock(activity: &Shared) -> MutexGuard<'_, Activity> {
    activity.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 入力 1 つのコールバックの中身。機器の層のスレッドで動く。
pub struct Intake {
    parser: MidiParser,
    source: LiveSource,
    hub: Arc<Hub>,
    activity: Shared,
}

impl Intake {
    /// `at` (ホストの時計、ナノ秒) に `bytes` が届いた。
    pub fn receive(&mut self, at: u64, bytes: &[u8]) {
        // 閉じるほうと同じ錠の中で送る: 「入力がなくなった」のあとに、その入力の発音が並ぶことはない。
        let mut activity = lock(&self.activity);
        if activity.closed {
            return;
        }
        for message in bytes.iter().filter_map(|byte| self.parser.feed(*byte)) {
            activity.received = activity.received.wrapping_add(1);
            activity.last = Some(message);
            play(&self.hub, Some(at), self.source, message);
        }
    }
}

fn play(hub: &Hub, at: Option<u64>, source: LiveSource, message: MidiMessage) {
    if plays(message) {
        hub.send(at, LiveDeed::Message { source, message });
    }
}

/// 開いている入力。
struct Open {
    id: String,
    source: LiveSource,
    activity: Shared,
    connection: Box<dyn Send>,
}

pub struct Controller {
    /// まだつないでいなければ `None`。
    backend: Option<Box<dyn Backend>>,
    hub: Arc<Hub>,
    inputs: MidiInputs,
    found: Vec<Found>,
    open: Vec<Open>,
    /// 開けなかった入力。抜くか、設定し直すまで、試し直さない。
    failed: Vec<String>,
    unavailable: Option<String>,
    /// 最後に番号をつけた入力。
    sources: u32,
    /// 最後に答えた状態。
    answered: MidiStatus,
    /// 最後に知らせた状態の番号。
    told: u32,
}

impl Controller {
    /// `inputs` を使う設定で始める。[`connect`](Self::connect) まで、何も開かない。
    pub fn new(hub: Arc<Hub>, inputs: MidiInputs) -> Self {
        Self {
            backend: None,
            hub,
            inputs,
            found: Vec::new(),
            open: Vec::new(),
            failed: Vec::new(),
            unavailable: None,
            sources: INJECTED.0,
            answered: MidiStatus::default(),
            told: 0,
        }
    }

    /// 機器の層をつなぐ。使えなければ (`Err`)、その理由が状態に残り、`midi-send` だけが使える。
    pub fn connect(&mut self, backend: Result<Box<dyn Backend>, String>) {
        match backend {
            Ok(backend) => {
                self.backend = Some(backend);
                self.refresh();
            }
            Err(reason) => self.unavailable = Some(reason),
        }
    }

    /// 入力の一覧を調べ直して、いなくなったものを閉じ、使うものを開く。
    pub fn refresh(&mut self) {
        let Some(backend) = &mut self.backend else {
            return;
        };
        match backend.inputs() {
            Ok(found) => (self.found, self.unavailable) = (found, None),
            Err(reason) => {
                // 一覧を取れないだけなら、開いているものは使い続ける。
                self.unavailable = Some(reason);
                return;
            }
        }
        let here = |id: &str| self.found.iter().any(|found| found.id == id);
        self.failed.retain(|id| here(id));
        let inputs = &self.inputs;
        let stays = |open: &mut Open| here(&open.id) && inputs.takes(&open.id);
        for closed in self.open.extract_if(.., |open| !stays(open)) {
            let Open {
                source,
                activity,
                connection,
                ..
            } = closed;
            lock(&activity).closed = true;
            self.hub.send(None, LiveDeed::Release(source));
            drop(connection);
        }
        for found in &self.found {
            let id = &found.id;
            let known = self.failed.contains(id) || self.open.iter().any(|open| open.id == *id);
            if known || !inputs.takes(id) {
                continue;
            }
            self.sources = self.sources.wrapping_add(1).max(1);
            let source = LiveSource(self.sources);
            let activity = Shared::default();
            let intake = Intake {
                parser: MidiParser::new(),
                source,
                hub: Arc::clone(&self.hub),
                activity: Arc::clone(&activity),
            };
            match backend.open(id, intake) {
                Ok(connection) => self.open.push(Open {
                    id: id.clone(),
                    source,
                    activity,
                    connection,
                }),
                Err(reason) => {
                    crate::report(format_args!(
                        "could not open the MIDI input \"{}\": {reason}",
                        found.name
                    ));
                    self.failed.push(id.clone());
                }
            }
        }
    }

    /// いまの状態。前に答えたときから変わっていれば、番号が進む。
    pub fn status(&mut self) -> MidiStatus {
        let mut now = self.look(self.answered.serial);
        if now != self.answered {
            now.serial = now.serial.wrapping_add(1);
            self.answered = now.clone();
        }
        now
    }

    fn look(&self, serial: u32) -> MidiStatus {
        let port = |found: &Found| {
            let open = self.open.iter().find(|open| open.id == found.id);
            let activity = open.map(|open| lock(&open.activity));
            MidiPort {
                id: found.id.clone(),
                name: found.name.clone(),
                state: match &activity {
                    Some(_) => MidiPortState::Open,
                    None if self.failed.contains(&found.id) => MidiPortState::Failed,
                    None => MidiPortState::Off,
                },
                received: activity.as_ref().map_or(0, |activity| activity.received),
                last: activity.and_then(|activity| activity.last),
            }
        };
        let chosen = match &self.inputs {
            MidiInputs::All => &[][..],
            MidiInputs::Only(ids) => ids,
        };
        let missing = chosen
            .iter()
            .filter(|id| !self.found.iter().any(|found| found.id == **id))
            .map(|id| MidiPort {
                id: id.clone(),
                name: id.clone(),
                state: MidiPortState::Missing,
                received: 0,
                last: None,
            });
        MidiStatus {
            serial,
            inputs: self.inputs.clone(),
            ports: self.found.iter().map(port).chain(missing).collect(),
            lost: self.hub.lost(),
            unavailable: self.unavailable.clone(),
        }
    }

    /// 前に知らせたときから変わっていれば、いまの状態。
    pub fn changed(&mut self) -> Option<MidiStatus> {
        let now = self.status();
        (now.serial != self.told).then(|| {
            self.told = now.serial;
            now
        })
    }

    /// MIDI の依頼を実行する。
    ///
    /// # Errors
    ///
    /// 知らない入力を選んだとき、一覧を取れなくて確かめられないとき。何も変えない。
    pub fn request(&mut self, ask: MidiAsk<'_>) -> Result<MidiStatus, AudioRefusal> {
        match ask {
            MidiAsk::Status => {}
            MidiAsk::Set(inputs) => {
                self.check(inputs)?;
                self.inputs = inputs.clone();
                self.failed.clear();
                self.refresh();
            }
            MidiAsk::Send(messages) => {
                for message in messages {
                    play(&self.hub, None, INJECTED, *message);
                }
            }
        }
        Ok(self.status())
    }

    /// 選ぶ入力が、どれもつながっているか、すでに選んであるか。
    fn check(&mut self, wanted: &MidiInputs) -> Result<(), AudioRefusal> {
        // つないだばかりのものも選べるよう、調べ直してから見る。
        self.refresh();
        let MidiInputs::Only(ids) = wanted else {
            return Ok(());
        };
        let kept = |id: &String| matches!(&self.inputs, MidiInputs::Only(own) if own.contains(id));
        let here = |id: &String| self.found.iter().any(|found| found.id == *id);
        let Some(unknown) = ids.iter().find(|id| !here(id) && !kept(id)) else {
            return Ok(());
        };
        Err(match &self.unavailable {
            Some(reason) => AudioRefusal {
                reason: AudioRefusalReason::MidiUnavailable,
                message: format!("cannot list the MIDI inputs: {reason}"),
            },
            None => AudioRefusal {
                reason: AudioRefusalReason::UnknownMidiInput,
                message: format!(
                    "there is no MIDI input \"{unknown}\" (it may have been unplugged): \
                     list the inputs with midi-status"
                ),
            },
        })
    }
}

/// 本物の機器 (`CoreMIDI`)。
pub struct Midir {
    /// 一覧を調べるための口。
    ///
    /// `CoreMIDI` は、つなぎ・抜きを、プロセスで最初に口を作ったスレッドの実行ループに届け、そこで一覧を直す。だから、最初の 1 つは
    /// 実行ループの回っているスレッド (アプリのメインスレッド) で作り、アプリが終わるまで持っておく。
    lister: midir::MidiInput,
}

impl Midir {
    /// # Errors
    ///
    /// `CoreMIDI` を使えないとき (説明の文)。
    pub fn new() -> Result<Self, String> {
        let lister = midir::MidiInput::new("aoto").map_err(|error| error.to_string())?;
        Ok(Self { lister })
    }
}

impl Backend for Midir {
    fn inputs(&mut self) -> Result<Vec<Found>, String> {
        let ports = self.lister.ports();
        let found = ports.iter().filter_map(|port| {
            // 調べているあいだに抜かれたものは、名前がない。
            let name = self.lister.port_name(port).ok()?;
            Some(Found {
                id: port.id(),
                name,
            })
        });
        Ok(found.collect())
    }

    fn open(&mut self, id: &str, mut intake: Intake) -> Result<Box<dyn Send>, String> {
        let mut input = midir::MidiInput::new("aoto").map_err(|error| error.to_string())?;
        input.ignore(midir::Ignore::All);
        let port = input
            .find_port_by_id(id)
            .ok_or_else(|| "it is gone".to_owned())?;
        let connection = input.connect(
            &port,
            "aoto",
            // 時刻は、ホストの時計のマイクロ秒 (音声のコールバックの時刻と同じ時計)。
            move |micros, bytes, ()| intake.receive(micros.saturating_mul(1_000), bytes),
            (),
        );
        Ok(Box::new(connection.map_err(|error| error.to_string())?))
    }
}

/// テスト用の機器の層。本物の入力は開かない。
#[cfg(test)]
pub mod mock {
    use super::{Arc, Backend, Found, Intake, Mutex};

    #[derive(Default)]
    struct State {
        found: Vec<Found>,
        intakes: Vec<(String, Intake)>,
        listing_fails: bool,
        opening_fails: bool,
        closed: Vec<String>,
    }

    /// 写しは同じ中身を指す: 片方を制御側に渡し、もう片方でテストが動かす。
    #[derive(Clone, Default)]
    pub struct Mock(Arc<Mutex<State>>);

    struct Handle(Mock, String);

    impl Drop for Handle {
        fn drop(&mut self) {
            self.0.state().closed.push(self.1.clone());
        }
    }

    impl Mock {
        fn state(&self) -> std::sync::MutexGuard<'_, State> {
            self.0.lock().expect("lock")
        }

        pub fn with(ids: &[&str]) -> Self {
            let mock = Self::default();
            for id in ids {
                mock.plug(id);
            }
            mock
        }

        pub fn plug(&self, id: &str) {
            self.state().found.push(Found {
                id: id.to_owned(),
                name: id.to_uppercase(),
            });
        }

        pub fn unplug(&self, id: &str) {
            self.state().found.retain(|found| found.id != id);
        }

        pub fn fail_listing(&self, fails: bool) {
            self.state().listing_fails = fails;
        }

        pub fn fail_opening(&self, fails: bool) {
            self.state().opening_fails = fails;
        }

        pub fn closed(&self) -> Vec<String> {
            self.state().closed.clone()
        }

        /// 開かれた回数。
        pub fn opened(&self, id: &str) -> usize {
            let state = self.state();
            state.intakes.iter().filter(|(own, _)| own == id).count()
        }

        /// `id` の入力に開いたすべてのコールバックを呼ぶ (閉じたあとに遅れて来るものも)。
        pub fn play(&self, id: &str, at: u64, bytes: &[u8]) {
            for (own, intake) in &mut self.state().intakes {
                if own == id {
                    intake.receive(at, bytes);
                }
            }
        }
    }

    impl Backend for Mock {
        fn inputs(&mut self) -> Result<Vec<Found>, String> {
            let state = self.state();
            if state.listing_fails {
                return Err("no MIDI server".to_owned());
            }
            Ok(state.found.clone())
        }

        fn open(&mut self, id: &str, intake: Intake) -> Result<Box<dyn Send>, String> {
            let mut state = self.state();
            if state.opening_fails {
                return Err("busy".to_owned());
            }
            state.intakes.push((id.to_owned(), intake));
            drop(state);
            Ok(Box::new(Handle(self.clone(), id.to_owned())))
        }
    }
}
