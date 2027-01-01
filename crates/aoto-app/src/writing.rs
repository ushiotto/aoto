//! つまみの動きを、鳴っているクリップのエンベロープに書く。
//!
//! 書くことになっているあいだ ([`aoto_core::Command::EnvelopeArm`])、手が触った値 ([`aoto_core::Session::hands`]) を、触ってから放すまで
//! 1 つの [`Pass`] に溜め、放したときに、1 つの編集にする。途中のものは、文書のどこにもない: 書かれるか、書かれないかのどちらかで、
//! 書きかけはない。決まりは 4 つで、それぞれ 1 か所にある。
//!
//! 1. **どこ** ([`heard::Record`]): 動きの場所 (起動・クリップ・拍) は、動いた時刻だけから 1 度だけ決まり、決まらない動きと、もう終わった
//!    起動の動きは、書かずに、そう言う。
//! 2. **だれが何を** ([`Pass`]): 1 つの `Pass` は、手 1 つと先 1 つのもので、最後に動いたときも、終わりも、自分のものを持ち、触る前から
//!    書いた線までが Undo の 1 段。
//! 3. **いっしょに終わらせる依頼** ([`App::hold`]): 触っているものを書いてから、その依頼を実行し、依頼が断られたら、手も履歴も revision も、
//!    書く前に戻す。
//! 4. **線に重ねる** ([`aoto_core::merged`]): 触っていないところは前と同じ値で、触ったところは聞こえたとおり。
//!
//! # 時刻と、ずれ
//!
//! 動かしたときは、頼む側が UNIX 時刻で言う ([`HandMove::at`])。列や錠で待たされても、ずれない。使うのは「届くまでに、どれだけ
//! 前か」だけで、あとはアプリの、進むだけの時計 ([`Heard::at_ms`]) で数える: 触っているあいだに UNIX 時刻が直されても、書いた
//! ところは動かない。
//!
//! 再生位置は、音声スレッドが次に書くブロックの頭で、動かした値が鳴り始めるのも、次のブロックの頭。だから書いた線は、鳴ったものから、
//! 多くてもブロック 1 つぶんと 1 ms ずれる。時計と音の進み方が違うときは、ブロック 1 つと 5 ms 離れたところで数え直すので
//! ([`heard`])、そのぶんまで。つまみは、次に動くまで同じ値で鳴るので、動きは段として書く。[`JOINED_MS`] より近い動きのあいだ
//! だけは、線で書く: 線の途中の値は、鳴っていた段から、多くてもそのぶんだけ早い。
//!
//! スピーカーまでの遅れ (デバイスのバッファと、出力の遅れと、先読みするデバイス) は、直さない: 手は、それだけ遅れて聞こえた音に合わせて
//! 動くので、書いた線も、そのぶん遅い。画面が動きを知るまでの遅れも同じ。
//!
//! # いつ終わるか
//!
//! 終わりは、次のうち**いちばん早いもの**。どれも、起きたときの時刻で決まり、アプリがいつ知ったかには依らない ([`Pass::close`])。
//!
//! - 放した ([`HandGrip::Released`])。
//! - 黙った: 放すときの分からないもの ([`HandGrip::Loose`]) は、最後に動いてから [`LET_GO_MS`]。掴んでいるものも、
//!   [`LET_GO_HELD_MS`] 何も届かなければ。そのあとの動きは、別の `Pass`。
//! - そのトラックで次の起動が始まった・止まった、フォローアクションで移った。前のクリップには、そこまでを書く。
//! - 同じ値を、別の手 (別の合言葉) が触った。
//! - 曲が止まった。頭出し、停止、保存、つまみを動かすのではない編集 (Undo も) の、**すぐ前**。
//!
//! 終わったと分かっても、もっと早い終わりが遅れて届くかもしれないので、すぐには書かない ([`Writer::settle`])。書くのは、放したと届いたか、
//! その手が次のところで動いたか、別の依頼が終わらせたときで、どれも来なければ、最後に何か届いてから [`LATE_MS`] で。ほかの手が動いて
//! いても待たない: 溜まるのは、手と先の組ごとに、いま触っているものと、終わったばかりのものの 2 つまで。
//! 終わった起動の動きは、まだ書いていない `Pass` の続きとしてだけ受け取る。
//!
//! 終わらせた線は、依頼とは別の、自分の段と、自分の知らせになる。頼んだ側が前提にした revision は、書く前のものでも通る
//! ([`Document::overtake`])。ただし、書いた線そのものを変える依頼には、その線を見ていてもらう。触っている線を変える依頼は、触っている
//! ものを終わらせない: 放したときに、変わった線の上に書く。
//!
//! 触っているものは、保存していない作業に数える ([`App::dirty`])。別の文書に替えて、保存していない作業を捨てたら、一緒に捨てる。
//!
//! # 持つ量
//!
//! 1 刻みも違わない動きは、届いたときに捨て、点の上限に届いたら、そこで溜めるのをやめて、そう言う ([`Stroke`])。何時間触っていても、
//! 持つ量も、書くときの仕事も、つまみの数だけで決まる。

pub(crate) mod count;
mod heard;
pub(crate) mod pace;

use aoto_core::{
    merged, Automated, Automation, Beats, Clip, ClipId, Command, CommandClass, CommandError, Drawn,
    EnvelopeTarget, EnvelopeTargetRef, Hand, Host, HostRef, LineHomeRef, LineTargetRef, ParamValue,
    Position, Project, Ref, ResumeScope, Session, Stroke, TrackId, ValueError, Written,
    MAX_ENVELOPES_PER_CLIP,
};
use aoto_ipc::{
    DocumentId, Expected, HandGrip, HandMove, Heard, PlayheadChange, Request, RequestClass, View,
    WriteRefusal, WriteRefusalReason, Writing, WritingHand,
};

