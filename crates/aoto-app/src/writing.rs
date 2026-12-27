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
//! 多くてもブロック 1 つぶんと 1 ms ずれる。つまみは、次に動くまで同じ値で鳴るので、動きは段として書く。[`JOINED_MS`] より近い動きのあいだ
//! だけは、線で書く: 線の途中の値は、鳴っていた段から、多くてもそのぶんだけ早い。
//!
//! スピーカーまでの遅れ (デバイスのバッファと、出力の遅れと、先読みするデバイス) は、直さない: 手は、それだけ遅れて聞こえた音に合わせて
//! 動くので、書いた線も、そのぶん遅い。画面が動きを知るまでの遅れも同じ。
//!
//! # いつ終わるか
//!
//! - 放した ([`HandGrip::Released`])。放すときの分からないもの ([`HandGrip::Loose`]) は、最後に動いてから [`LET_GO_MS`] で (掴んでいるものも、
//!   [`LET_GO_HELD_MS`] 何も届かなければ)。そのあとの動きは、別の `Pass`。
//! - 同じ値を、別の手 (別の合言葉) が触った。
//! - そのトラックで次の起動が始まった・止まった、フォローアクションで移った。前のクリップには、そこまでを書く。
//! - 曲が止まった。頭出し、停止、保存、つまみを動かすのではない編集 (Undo も) の、**すぐ前**。
//!
//! 終わらせた線は、依頼とは別の、自分の段と、自分の知らせになる。頼んだ側が前提にした revision は、書く前のものでも通る
//! ([`Document::overtake`])。ただし、書いた線そのものを変える依頼には、その線を見ていてもらう。触っている線を変える依頼は、触っている
//! ものを終わらせない: 放したときに、変わった線の上に書く。
//!
//! 触っているものは、保存していない作業に数える ([`App::dirty`])。別の文書に替えて、保存していない作業を捨てたら、一緒に捨てる。
//!
//! まだ動いている手があるあいだは、放したことになったほかの手を、まだ書かない: 書くと、画面の表示が替わる。書く長さは、放したことに
//! なったところまで。
//!
//! # 持つ量
//!
//! 1 刻みも違わない動きは、届いたときに捨て、点の上限に届いたら、そこで溜めるのをやめて、そう言う ([`Stroke`])。何時間触っていても、
//! 持つ量も、書くときの仕事も、つまみの数だけで決まる。

mod heard;

use aoto_core::{
    merged, Automated, Automation, Beats, Clip, ClipId, ClipRef, Command, CommandClass,
    CommandError, EnvelopeTarget, EnvelopeTargetRef, Hand, Host, ParamValue, Position, Project,
    Ref, ResumeScope, Session, Stroke, TrackId, TrackRef, Written, MAX_ENVELOPES_PER_CLIP,
};
use aoto_ipc::{
    DocumentId, Expected, HandGrip, HandMove, Heard, PlayheadChange, Request, RequestClass, View,
    WriteRefusal, WriteRefusalReason, Writing, WritingHand,
};

use crate::document::Overtaken;
use crate::{App, Entry, Error};
use heard::{Ended, Nowhere, Place, Record};

pub use heard::REMEMBERED_MS;

/// 放すときの分からない手が、これだけ動かなければ、放したことになる。
pub const LET_GO_MS: u64 = 800;
/// 掴んでいる手も、これだけ何も届かなければ、放したことになる。放したと言うはずの相手が、いなくなっている (窓の読み直し、途中で
/// 終わった台本)。
pub const LET_GO_HELD_MS: u64 = 60_000;
/// これより近い動きのあいだは、線で書く。画面 (1 秒に 60 回) も MIDI も、続けて動いているあいだは、これより細かく届く。
pub const JOINED_MS: u64 = 20;
/// 書かなかった理由を覚えておく数。
const REFUSALS: usize = 16;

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
    /// 終わりの長さ。決まるまでは、まだ触っている。
    end: Option<u64>,
    /// 点の上限に届いて、溜めるのをやめた。
    full: bool,
}

impl Pass {
    const fn own(&self) -> (TrackId, Automated) {
        (self.track, self.target)
    }

    const fn patience(&self) -> u64 {
        if self.held {
            LET_GO_HELD_MS
        } else {
            LET_GO_MS
        }
    }

    /// `end` で終わる。もう終わりが決まっているなら、そのまま。動いてすぐ放しても、動きは 1 つの動き。
    fn close(&mut self, end: u64) {
        let least = self.last.1.saturating_add(1);
        self.end.get_or_insert(end.max(least));
    }

    /// 時刻 `at` に放す (放したことになる)。
    fn let_go(&mut self, record: &Record, at: u64) {
        let at = at.max(self.last.0.saturating_add(1));
        let end = record.reached(self.track, self.launch, self.clip, at);
        self.close(end.unwrap_or(self.last.1));
    }

