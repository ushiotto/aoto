//! 入力の音をスピーカーに出してよいか。**答えはここに 1 つだけあり、持っているのは `audio_control::Controller` だけ。**
//!
//! ```text
//!  give (monitor_listen true) ─▶ Consent (番号・文書) ─┬▶ 入力を開く・開けておくのに要る (`audio_input::Inputs`)
//!                                                     └▶ 音を出すのに要る (`audio::Tap`。Watch で、いまの番号と比べる)
//!  withdraw / keep_to / lose ─▶ その場で、どの番号も通らなくなる
//! ```
//!
//! - **取り消しは、届けるものではない。** 数を 1 つ書き換えるだけで、出力のコールバックは次に回ったとき、自分で見て黙る。
//!   頼みの列がいっぱいでも、出力が止まっていても、録音の途中でも、失われない。入力は、制御側だけで閉じる: 誰の返事も待たない。
//! - **1 度取り消したら、戻らない。** 次に出してよいのは、もう 1 度頼まれて、新しい番号ができたときだけ。頼みには、見ていた番号
//!   ([`Consents::turn`]) を添える: 取り消しと行き違いに届いた頼みは、断る。
//! - ファイルにも設定にも書かない。

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use aoto_core::Generation;
use aoto_ipc::AudioRefusal;

/// 「この文書のあいだ、聞いてよい」。作れるのは [`Consents`] だけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Consent {
    number: u32,
    document: Generation,
}

impl Consent {
    pub const fn document(self) -> Generation {
        self.document
    }
}

/// 出力のコールバックから見る、いまの番号。待たず、確保しない。
#[derive(Debug, Clone, Default)]
pub struct Watch(Arc<AtomicU32>);

impl Watch {
    /// `consent` が、いまも通るか。
    pub fn allows(&self, consent: Consent) -> bool {
        self.0.load(Ordering::Acquire) == consent.number
    }
}

#[derive(Debug, Default)]
enum State {
    #[default]
    Unasked,
    Given(Consent),
    /// 入力を使えなくなって、消えた。理由は、頼み直されるか、別の文書になるまで残る。
    Lost(Generation, AudioRefusal),
}

/// 頼まれたことの、ただ 1 つの持ち主。
#[derive(Debug, Default)]
pub struct Consents {
    state: State,
    /// 頼まれるか、取り消されるたびに進む。
    turn: u32,
    /// 通る番号。なければ 0。
    allowed: Watch,
}

impl Consents {
    /// 出してよければ、その番号。
    pub const fn now(&self) -> Option<Consent> {
        match self.state {
            State::Given(consent) => Some(consent),
            State::Unasked | State::Lost(..) => None,
        }
    }

    /// 入力を使えなくなって消えたなら、その理由。
    pub const fn lost(&self) -> Option<&AudioRefusal> {
        match &self.state {
            State::Lost(_, refusal) => Some(refusal),
            State::Unasked | State::Given(_) => None,
        }
    }

    /// 頼む人が見る番号。
    pub const fn turn(&self) -> u32 {
        self.turn
    }

    pub fn watch(&self) -> Watch {
        self.allowed.clone()
    }

    fn turn_to(&mut self, state: State) {
        self.state = state;
        // 0 は「通る番号なし」。
        self.turn = self.turn.checked_add(1).unwrap_or(1);
    }

    /// 頼まれた。もう頼まれていれば、そのまま。
    pub fn give(&mut self, document: Generation) {
        if self.now().is_some_and(|now| now.document == document) {
            return;
        }
        self.turn_to(State::Unasked);
        let number = self.turn;
        self.state = State::Given(Consent { number, document });
        self.allowed.0.store(number, Ordering::Release);
    }

    /// やめるよう頼まれた。頼まれていなくても、番号は進む: 行き違いの「聞き始める」を、あとから通さない。
    pub fn withdraw(&mut self) {
        self.allowed.0.store(0, Ordering::Release);
        self.turn_to(State::Unasked);
    }

    /// いまの文書は `document`。別の文書について頼まれたことは、消える。
    pub fn keep_to(&mut self, document: Generation) {
        let of = match &self.state {
            State::Unasked => return,
            State::Given(consent) => consent.document,
            State::Lost(of, _) => *of,
        };
        if of != document {
            self.withdraw();
        }
    }

    /// 入力を使えなくなった。頼まれていなければ、何もしない (録音が使っていただけなら、録音の結果が言う)。
    pub fn lose(&mut self, refusal: &AudioRefusal) {
        if let Some(consent) = self.now() {
            self.allowed.0.store(0, Ordering::Release);
            self.turn_to(State::Lost(consent.document, refusal.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::Generation;
    use aoto_ipc::{AudioRefusal, AudioRefusalReason};

    use super::Consents;

    #[test]
    fn a_withdrawn_consent_never_passes_again() {
        let mut consents = Consents::default();
        let watch = consents.watch();
        assert_eq!((consents.now(), consents.turn()), (None, 0));
        let refusal = AudioRefusal {
            reason: AudioRefusalReason::InputLost,
            message: "gone".to_owned(),
        };
        let endings: [fn(&mut Consents, &AudioRefusal); 3] = [
            |it, _| it.withdraw(),
            |it, _| it.keep_to(Generation::FIRST.next()),
            |it, refusal| it.lose(refusal),
        ];
        let mut old = Vec::new();
        for end in endings {
            consents.give(Generation::FIRST);
            let given = consents.now().expect("given");
            let turn = consents.turn();
            // もう 1 度頼んでも、同じもののまま。別の文書でなければ、消えない。
            consents.give(Generation::FIRST);
            consents.keep_to(Generation::FIRST);
            assert_eq!((consents.now(), consents.turn()), (Some(given), turn));
            assert!(watch.allows(given));
            end(&mut consents, &refusal);
            old.push(given);
            assert_eq!(consents.now(), None);
            assert!(consents.turn() > turn);
            assert!(old.iter().all(|it| !watch.allows(*it)));
        }
        assert_eq!(consents.lost(), Some(&refusal));
        // 頼まれていないところで失っても、理由は残さない。やめるのは、いつでも番号を進める。
        consents.withdraw();
        let turn = consents.turn();
        consents.lose(&refusal);
        assert_eq!((consents.lost(), consents.turn()), (None, turn));
        consents.withdraw();
        assert!(consents.turn() > turn);
    }
}