use crate::document::Overtaken;
use crate::{App, Entry, Error, Withheld};
use heard::{Ended, Nowhere, Place, Record};

pub use heard::REMEMBERED_MS;

/// 放すときの分からない手が、これだけ動かなければ、放したことになる。
pub const LET_GO_MS: u64 = 800;
/// 掴んでいる手も、これだけ何も届かなければ、放したことになる。放したと言うはずの相手が、いなくなっている (窓の読み直し、途中で
/// 終わった台本)。
pub const LET_GO_HELD_MS: u64 = 60_000;
/// 終わったものを、書かずに待つ長さ: もっと早く放していたという知らせが、これだけは遅れてよい。
pub const LATE_MS: u64 = 500;
/// これより近い動きのあいだは、線で書く。画面 (1 秒に 60 回) も MIDI も、続けて動いているあいだは、これより細かく届く。
pub const JOINED_MS: u64 = 20;
/// 書かなかった理由を覚えておく数。
const REFUSALS: usize = 16;

/// 触ってから、書くまで。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// 触っている。
    Going,
    /// 起動が終わった。もっと早く放していたという知らせを、少し待つ。
    Over,
    /// もう待たない: 書いてよい。
    Done,
}

/// 触ってから放すまで: 手 1 つの、先 1 つ。
#[derive(Debug, Clone)]
struct Pass {
    /// 手の合言葉。言わない依頼 (`dispatch`) のものは `None`。
    hand: Option<String>,
    track: TrackId,
    target: Automated,
    clip: ClipId,
    launch: u64,
    held: bool,
    /// 触る前の、つまみの値。
    before: ParamValue,
    /// 触る前の、履歴の位置。
    since: Position,
    stroke: Stroke,
    /// 最後に動いたときと、そこの長さ。
    last: (u64, u64),
    /// この手から最後に何か届いたか、起動が終わったと分かった時刻。
    news: u64,
    /// 分かっている、いちばん早い終わりの長さ。
    end: Option<u64>,
    stage: Stage,
    /// 点の上限に届いて、溜めるのをやめた。
    full: bool,
}

impl Pass {
    const fn own(&self) -> (TrackId, Automated) {
        (self.track, self.target)
    }

    /// 手の側の言い方での [`own`](Self::own)。
    const fn at(&self) -> (Host<TrackId>, Automated) {
        (Host::Track(self.track), self.target)
    }

    fn is_over(&self) -> bool {
        self.stage == Stage::Over
    }

    fn is_done(&self) -> bool {
        self.stage == Stage::Done
    }

    /// 黙って放したことになる時刻。
    const fn silent_at(&self) -> u64 {
        let patience = if self.held { LET_GO_HELD_MS } else { LET_GO_MS };
        self.last.0.saturating_add(patience)
    }

    /// `end` で終わる。もっと早い終わりが分かっていれば、そのまま。動いてすぐ放しても、動きは 1 つの動き。
    fn close(&mut self, end: u64) {
        let end = end.max(self.last.1.saturating_add(1));
        self.end = Some(self.end.map_or(end, |own| own.min(end)));
    }

    /// 時刻 `at` に放した。
    fn let_go(&mut self, record: &Record, at: u64) {
        let at = at.max(self.last.0.saturating_add(1));
        let end = record.reached(self.track, self.launch, self.clip, at);
        self.close(end.unwrap_or(self.last.1));
    }

    /// 時刻 `now` で、もう待たない。それより前に黙っていたなら、そこまで。
    fn finish(&mut self, record: &Record, now: u64) {
        self.let_go(record, self.silent_at().min(now));
        self.stage = Stage::Done;
    }

    /// 時刻 `now` で、まだ触っているか。
    fn is_going(&self, now: u64) -> bool {
        self.stage == Stage::Going && self.end.is_none() && now < self.silent_at()
    }
}

/// 書いているところ。
#[derive(Debug, Default)]
pub(crate) struct Writer {
    record: Record,
    /// 触り始めた順。
    passes: Vec<Pass>,
    refused: Vec<WriteRefusal>,
    /// `refused` は、どの文書でのことか。
    of: Option<DocumentId>,
    /// `refused` を、まだ画面に知らせていないか。
    news: bool,
    /// 書いたもの。まだ画面に知らせていない。
    written: Vec<Request>,
}

/// 依頼を試すあいだ取っておく、書く前のもの。[`App::keep`] か [`App::give_back`] に渡す。
#[must_use = "通ったら keep、断られたら give_back"]
pub(crate) struct Held(Option<Box<Before>>);

struct Before {
    session: Session,
    overtaken: Option<Overtaken>,
    passes: Vec<Pass>,
    refused: Vec<WriteRefusal>,
    news: bool,
    /// 知らせる前のものの数。
    told: usize,
    /// 通ったら、記録に書き留めるもの。
    entries: Vec<Entry>,
}

/// 画面に出す理由。
type Refusal = (WriteRefusalReason, Option<(TrackId, Automated)>);

impl Writer {
    /// 別の文書になった。保存していない作業と一緒に、触っているものも捨てる。
    pub(crate) fn drop_passes(&mut self) {
        self.passes.clear();
        self.record = Record::default();
    }

    /// 先 1 つに、理由は 1 つ。新しいものが残る。
    fn refuse(&mut self, (reason, own): Refusal) {
        let refusal = WriteRefusal {
            reason,
            track: own.map(|own| own.0),
            target: own.map(|own| own.1),
        };
        self.news |= !self.refused.contains(&refusal);
        self.refused
            .retain(|own| (own.track, own.target) != (refusal.track, refusal.target));
        self.refused.push(refusal);
        let over = self.refused.len().saturating_sub(REFUSALS);
        self.refused.drain(..over);
    }