    /// 時刻 `now` までに、黙って放していたら、そこで終わる。
    fn fall_silent(&mut self, record: &Record, now: u64) {
        let until = self.last.0.saturating_add(self.patience());
        if now >= until {
            self.let_go(record, until);
        }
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

    /// 起動の終わったものは、そこまで。
    fn cut(&mut self, ended: &[Ended]) {
        for own in ended {
            let here = |pass: &&mut Pass| {
                (pass.track, pass.launch, pass.clip) == (own.track, own.launch, own.clip)
            };
            self.passes
                .iter_mut()
                .filter(here)
                .for_each(|pass| pass.close(own.end));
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
        | Command::ClipLaunch { .. }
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
        let open = self.writer.passes.iter().filter(|pass| pass.end.is_none());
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

    /// つまみの動きを書くことになっているなら、いまの時刻 (UNIX 時刻のミリ秒)。
    pub(crate) fn writing_clock(&self) -> Option<u64> {
        let armed = self.document.session().runtime().is_writing();
        let heard = armed.then(|| self.sound.playhead(&self.document));
        heard.flatten().map(|heard| heard.unix_ms)
    }

    /// 見回りで分かった、書かなかった理由。まだ知らせていなければ、いまの表示を返す。
    pub fn writing_refused(&mut self) -> Option<PlayheadChange> {
        std::mem::take(&mut self.writer.news).then(|| self.playhead())
    }

    /// 触っているものを、時刻に合わせて進める: 放したことになったもの、起動や曲が終わったものを書く。アプリ本体が、時間を決めて呼ぶ。
    /// 返すのは、前に呼んでから書いたものすべてと (依頼の前に書いたものも)、いまの表示。画面の外から来た依頼と同じように知らせる。
    /// 書くことになっていなければ、何もしない。
    pub fn tend_writing(&mut self) -> Vec<(View, Request)> {
        if self.is_armed() || !self.writer.passes.is_empty() {
            self.listen();
        }
        let written = std::mem::take(&mut self.writer.written);
        if written.is_empty() {
            return Vec::new();
        }
        let view = self.view();
        let told = written.into_iter().map(|own| (view.clone(), own));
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
        self.listen()
    }

    /// いま何が鳴っているかを記録に書き足し、もう終わっているものを書く。
    fn listen(&mut self) -> Option<Heard> {
        let heard = self.sound.playhead(&self.document);
        let writer = &mut self.writer;
        let ended = writer.record.hear(heard.as_ref(), self.document.session());
        writer.cut(&ended);
        if let Some(heard) = &heard {
            for pass in &mut writer.passes {
                pass.fall_silent(&writer.record, heard.at_ms);
            }
        }
        // 起動の終わったものは、すぐに。黙っただけのものは、だれも触っていなくなってから。
        if !ended.is_empty() || writer.passes.iter().all(|pass| pass.end.is_some()) {
            self.write_closed();
        }
        heard
    }

    /// 終わっているものを書く。だれの依頼でもない。
    fn write_closed(&mut self) {
        if self.writer.passes.iter().any(|pass| pass.end.is_some()) {
            let entries = self.draw_closed();
            self.noted(&entries);
        }
    }

    /// 書いた線を、記録と音に渡す。
    fn noted(&mut self, entries: &[Entry]) {
        if !entries.is_empty() {
            self.journal(entries);
            self.sequence = self.sequence.saturating_add(1);
            self.sound.publish(&self.document);
        }
    }

    /// 触っているもののうち、コマンド `commands` が終わらせるものを、先に書く。同じ値を、別の手が触るのも、前の手の終わり。
    pub(crate) fn hold_for(&mut self, commands: &[Command], gesture: Option<&str>) -> Held {
        let ends_all = !commands.iter().all(goes_with_writing);
        let touched: Vec<_> = self.document.session().touched_by(commands).collect();
        self.hold(|pass| {
            ends_all || pass.hand.as_deref() != gesture && touched.contains(&pass.own())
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
        self.writer.cut(&ended);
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
        for pass in writer.passes.iter_mut().filter(|pass| ends(pass)) {
            // 音の流れがなくなっていたら、もう `cut` が終わらせている。
            pass.let_go(&writer.record, heard.as_ref().map_or(0, |own| own.at_ms));
        }
        before.entries = self.draw_closed();
        Held(Some(before))
    }

    /// 先に書いてから実行した依頼が通った。返すのは、記録に書き留めるもの: 依頼が編集なら、その前に。
    pub(crate) fn keep(&mut self, held: Held) -> Vec<Entry> {
        let entries = held.0.map_or_default(|before| before.entries);
        if !entries.is_empty() {
            self.sequence = self.sequence.saturating_add(1);
            self.sound.publish(&self.document);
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
        self.document.dirty() || !self.writer.passes.is_empty()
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

    /// 動きの、指すつまみと値が、通るものか。
    pub(crate) fn check_moves(
        &self,
        commands: &[Command],
        moves: &[HandMove],
    ) -> Result<(), CommandError> {
        for own in moves {
            let command = own
                .command
                .checked_sub(1)
                .and_then(|index| commands.get(index));
            let command = command.ok_or_else(|| {
                let count = commands.len();
                CommandError::InvalidValue(format!(
                    "a move names command {}, but there are {count}",
                    own.command
                ))
            })?;
            self.document.session().check_hand(command, own.value)?;
        }
        Ok(())
    }

    /// 触っているものを、すべて書く。
    pub(crate) fn end_writing(&mut self) {
        let held = self.hold_all();
        let entries = self.keep(held);
        self.journal(&entries);
    }

    /// 終わっているものを、触り始めた順に書く。返すのは、記録に書き留めるもの。
    fn draw_closed(&mut self) -> Vec<Entry> {
        let passes = std::mem::take(&mut self.writer.passes);
        let (closed, open): (Vec<Pass>, _) = passes.into_iter().partition(|own| own.end.is_some());
        self.writer.passes = open;
        let before = self.document.session().revision();
        let mut entries = Vec::new();
        let mut lines = Vec::new();
        for pass in closed {
            let own = pass.own();
            let line = (pass.clip, pass.target);
            match self.draw(pass) {
                Ok(drawn) => {
                    entries.push(drawn);
                    lines.push(line);
                }
                Err(reason) => self.writer.refuse((reason, Some(own))),
            }
        }
        if !entries.is_empty() {
            self.document.overtake(before, lines);
        }
        entries
    }

    fn draw(&mut self, pass: Pass) -> Result<Entry, WriteRefusalReason> {
        let own = pass.own();
        let project = self.document.session().project();
        let clip = clip_of(project, pass.track, pass.clip).ok_or(WriteRefusalReason::Gone)?;
        let end = Beats::from_ticks(pass.end.unwrap_or(pass.last.1));
        let old = clip.envelope(pass.target);
        let room = old.is_some() || clip.envelopes.len() < MAX_ENVELOPES_PER_CLIP;
        let (points, full) = match merged(old, pass.before, length(clip), &pass.stroke, end) {
            _ if !room => return Err(WriteRefusalReason::TooManyEnvelopes),
            Written::Whole(points) => (points, pass.full),
            Written::Until(_, points) => (points, true),
            Written::Full => return Err(WriteRefusalReason::TooManyPoints),
            Written::Untouched => return Err(WriteRefusalReason::Late),
        };
        let command = Command::EnvelopeSet {
            track: Ref::Id { id: pass.track },
            scene: ClipRef::Clip { clip: pass.clip },
            target: named(pass.target),
            points,
        };
        let launches = self.sound.launches(&self.document);
        let done = self.document.draw(&command, pass.since, &launches);
        done.map_err(|_| WriteRefusalReason::Gone)?;
        // ここからは、書いた線が鳴る。
        let resume = Command::EnvelopeResume {
            scope: ResumeScope::Value {
                track: Ref::Id { id: pass.track },
                target: named(pass.target),
            },
        };
        // 先もトラックも、いま書いたところにある。
        drop(self.document.dispatch(&resume, None, &launches));
        if full {
            let reason = WriteRefusalReason::TooManyPoints;
            self.writer.refuse((reason, Some(own)));
        }
        self.writer.written.push(Request::Dispatch {
            command: command.clone(),
            expected: Expected::NOTHING,
            gesture: pass.hand,
        });
        Ok(Entry::Draw {
            command,
            since: pass.since,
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
            }
            self.write_closed();
        }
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
            let own = touching.moves.iter();
            let mut moves: Vec<(u64, ParamValue)> = own
                .filter(|own| own.command == hand.command + 1)
                .map(|own| (own.at, own.value))
                .collect();
            if moves.is_empty() && !touching.moves.is_empty() && !hand.moved {
                // 一緒に送られてきただけで、動いていない。
                continue;
            }
            if fresh {
                self.writer.refused.clear();
            }
            let own = (hand.track, hand.target);
            self.writer
                .refused
                .retain(|refusal| (refusal.track, refusal.target) != (Some(own.0), Some(own.1)));
            let project = self.document.session().project();
            let track = project.tracks.iter().find(|own| own.id == hand.track);
            let now = track.and_then(|own| own.stored(hand.target));
            // 詳しく言わなかった手は、いま動いた。言ったものも、終わりは、いまの値。
            if let Some(now) = now.filter(|now| moves.last().is_none_or(|own| own.1 != *now)) {
                moves.push((heard.map_or(0, |own| own.unix_ms), now));
            }
            let missed = match heard.filter(|heard| heard.rolling) {
                None => Some(WriteRefusalReason::Stopped),
                Some(_) if hand.target.automation() == Automation::Never => {
                    Some(WriteRefusalReason::NotAutomatable)
                }
                Some(heard) => self.gather(hand, &moves, touching, since, heard),
            };
            refusals.extend(missed.map(|reason| (reason, Some(own))));
            // 値の戻った手も、鳴っている線から、つまみを取っている。
            self.document.take_over(std::slice::from_ref(hand));
        }
        refusals
    }

    /// 手 1 つの動き `moves` (UNIX 時刻と値) を、鳴っていたところに足す。返すのは、足さなかった動きの、最後の理由。
    fn gather(
        &mut self,
        hand: &Hand,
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

/// 動き 1 つ。
struct Moved {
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
        let place = self.record.place(hand.track, at);
        let place = place.map_err(|nowhere| match nowhere {
            Nowhere::Silent => WriteRefusalReason::NoClip,
            Nowhere::Over => WriteRefusalReason::Late,
        })?;
        let clip = clip_of(project, hand.track, place.clip).ok_or(WriteRefusalReason::Gone)?;
        let length = length(clip);
        let pass = self.pass_at(hand, touching, own, at, place, clip)?;
        pass.held = touching.grip == HandGrip::Held;
        if pass.full {
            // 理由は、書くときに言う。
            return Ok(());
        }
        if pass.stroke.is_crowded(length) {
            pass.full = true;
            pass.end = Some(place.elapsed.max(pass.last.1.saturating_add(1)));
            return Ok(());
        }
        let near = at.saturating_sub(pass.last.0) <= JOINED_MS;
        let beat = Beats::from_ticks(place.elapsed);
        if !pass.stroke.push(beat, value, near) {
            // 同じ手の、前の動きより前。時計が直された。
            return Err(WriteRefusalReason::Late);
        }
        pass.last = (at.max(pass.last.0), place.elapsed);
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
        let key = (hand.track, hand.target);
        let known = self.passes.iter().rposition(|pass| {
            let here = (pass.launch, pass.clip) == (place.launch, place.clip);
            here && pass.own() == key && pass.hand.as_deref() == touching.gesture
        });
        let open = known.filter(|index| {
            // 黙って放したあとの動きは、別のもの。点がいっぱいのものは、放すまで、そのまま。
            let record = &self.record;
            self.passes.get_mut(*index).is_some_and(|pass| {
                pass.fall_silent(record, at);
                pass.end.is_none() || pass.full
            })
        });
        let index = if let Some(index) = open {
            index
        } else {
            // まだ書いていない、同じクリップの新しい線も、上限に数える。
            let mut new: Vec<Automated> = Vec::new();
            for pass in self.passes.iter().filter(|pass| pass.clip == clip.id) {
                let known = clip.envelope(pass.target).is_some() || new.contains(&pass.target);
                new.extend((!known).then_some(pass.target));
            }
            let has = clip.envelope(hand.target).is_some() || new.contains(&hand.target);
            if !has && clip.envelopes.len() + new.len() >= MAX_ENVELOPES_PER_CLIP {
                return Err(WriteRefusalReason::TooManyEnvelopes);
            }
            self.passes.push(Pass {
                hand: touching.gesture.map(str::to_owned),
                track: hand.track,
                target: hand.target,
                clip: clip.id,
                launch: place.launch,
                held: false,
                before: own.before,
                since: own.since,
                stroke: Stroke::new(hand.target),
                last: (at, place.elapsed),
                end: None,
                full: false,
            });
            self.passes.len() - 1
        };
        self.passes.get_mut(index).ok_or(WriteRefusalReason::Gone)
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
    let clip = project.clip(track, scene).ok()?.1.id;
    Some((clip, project.envelope_target(track, target).ok()?))
}

/// `command` が線を変えるコマンドなら、その名指し。
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "線を名指しして変えるコマンドだけ。ほかのコマンドの変えるものは、線を見ていなくても分かる"
)]
fn line_of(command: &Command) -> Option<(TrackRef, ClipRef, EnvelopeTargetRef)> {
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
fn told(at: u64, heard: &Heard) -> Option<u64> {
    let ahead = at.saturating_sub(heard.unix_ms);
    let ago = heard.unix_ms.saturating_sub(at);
    (ahead <= heard::AHEAD_MS && ago <= REMEMBERED_MS).then(|| heard.at_ms.saturating_sub(ago))
}
