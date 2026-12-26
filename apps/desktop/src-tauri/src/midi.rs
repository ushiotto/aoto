//! MIDI の入力の持ち主。どの入力を開くか、つなぎ・抜きにどう応じるかを、ここで決める。
//!
//! 機器には [`Backend`] を通してしか触らないので、すべて機器なしで検査できる (`midi_tests.rs` と [`mock`])。
//!
//! - 使う入力は、アプリの設定 ([`MidiInputs`])。既定は、つながっているものすべて。
//! - つなぎ・抜きは、一覧を刻みで調べて気づく ([`Controller::refresh`])。ID はつなぎ直しても同じなので、いつのつながりかも
//!   一緒に見る ([`Found::arrival`]): 調べるあいだに抜いて戻した入力も、閉じて、開き直す。
//! - 使う入力の変更は、断るなら、つながりを 1 つも変えない ([`Controller::request`])。
//! - 入力がなくなったら (抜かれた、使わない設定になった)、閉じてから、その入力の鍵を離す ([`LiveDeed::Release`])。
//!   閉じたあとに遅れて来たコールバックは、何も送らない ([`Intake::receive`])。
//! - 弾いた音は、`App` を通らない: 文書も再生の状態も変えないので、編集の実行を待たず、待たせもしない。
//!
//! - 割り当て ([`aoto_core::Mapping`]) が受け取ったものは、弾いた音にはしない ([`Deck::receive`])。
//!
//! 錠の順番は `App` → ここ → [`Deck`]。ここを持ったまま、`App` も音声の `Controller` も取らない。

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use aoto_app::surface::Input;
use aoto_app::MidiAsk;
use aoto_core::{MidiMessage, MidiParser};
use aoto_engine::live::{plays, LiveDeed, LiveSource};
use aoto_ipc::{AudioRefusal, AudioRefusalReason, MidiInputs, MidiPort, MidiPortState, MidiStatus};

use crate::deck::Deck;
use crate::live::Hub;

/// `midi-send` の入力の番号。機器の入力は 1 から。
const INJECTED: LiveSource = LiveSource(0);

/// つながっている入力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// つなぎ直しても変わらない名前。
    pub id: String,
    pub name: String,
    /// いつのつながりか。抜けて戻った入力は、前と違う番号になる。
    pub arrival: u32,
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
    /// 割り当ての出どころ: 入力の ID ([`Found::id`]) と、いつのつながりか。
    input: Input,
    source: LiveSource,
    hub: Arc<Hub>,
    deck: Arc<Deck>,
    activity: Shared,
}

impl Intake {
    /// `hub` に送るだけのもの。
    #[cfg(test)]
    pub fn to(hub: Arc<Hub>) -> Self {
        Self {
            parser: MidiParser::new(),
            input: Input::device(1, "test".into()),
            source: LiveSource(1),
            hub,
            deck: Arc::default(),
            activity: Shared::default(),
        }
    }

    /// `at` (ホストの時計、ナノ秒。分からなければ `None`) に `bytes` が届いた。
    pub fn receive(&mut self, at: Option<u64>, bytes: &[u8]) {
        // 閉じるほうと同じ錠の中で送る: 「入力がなくなった」のあとに、その入力の発音が並ぶことはない。
        let mut activity = lock(&self.activity);
        if activity.closed {
            return;
        }
        for message in bytes.iter().filter_map(|byte| self.parser.feed(*byte)) {
            activity.received = activity.received.wrapping_add(1);
            activity.last = Some(message);
            let mapped = self.deck.receive(&self.input, at, message);
            play(&self.hub, at, self.source, message, mapped);
        }
    }
}

/// 弾いた音として送る。割り当てが受け取ったもの (`mapped`) は、弾いた音にはしない。
fn play(hub: &Hub, at: Option<u64>, source: LiveSource, message: MidiMessage, mapped: bool) {
    if plays(message) && !mapped {
        hub.send(at, LiveDeed::Message { source, message });
    }
}

/// 開いている入力。
struct Open {
    id: String,
    arrival: u32,
    source: LiveSource,
    activity: Shared,
    connection: Box<dyn Send>,
}