    /// 時刻 `now` までに終わっていて、遅れて届くものも、もう待たないものは、書いてよい。黙った手が、ほかの先をまだ動かしているなら、一緒に
    /// 書けるように待つ (割り当てたつまみの、端に届いた先など)。
    fn settle(&mut self, now: u64) {
        let going: Vec<Option<String>> = self
            .passes
            .iter()
            .filter(|pass| pass.is_going(now))
            .map(|pass| pass.hand.clone())
            .collect();
        for pass in &mut self.passes {
            let ended = pass.is_over() || !pass.is_going(now) && !going.contains(&pass.hand);
            if ended && now >= pass.news.saturating_add(LATE_MS) {
                pass.finish(&self.record, now);
            }
        }
    }

    /// 起動の終わったものは、そこまで。`streams` は、音の流れがまだあるか: なければ、待つものもない。
    fn cut(&mut self, ended: &[Ended], streams: bool) {
        let now = self.record.now();
        for own in ended {
            let here = |pass: &&mut Pass| {
                (pass.track, pass.launch, pass.clip) == (own.track, own.launch, own.clip)
            };
            for pass in self.passes.iter_mut().filter(here) {
                pass.close(own.end);
                pass.stage = Stage::Over;
                pass.news = now;
            }
        }
        for pass in self.passes.iter_mut().filter(|_| !streams) {
            pass.finish(&self.record, now);
        }
    }
}

/// つまみを動かすだけか、書くところに関わらない再生のコマンドか、線そのものを変えるコマンド。
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "迷ったら書く: 書いてから実行すれば、どのコマンドでも正しい"
)]
fn goes_with_writing(command: &Command) -> bool {
    match command {
        Command::DeviceSetParam { .. }
        | Command::TrackSetMix { .. }
        | Command::SendSet { .. }
        | Command::MasterSetVolume { .. }
        | Command::MacroSet { .. }
        | Command::ClipLaunch { .. }
        | Command::ArrangeReturn { now: false, .. }
        | Command::SceneLaunch { .. }
        | Command::TrackStop { .. }
        | Command::EnvelopeSet { .. }
        | Command::EnvelopeClear { .. }
        | Command::EnvelopeSetPoint { .. }
        | Command::EnvelopeMovePoint { .. }
        | Command::EnvelopeRemovePoint { .. } => true,
        Command::EnvelopeArm { armed } => *armed,
        _ => false,
    }
}

/// 再生位置を動かすコマンドか。
const fn jumps(command: &Command) -> bool {
    matches!(
        command,
        Command::TransportSeek { .. }
            | Command::TransportStart
            | Command::TransportStop
            | Command::TransportToggle
    )
}

fn is_of_master(command: &Command) -> bool {
    matches!(
        command,
        Command::MasterSetVolume { .. }
            | Command::DeviceSetParam {
                track: Host::Master,
                ..
            }
            | Command::MacroSet {
                track: Host::Master,
                ..
            }
    )
}

/// コマンドでの、先の指し方。
fn named(target: Automated) -> EnvelopeTargetRef {
    match target {
        EnvelopeTarget::DeviceParam { device, param } => EnvelopeTarget::DeviceParam {
            device: Ref::Id { id: device },
            param,
        },
        EnvelopeTarget::TrackMix { param } => EnvelopeTarget::TrackMix { param },
        EnvelopeTarget::SendLevel { to } => EnvelopeTarget::SendLevel {
            to: Ref::Id { id: to },
        },
    }
}

/// 手の動きのくわしいところ。言わない依頼 (`dispatch`・`batch`) では、いま動いて、いつ放すか分からない。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Touching<'a> {
    pub(crate) gesture: Option<&'a str>,
    pub(crate) grip: HandGrip,
    pub(crate) moves: &'a [HandMove],
    pub(crate) commands: &'a [Command],
}

impl<'a> Touching<'a> {
    pub(crate) const fn now(gesture: Option<&'a str>, commands: &'a [Command]) -> Self {
        Self {
            gesture,
            grip: HandGrip::Loose,
            moves: &[],
            commands,
        }
    }
}

impl App {
    fn is_armed(&self) -> bool {
        self.document.session().runtime().is_writing()
    }

    /// 書くところの知らせ ([`aoto_ipc::Playhead::writing`])。
    pub(crate) fn writing(&self) -> Option<Box<Writing>> {
        let now = self.writer.record.now();
        let open = self.writer.passes.iter().filter(|pass| pass.is_going(now));
        let hands = open.map(|pass| WritingHand {
            track: pass.track,
            clip: pass.clip,
            target: pass.target,
        });
        let here = self.writer.of == Some(self.document.id());
        let writing = Writing {
            armed: self.is_armed(),
            hands: hands.collect(),
            refused: if here {
                self.writer.refused.clone()
            } else {
                Vec::new()
            },
        };
        (writing != Writing::default()).then(|| Box::new(writing))
    }

    /// 音声スレッドが最後に書いた位置。
    pub(crate) fn heard(&self) -> Option<Heard> {
        self.sound.playhead(&self.document)
    }

    /// つまみの動きを書くことになっているなら、いまの時刻 (UNIX 時刻のミリ秒)。
    pub(crate) fn writing_clock(&self) -> Option<u64> {
        let armed = self.document.session().runtime().is_writing();
        let heard = armed.then(|| self.sound.playhead(&self.document));
        heard.flatten().map(|heard| heard.unix_ms)
    }

    /// `request` が、書いているつまみの手を、再生位置を動かして終わらせるなら、待っている動き ([`crate::surface::Surface::take_turn`]) を先に
    /// 当てたあとで実行するもの。前提の revision は、ここで、当てる前のいまと比べ、返すものからは除く: 当てると進むので。前提がいまと違うなら
    /// `None`: 先に何も当てずに、`request` をそのまま渡せば、断られる。
    #[must_use]
    pub fn after_moves(&self, request: &Request) -> Option<Request> {
        let Request::Dispatch {
            command,
            expected,
            gesture,
        } = request
        else {
            return None;
        };
        let ends = jumps(command) && self.document.session().runtime().is_writing();
        (ends && self.document.expect(*expected).is_ok()).then(|| Request::Dispatch {
            command: command.clone(),
            expected: Expected {
                revision: None,
                ..*expected
            },
            gesture: gesture.clone(),
        })
    }

    /// 見回りで分かった、書かなかった理由。まだ知らせていなければ、いまの表示を返す。
    pub fn writing_refused(&mut self) -> Option<PlayheadChange> {
        std::mem::take(&mut self.writer.news).then(|| self.playhead())
    }

    /// 触っているものを、時刻に合わせて進める: 放したことになったもの、起動や曲が終わったものを書く。アプリ本体が、時間を決めて呼ぶ。
    /// 返すのは、前に呼んでから書いたものすべてと (依頼の前に書いたものも)、いまの表示。画面の外から来た依頼と同じように知らせる。
    /// 書くことになっていなければ、何もしない。
    pub fn tend_writing(&mut self) -> Vec<(Withheld<View>, Request)> {
        if self.is_armed() || !self.writer.passes.is_empty() {
            self.listen();
        }
        let written = std::mem::take(&mut self.writer.written);
        if written.is_empty() {
            return Vec::new();
        }
        let view = self.bare_view();
        let told = written
            .into_iter()
            .map(|own| (self.news(view.clone()), own));
        told.collect()
    }

    /// 依頼を実行する前に、もう終わっているものを書く。返すのは、いまの再生位置 (書くことになっていなければ、読まない)。
    pub(crate) fn before_request(&mut self, request: &Request) -> Option<Heard> {
        let idle = self.writer.passes.is_empty() && !self.is_armed();
        if idle || request.class() == RequestClass::Read {
            return None;
        }
        let document = Some(self.document.id());
        if self.writer.of != document {
            self.writer.refused.clear();
            self.writer.of = document;
        }
        let heard = self.listen();
        self.part(request, heard.as_ref());
        heard
    }

    /// 依頼 `request` の手が、起動の終わったものから離れて動いたなら、それを先に書く: 次に触ったことは、別の段になる。
    fn part(&mut self, request: &Request, heard: Option<&Heard>) {
        let (commands, gesture, moves) = match request {
            Request::Touch {
                commands,
                gesture,
                moves,
                ..
            } => (commands.as_slice(), Some(gesture), moves.as_slice()),
            Request::Batch {
                commands, gesture, ..
            } => (commands.as_slice(), gesture.as_ref(), &[][..]),
            Request::Dispatch {
                command, gesture, ..
            } => (std::slice::from_ref(command), gesture.as_ref(), &[][..]),
            _ => return,
        };
        let Some(heard) = heard.filter(|_| self.writer.passes.iter().any(Pass::is_over)) else {
            return;
        };
        let session = self.document.session();
        let hands: Vec<_> = session.hands_of(commands).collect();
        let writer = &mut self.writer;
        for pass in writer.passes.iter_mut().filter(|pass| pass.is_over()) {
            let own = |hand: &&Hand| (hand.track, hand.target) == pass.at();
            let Some(hand) = hands.iter().find(own) else {
                continue;
            };
            let goes_on = moves
                .iter()
                .filter(|own| own.command == hand.command + 1)
                .filter_map(|own| writer.record.place(pass.track, told(own.at, heard)?).ok())
                .any(|own| (own.launch, own.clip) == (pass.launch, pass.clip));
            if pass.hand.as_ref() == gesture && !goes_on {
                pass.finish(&writer.record, heard.at_ms);
            }
        }
        self.write_done();
    }

    /// いま何が鳴っているかを記録に書き足し、もう終わっているものを書く。
    fn listen(&mut self) -> Option<Heard> {
        let heard = self.sound.playhead(&self.document);
        let writer = &mut self.writer;
        let ended = writer.record.hear(heard.as_ref(), self.document.session());
        writer.cut(&ended, heard.is_some());
        let now = writer.record.now();
        writer.settle(now);
        self.write_done();
        heard
    }

    /// 書いてよいものを書く。だれの依頼でもない。
    fn write_done(&mut self) {
        if self.writer.passes.iter().any(Pass::is_done) {
            let entries = self.draw_done();
            self.noted(&entries);
        }
    }

    /// 書いた線を、記録と音に渡す。
    fn noted(&mut self, entries: &[Entry]) {
        if !entries.is_empty() {
            self.journal(entries);
            self.sequence = self.sequence.saturating_add(1);
            self.sound.publish(&mut self.document, &mut self.notes);
        }
    }

    /// 触っているもののうち、コマンド `commands` が終わらせるものを、先に書く。同じ値を、別の手が触るのも、前の手の終わり。
    pub(crate) fn hold_for(&mut self, commands: &[Command], gesture: Option<&str>) -> Held {
        let ends_all = !commands.iter().all(goes_with_writing);
        let touched: Vec<_> = self
            .document
            .session()
            .hands_of(commands)
            .map(|hand| (hand.track, hand.target))
            .collect();
        self.hold(|pass| {
            ends_all || pass.hand.as_deref() != gesture && touched.contains(&pass.at())
        })
    }

    /// 触っているものを、すべて、先に書く。
    pub(crate) fn hold_all(&mut self) -> Held {
        self.hold(|_| true)
    }