pub struct Controller {
    /// まだつないでいなければ `None`。
    backend: Option<Box<dyn Backend>>,
    hub: Arc<Hub>,
    deck: Arc<Deck>,
    inputs: MidiInputs,
    found: Vec<Found>,
    open: Vec<Open>,
    /// 開けなかった入力 (ID と、いつのつながりか)。抜くか、設定し直すまで、試し直さない。
    failed: Vec<(String, u32)>,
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
    pub fn new(hub: Arc<Hub>, deck: Arc<Deck>, inputs: MidiInputs) -> Self {
        Self {
            backend: None,
            hub,
            deck,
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
        self.list();
        self.arrange();
    }

    /// 入力の一覧を調べ直す。つながりは変えない。
    fn list(&mut self) {
        let Some(backend) = &mut self.backend else {
            return;
        };
        match backend.inputs() {
            Ok(found) => (self.found, self.unavailable) = (found, None),
            // 前の一覧を残す: 開いているものは、使い続ける。
            Err(reason) => self.unavailable = Some(reason),
        }
    }

    /// つながりを、最後に調べた一覧と、使う設定に合わせる。一覧を取れていないあいだは、閉じるだけ。
    fn arrange(&mut self) {
        let here = |id: &str, arrival: u32| {
            let mut found = self.found.iter();
            found.any(|found| found.id == id && found.arrival == arrival)
        };
        self.failed.retain(|(id, arrival)| here(id, *arrival));
        let inputs = &self.inputs;
        let stays = |open: &mut Open| here(&open.id, open.arrival) && inputs.takes(&open.id);
        for closed in self.open.extract_if(.., |open| !stays(open)) {
            let Open {
                id,
                source,
                activity,
                connection,
                ..
            } = closed;
            lock(&activity).closed = true;
            self.hub.send(None, LiveDeed::Release(source));
            let gone = Input::device(source.0, id.into());
            self.deck.with(|surface| surface.forget(&gone));
            drop(connection);
        }
        let Some(backend) = &mut self.backend else {
            return;
        };
        if self.unavailable.is_some() {
            return;
        }
        for found in &self.found {
            let id = &found.id;
            let failed = self.failed.iter().any(|(own, _)| own == id);
            let known = failed || self.open.iter().any(|open| open.id == *id);
            if known || !inputs.takes(id) {
                continue;
            }
            self.sources = self.sources.wrapping_add(1).max(1);
            let source = LiveSource(self.sources);
            let activity = Shared::default();
            let intake = Intake {
                parser: MidiParser::new(),
                input: Input::device(self.sources, id.as_str().into()),
                source,
                hub: Arc::clone(&self.hub),
                deck: Arc::clone(&self.deck),
                activity: Arc::clone(&activity),
            };
            match backend.open(id, intake) {
                Ok(connection) => self.open.push(Open {
                    id: id.clone(),
                    arrival: found.arrival,
                    source,
                    activity,
                    connection,
                }),
                Err(reason) => {
                    crate::report(format_args!(
                        "could not open the MIDI input \"{}\": {reason}",
                        found.name
                    ));
                    self.failed.push((id.clone(), found.arrival));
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
            // 錠は、値を写すあいだだけ: 名前を写すあいだ持つと、届いたもののコールバックを待たせる。
            let activity = open.map(|open| {
                let activity = lock(&open.activity);
                (activity.received, activity.last)
            });
            MidiPort {
                id: found.id.clone(),
                name: found.name.clone(),
                state: match activity {
                    Some(_) => MidiPortState::Open,
                    None if self.failed.iter().any(|(own, _)| *own == found.id) => {
                        MidiPortState::Failed
                    }
                    None => MidiPortState::Off,
                },
                received: activity.map_or(0, |(received, _)| received),
                last: activity.and_then(|(_, last)| last),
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
        let (learning, learns, waiting, missed) = self.deck.with(|surface| {
            let waiting = surface.waiting().to_vec();
            let learning = (surface.learning(), surface.learns());
            (learning.0, learning.1, waiting, surface.missed())
        });
        MidiStatus {
            serial,
            inputs: self.inputs.clone(),
            ports: self.found.iter().map(port).chain(missing).collect(),
            lost: self.hub.lost(),
            learning,
            learns,
            waiting,
            missed,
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
                // つないだばかりのものも選べるよう、調べ直してから確かめる。つながりを変えるのは、受け付けたあと。
                self.list();
                self.check(inputs)?;
                self.inputs = inputs.clone();
                self.failed.clear();
                self.arrange();
            }
            MidiAsk::Send(messages) => {
                for message in messages {
                    let mapped = self.deck.receive(&Input::INJECTED, None, *message);
                    play(&self.hub, None, INJECTED, *message, mapped);
                }
            }
            MidiAsk::Learn { target, only } => {
                self.deck.with(|surface| surface.learn(target, only));
            }
        }
        Ok(self.status())
    }

    /// 選ぶ入力が、どれもつながっているか、すでに選んであるか。
    fn check(&self, wanted: &MidiInputs) -> Result<(), AudioRefusal> {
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

/// テスト用の機器の層。本物の入力は開かない。
#[cfg(test)]
pub mod mock {
    use super::{Arc, Backend, Found, Intake, Mutex};

    #[derive(Default)]
    struct State {
        found: Vec<Found>,
        arrivals: u32,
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
            let mut state = self.state();
            state.arrivals += 1;
            let arrival = state.arrivals;
            state.found.push(Found {
                id: id.to_owned(),
                name: id.to_uppercase(),
                arrival,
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
                    intake.receive(Some(at), bytes);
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