    /// `ends` のものを、いままでで書く。書く前のものを取っておくので、あとの依頼が断られたら、なかったことにできる。
    fn hold(&mut self, ends: impl Fn(&Pass) -> bool) -> Held {
        if !self.writer.passes.iter().any(&ends) {
            return Held(None);
        }
        // いままでに起動の終わったものは、依頼が断られても、終わっている。
        let heard = self.sound.playhead(&self.document);
        let session = self.document.session();
        let ended = self.writer.record.hear(heard.as_ref(), session);
        self.writer.cut(&ended, heard.is_some());
        let mut before = Box::new(Before {
            session: self.document.session().clone(),
            overtaken: self.document.overtaken().cloned(),
            passes: self.writer.passes.clone(),
            refused: self.writer.refused.clone(),
            news: self.writer.news,
            told: self.writer.written.len(),
            entries: Vec::new(),
        });
        let writer = &mut self.writer;
        let now = writer.record.now();
        for pass in writer.passes.iter_mut().filter(|pass| ends(pass)) {
            pass.finish(&writer.record, now);
        }
        before.entries = self.draw_done();
        Held(Some(before))
    }

    /// 先に書いてから実行した依頼が通った。返すのは、記録に書き留めるもの: 依頼が編集なら、その前に。
    pub(crate) fn keep(&mut self, held: Held) -> Vec<Entry> {
        let entries = held.0.map_or_default(|before| before.entries);
        if !entries.is_empty() {
            self.sequence = self.sequence.saturating_add(1);
            self.sound.publish(&mut self.document, &mut self.notes);
        }
        entries
    }

    /// 先に書いてから実行した依頼が断られた。手も、履歴も、revision も、書く前に戻す。
    pub(crate) fn give_back(&mut self, held: Held) {
        if let Some(before) = held.0 {
            self.document.give_back(before.session, before.overtaken);
            self.writer.passes = before.passes;
            self.writer.refused = before.refused;
            self.writer.news = before.news;
            self.writer.written.truncate(before.told);
        }
    }

    /// 保存していない変更があるか。触っていて、まだ書いていないものも数える。
    #[must_use]
    pub fn dirty(&self) -> bool {
        self.document.dirty()
            || !self.writer.passes.is_empty()
            || self.performing.has_begun()
            || self.notes.has_notes()
    }

    /// 書いた線を変えるのに、その線を見ていない依頼を断る。コマンドは順に実行されるので、それぞれが出会う線で見る: 前のコマンドが
    /// クリップを動かしていても、同じ線。`seen` は、頼んだ側が見ていた revision。
    pub(crate) fn expect_edits(
        &self,
        expected: Expected,
        commands: &[Command],
    ) -> Result<(), Error> {
        let session = self.document.session();
        let (Some(expected), Some(written)) = (expected.revision, self.document.written_since())
        else {
            return Ok(());
        };
        let actual = session.revision();
        if expected == actual || !commands.iter().any(|own| line_of(own).is_some()) {
            return Ok(());
        }
        let mut trial = session.clone();
        for command in commands {
            let line = envelope_of(trial.project(), command);
            if line.is_some_and(|line| written.contains(&line)) {
                return Err(CommandError::StaleRevision { expected, actual }.into());
            }
            // 通らないなら、依頼も通らない。
            if trial.dispatch(command).is_err() {
                break;
            }
        }
        Ok(())
    }

    /// 手の依頼が、通るものか: 並びと、動きの指すつまみと、値。
    pub(crate) fn check_moves(
        &self,
        commands: &[Command],
        moves: &[HandMove],
    ) -> Result<(), CommandError> {
        self.document.session().check_hands(commands)?;
        for own in moves {
            let command = own
                .command
                .checked_sub(1)
                .and_then(|index| commands.get(index));
            let command = command.ok_or_else(|| {
                let count = commands.len();
                CommandError::from(ValueError::MoveOfNoCommand {
                    command: own.command,
                    count,
                })
            })?;
            command.check_move(own.value)?;
        }
        Ok(())
    }

    /// 触っているものを、すべて書く。
    pub(crate) fn end_writing(&mut self) {
        let held = self.hold_all();
        let entries = self.keep(held);
        self.journal(&entries);
    }

    /// 書いてよいものを書く。1 つの手のものは、まとめて 1 つの編集にする。返すのは、記録に書き留めるもの。
    fn draw_done(&mut self) -> Vec<Entry> {
        let passes = std::mem::take(&mut self.writer.passes);
        let (done, open): (Vec<Pass>, _) = passes.into_iter().partition(Pass::is_done);
        self.writer.passes = open;
        let before = self.document.session().revision();
        // 同じ線は、触った順に、1 つずつ重ねる。
        let mut groups: Vec<Vec<Pass>> = Vec::new();
        for pass in done {
            let same = |own: &Pass| (own.clip, own.target) == (pass.clip, pass.target);
            let again = groups.iter().flatten().any(same);
            let hands = |own: &&mut Vec<Pass>| own.iter().all(|own| own.hand == pass.hand);
            match groups.iter_mut().rfind(hands).filter(|_| !again) {
                Some(group) => group.push(pass),
                None => groups.push(vec![pass]),
            }
        }
        let mut entries = Vec::new();
        let mut lines = Vec::new();
        for group in groups {
            let own: Vec<_> = group.iter().map(|own| (own.clip, own.target)).collect();
            if let Some(entry) = self.draw(group) {
                entries.push(entry);
                lines.extend(own);
            }
        }
        if !entries.is_empty() {
            self.document.overtake(before, lines);
        }
        entries
    }

    /// 手 1 つの線を、まとめて書く。
    fn draw(&mut self, group: Vec<Pass>) -> Option<Entry> {
        let mut own: Vec<Ready> = Vec::with_capacity(group.len());
        for pass in group {
            match self.ready(&pass, &own) {
                Ok(ready) => own.push(ready),
                Err(reason) => self.writer.refuse((reason, Some(pass.own()))),
            }
        }
        let (Some(first), launches) = (own.first(), self.sound.launches(&self.document)) else {
            return None;
        };
        let hand = first.hand.clone();
        let lines: Vec<Drawn> = own.iter().map(|own| own.line.clone()).collect();
        if let Err(error) = self.document.draw(&lines, &launches) {
            let reason = match error {
                CommandError::TooManyParts { .. } => WriteRefusalReason::DocumentFull,
                _ => WriteRefusalReason::Gone,
            };
            for own in &own {
                self.writer.refuse((reason, Some((own.track, own.target))));
            }
            return None;
        }
        let since = self.document.session().position();
        for own in &own {
            // ここからは、書いた線が鳴る。先もトラックも、いま書いたところにある。
            let resume = Command::EnvelopeResume {
                scope: ResumeScope::Value {
                    track: Host::Track(Ref::Id { id: own.track }),
                    target: named(own.target).into(),
                },
            };
            drop(self.document.dispatch(&resume, None, &launches));
            if own.full {
                let reason = WriteRefusalReason::TooManyPoints;
                self.writer.refuse((reason, Some((own.track, own.target))));
            }
            // 同じつまみに、もう触っているもの: ここまでの値は、いまの段のもの。
            let at = (Host::Track(own.track), own.target);
            let passes = self.writer.passes.iter_mut();
            for pass in passes.filter(|pass| pass.at() == at) {
                pass.since = since;
            }
        }
        let mut commands: Vec<Command> = lines.iter().map(|own| own.command.clone()).collect();
        let expected = Expected::NOTHING;
        let told = match commands.pop() {
            Some(command) if commands.is_empty() => Request::Dispatch {
                command,
                expected,
                gesture: hand,
            },
            last => {
                commands.extend(last);
                Request::Batch {
                    commands,
                    expected,
                    gesture: hand,
                }
            }
        };
        self.writer.written.push(told);
        Some(Entry::Draw { lines })
    }

    /// 同じつまみ `targets` に触っているもの: ここまでの値は、いま書いた段のもの。
    pub(crate) fn begin_passes_anew(&mut self, targets: &[(Host<TrackId>, Automated)]) {
        let since = self.document.session().position();
        let passes = self.writer.passes.iter_mut();
        for pass in passes.filter(|pass| targets.contains(&pass.at())) {
            pass.since = since;
        }
    }

    /// `pass` を書いた線。`others` は、一緒に書くもの。
    fn ready(&self, pass: &Pass, others: &[Ready]) -> Result<Ready, WriteRefusalReason> {
        let project = self.document.session().project();
        let clip = clip_of(project, pass.track, pass.clip).ok_or(WriteRefusalReason::Gone)?;
        let end = Beats::from_ticks(pass.end.unwrap_or(pass.last.1));
        let old = clip.envelope(pass.target.into());
        let mut new = others.iter().filter(|own| own.new_in == Some(pass.clip));
        let taken = clip.envelopes.len() + new.by_ref().count();
        if old.is_none() && taken >= MAX_ENVELOPES_PER_CLIP {
            return Err(WriteRefusalReason::TooManyEnvelopes);
        }
        let (points, full) = match merged(old, pass.before, length(clip), &pass.stroke, end) {
            Written::Whole(points) => (points, pass.full),
            Written::Until(_, points) => (points, true),
            Written::Full => return Err(WriteRefusalReason::TooManyPoints),
            Written::Untouched => return Err(WriteRefusalReason::Late),
        };
        Ok(Ready {
            hand: pass.hand.clone(),
            track: pass.track,
            target: pass.target,
            new_in: old.is_none().then_some(pass.clip),
            full,
            line: Drawn {
                command: Command::EnvelopeSet {
                    track: pass.track.into(),
                    scene: pass.clip.into(),
                    target: named(pass.target).into(),
                    points,
                },
                since: pass.since,
            },
        })
    }

    /// 依頼が通ったあと。手が触ったものを溜め、放したなら書く。`since` は、依頼の前の、履歴の位置。
    pub(crate) fn after_touching(
        &mut self,
        touching: Touching<'_>,
        since: Position,
        heard: Option<&Heard>,
    ) {
        if !self.is_armed() {
            // いま切った。書くものは、もうない。
            self.writer.record = Record::default();
            return;
        }
        if heard.is_none() {
            // いま入れた。ここからの動きを書く。
            self.listen();
        }
        let jumps = touching.commands.iter().any(jumps);
        self.writer.record.asked(self.document.session(), jumps);
        // 再生のコマンドは、前の編集の手を残している。
        let edits = |own: &Command| own.class() == CommandClass::Edit && goes_with_writing(own);
        let turned = !touching.commands.is_empty() && touching.commands.iter().all(edits);
        if turned {
            let hands = self.document.session().hands().to_vec();
            let refusals = self.gather_all(&hands, touching, since, heard);
            for refusal in refusals {
                self.writer.refuse(refusal);
            }
        }
        if let (HandGrip::Released { at }, Some(heard)) = (touching.grip, heard) {
            // 放したことは、時刻がおかしくても、確か: 先の時刻なら、いま。ずっと前なら、最後に動いたとき。
            let known = told(at, heard);
            let at = known.unwrap_or(if at > heard.unix_ms { heard.at_ms } else { 0 });
            let writer = &mut self.writer;
            let own = |pass: &&mut Pass| pass.hand.as_deref() == touching.gesture;
            for pass in writer.passes.iter_mut().filter(own) {
                pass.let_go(&writer.record, at);
                pass.finish(&writer.record, heard.at_ms);
            }
        }
        self.write_done();
    }

    /// 手 `hands` の動きを、触っているものに足す。返すのは、書かないものと、その理由。
    fn gather_all(
        &mut self,
        hands: &[Hand],
        touching: Touching<'_>,
        since: Position,
        heard: Option<&Heard>,
    ) -> Vec<Refusal> {
        let mut refusals = Vec::new();
        if touching.commands.iter().any(is_of_master) {
            refusals.push((WriteRefusalReason::Master, None));
        }
        // 触り直したら、前の理由は消える。
        let fresh = self.writer.passes.iter().all(|pass| pass.end.is_some());
        for hand in hands {
            let stored = self.document.session().project();
            let stored = stored.stored(hand.track, hand.target);
            let unix = heard.map_or(0, |own| own.unix_ms);
            let Some(moves) = moves_of(touching, hand, stored, unix) else {
                continue;
            };
            if fresh {
                self.writer.refused.clear();
            }
            // マスターの値は、クリップには書けない (わけは、上で言った)。上書きにはなる。
            let Host::Track(id) = hand.track else {
                self.document.take_over(std::slice::from_ref(hand));
                continue;
            };
            let own = (id, hand.target);
            self.writer
                .refused
                .retain(|refusal| (refusal.track, refusal.target) != (Some(own.0), Some(own.1)));
            let missed = match heard.filter(|heard| heard.rolling) {
                None => Some(WriteRefusalReason::Stopped),
                Some(_) if hand.target.automation() == Automation::Never => {
                    Some(WriteRefusalReason::NotAutomatable)
                }
                Some(heard) => self.gather((id, hand), &moves, touching, since, heard),
            };
            refusals.extend(missed.map(|reason| (reason, Some(own))));
            // 値の戻った手も、鳴っている線から、つまみを取っている。
            self.document.take_over(std::slice::from_ref(hand));
        }
        // 演奏を録っているあいだは、クリップに書けないものは、曲に書く ([`crate::knobs`])。
        let along = self.performing.has_begun();
        refusals.retain(|(reason, _)| {
            !along
                || !matches!(
                    reason,
                    WriteRefusalReason::Master | WriteRefusalReason::NoClip
                )
        });
        refusals
    }

    /// 手 1 つの動き `moves` (UNIX 時刻と値) を、鳴っていたところに足す。返すのは、足さなかった動きの、最後の理由。
    fn gather(
        &mut self,
        (track, hand): (TrackId, &Hand),
        moves: &[(u64, ParamValue)],
        touching: Touching<'_>,
        since: Position,
        heard: &Heard,
    ) -> Option<WriteRefusalReason> {
        let project = self.document.session().project();
        let writer = &mut self.writer;
        let mut missed = None;
        let mut value = hand.before;
        for (at, next) in moves {
            let before = std::mem::replace(&mut value, *next);
            let own = Moved {
                track,
                at: told(*at, heard),
                before,
                value: *next,
                since,
            };
            missed = writer.moved(project, hand, touching, &own).err().or(missed);
        }
        missed
    }
}

/// 手 `hand` の動き (UNIX 時刻と、先の値)。`stored` は、いまの値。一緒に送られてきただけで、動いていなければ `None`。
pub(crate) fn moves_of(
    touching: Touching<'_>,
    hand: &Hand,
    stored: Option<ParamValue>,
    unix_ms: u64,
) -> Option<Vec<(u64, ParamValue)>> {
    let own = touching.moves.iter();
    let mut moves: Vec<(u64, ParamValue)> = own
        .filter(|own| own.command == hand.command + 1)
        // マクロの動きは、つまみの位置。ここから先は、先ごとの値で、ふつうのつまみと同じ。値は、もう確かめてある (`check_moves`)。
        .filter_map(|own| Some((own.at, hand.reached(own.value).ok()?)))
        .collect();
    if moves.is_empty() && !touching.moves.is_empty() && !hand.moved {
        return None;
    }
    // 詳しく言わなかった手は、いま動いた。言ったものも、終わりは、いまの値。
    if let Some(now) = stored.filter(|now| moves.last().is_none_or(|own| own.1 != *now)) {
        moves.push((unix_ms, now));
    }
    Some(moves)
}

/// 書くばかりになった線 1 つ。
struct Ready {
    hand: Option<String>,
    track: TrackId,
    target: Automated,
    /// 新しい線なら、足すクリップ。
    new_in: Option<ClipId>,
    full: bool,
    line: Drawn,
}

/// 動き 1 つ。
struct Moved {
    track: TrackId,
    /// アプリの時計で。分からなければ `None`。
    at: Option<u64>,
    /// 前の値と、動かした値。
    before: ParamValue,
    value: ParamValue,
    since: Position,
}

impl Writer {
    /// 動き 1 つを、その時刻に鳴っていたところに足す。触っていなければ、触り始める。
    fn moved(
        &mut self,
        project: &Project,
        hand: &Hand,
        touching: Touching<'_>,
        own: &Moved,
    ) -> Result<(), WriteRefusalReason> {
        let value = hand.target.accept(own.value);
        let value = value.map_err(|_| WriteRefusalReason::Gone)?;
        let at = own.at.ok_or(WriteRefusalReason::Late)?;
        let place = self.record.place(own.track, at);
        let place = place.map_err(|nowhere| match nowhere {
            Nowhere::Silent => WriteRefusalReason::NoClip,
            Nowhere::Over => WriteRefusalReason::Late,
        })?;
        let clip = clip_of(project, own.track, place.clip).ok_or(WriteRefusalReason::Gone)?;
        let length = length(clip);
        let pass = self.pass_at(hand, touching, own, at, place, clip)?;
        pass.held = touching.grip == HandGrip::Held;
        if pass.full {
            // 理由は、書くときに言う。
            pass.last.0 = pass.last.0.max(at);
            return Ok(());
        }
        if at < pass.last.0 {
            // 同じ手の、前の動きより前。時計が直された。場所ではなく時刻で比べる: 数え直したすぐあとは、いくつもの時刻が 1 つの場所に
            // なり、場所では、前の動きを黙って書き換えてしまう。
            return Err(WriteRefusalReason::Late);
        }
        if pass.stroke.is_crowded(length) {
            pass.full = true;
            pass.close(place.elapsed);
            return Ok(());
        }
        let near = at.saturating_sub(pass.last.0) <= JOINED_MS;
        let beat = Beats::from_ticks(place.elapsed);
        if !pass.stroke.push(beat, value, near) {
            return Err(WriteRefusalReason::Late);
        }
        pass.last = (at, place.elapsed);
        pass.stroke.forget(length);
        Ok(())
    }

    /// 手が、時刻 `at` に、場所 `place` で触っているもの。
    fn pass_at(
        &mut self,
        hand: &Hand,
        touching: Touching<'_>,
        own: &Moved,
        at: u64,
        place: Place,
        clip: &Clip,
    ) -> Result<&mut Pass, WriteRefusalReason> {
        let key = (own.track, hand.target);
        let mine = |pass: &Pass| {
            pass.own() == key && pass.hand.as_deref() == touching.gesture && !pass.is_done()
        };
        let known = self.passes.iter().rposition(|pass| {
            // 黙って放したあとの動きは、別のもの。
            let here = (pass.launch, pass.clip) == (place.launch, place.clip);
            here && mine(pass) && at < pass.silent_at()
        });
        let now = self.record.now();
        let index = if let Some(index) = known {
            index
        } else if place.over {
            // 終わった起動で、新しく触り始めることはない。
            return Err(WriteRefusalReason::Late);
        } else {
            // 前に触っていたものには、もう何も届かない。
            for pass in self.passes.iter_mut().filter(|pass| mine(pass)) {
                pass.finish(&self.record, now);
            }
            // まだ書いていない、同じクリップの新しい線も、上限に数える。
            let mut new: Vec<Automated> = Vec::new();
            for pass in self.passes.iter().filter(|pass| pass.clip == clip.id) {
                let known =
                    clip.envelope(pass.target.into()).is_some() || new.contains(&pass.target);
                new.extend((!known).then_some(pass.target));
            }
            let has = clip.envelope(hand.target.into()).is_some() || new.contains(&hand.target);
            if !has && clip.envelopes.len() + new.len() >= MAX_ENVELOPES_PER_CLIP {
                return Err(WriteRefusalReason::TooManyEnvelopes);
            }
            self.passes.push(Pass {
                hand: touching.gesture.map(str::to_owned),
                track: own.track,
                target: hand.target,
                clip: clip.id,
                launch: place.launch,
                held: false,
                before: own.before,
                since: own.since,
                stroke: Stroke::new(hand.target.into()),
                last: (at, place.elapsed),
                news: now,
                end: None,
                stage: Stage::Going,
                full: false,
            });
            self.passes.len() - 1
        };
        let pass = self.passes.get_mut(index).ok_or(WriteRefusalReason::Gone)?;
        pass.news = now;
        Ok(pass)
    }
}

fn clip_of(project: &Project, track: TrackId, clip: ClipId) -> Option<&Clip> {
    let track = project.tracks.iter().find(|own| own.id == track)?;
    track.clips.iter().flatten().find(|own| own.id == clip)
}

fn length(clip: &Clip) -> Beats {
    Beats::from_f64(clip.length_beats).unwrap_or(Beats::ZERO)
}

/// `command` が変える線 (クリップと先)。
fn envelope_of(project: &Project, command: &Command) -> Option<(ClipId, Automated)> {
    let (track, scene, target) = line_of(command)?;
    // 曲の時間の線には、まだ書き込まない (#51)。
    let (track, scene) = (track.track()?, scene.clip()?);
    let clip = project.clip(track, scene).ok()?.1.id;
    // 書き込むのは先ごとの線だけなので、マクロの線とは重ならない。
    let target = target.straight().ok()?;
    Some((clip, project.envelope_target(track, target).ok()?))
}

/// `command` が線を変えるコマンドなら、その名指し。
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "線を名指しして変えるコマンドだけ。ほかのコマンドの変えるものは、線を見ていなくても分かる"
)]
fn line_of(command: &Command) -> Option<(HostRef, LineHomeRef, LineTargetRef)> {
    match *command {
        Command::EnvelopeSet {
            track,
            scene,
            target,
            ..
        }
        | Command::EnvelopeClear {
            track,
            scene,
            target,
        }
        | Command::EnvelopeSetPoint {
            track,
            scene,
            target,
            ..
        }
        | Command::EnvelopeMovePoint {
            track,
            scene,
            target,
            ..
        }
        | Command::EnvelopeRemovePoint {
            track,
            scene,
            target,
            ..
        } => Some((track, scene, target)),
        _ => None,
    }
}

/// 頼む側の言う時刻 (UNIX 時刻) を、アプリの時計で。覚えているより前と、はっきり先の時刻は、いつのことか分からない。
pub(crate) fn told(at: u64, heard: &Heard) -> Option<u64> {
    let ahead = at.saturating_sub(heard.unix_ms);
    let ago = heard.unix_ms.saturating_sub(at);
    (ahead <= heard::AHEAD_MS && ago <= REMEMBERED_MS).then(|| heard.at_ms.saturating_sub(ago))
}
