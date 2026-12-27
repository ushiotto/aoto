//! つまみの動きを、鳴っているクリップのエンベロープに書く。
//!
//! 書くことになっているあいだ ([`aoto_core::Command::EnvelopeArm`])、手が触った値 ([`aoto_core::Session::hands`]) を、触ってから放すまで
//! 1 つの [`Pass`] に溜め、放したときに、1 つの編集 (`envelope-set`) にする。点の並びを作るのは [`aoto_core::written`]。途中の
//! ものは、文書のどこにもない: 書かれるか、書かれないかのどちらかで、書きかけはない。
//!
//! # いつか
//!
//! 動かしたときは、頼む側が UNIX 時刻で言う ([`HandMove::at`])。列や錠で待たされても、ずれない。使うのは「届くまでに、どれだけ
//! 前か」だけで、あとはアプリの、進むだけの時計 ([`Heard::at_ms`]) で数える: 触っているあいだに UNIX 時刻が直されても、書いた
//! ところは動かない。届くまでの、わずかなあいだに直されたら、その動きだけが、多くても [`OLDEST_MS`] ずれる (順は変わらない)。
//!
//! クリップの中の長さは、触り始めに読んだ再生位置から、テンポで進める。1 度触っているあいだは、同じところから数えるので、動きの
//! 間隔は揺れない。再生位置は、音声スレッドが次に書くブロックの頭で、動かした値が鳴り始めるのも、次のブロックの頭。だから
//! 書いた線は、鳴ったものから、多くてもブロック 1 つぶんと 1 ms ずれる (音が途切れて [`ADRIFT_MS`] ずれたら、数え直す)。
//!
//! スピーカーまでの遅れ (デバイスのバッファと、出力の遅れと、先読みするデバイス) は、直さない: 手は、それだけ遅れて聞こえた音に合わせて
//! 動くので、書いた線も、そのぶん遅い。画面が動きを知るまでの遅れも同じ。
//!
//! # いつ終わるか
//!
//! - 放した ([`HandGrip::Released`])。放すときの分からないもの ([`HandGrip::Loose`]) は、[`LET_GO_MS`] 動かなければ (掴んでいるものも、
//!   [`LET_GO_HELD_MS`] 何も届かなければ)。
//! - 同じ値を、別の手 (別の合言葉) が触った。
//! - そのトラックで次の起動が始まった・止まった、フォローアクションで移った。前のクリップには、そこまでを書く。
//! - 曲が止まった。頭出し、停止、保存、つまみを動かすのではない編集 (Undo も) の、**すぐ前**。
//!
//! 依頼が終わらせるのは、**その依頼を、断らずに実行すると分かってから**: 前提を確かめ、編集は写しの上で試す。断られる依頼は、触っている
//! ものを、触っているままにする。終わらせた線は、依頼とは別の、自分の段と、自分の知らせになる。頼んだ側が前提にした revision は、
//! 書く前のものでも通る ([`Document::overtake`])。ただし、書いた線そのものを変える依頼には、その線を見ていてもらう。触っている線を
//! 変える依頼は、触っているものを終わらせない: 放したときに、変わった線の上に書く。
//!
//! 触っているものは、保存していない作業に数える ([`App::dirty`])。別の文書に替えて、保存していない作業を捨てたら、一緒に捨てる。
//!
//! まだ動いている手があるあいだは、放したことになったほかの手を、まだ書かない: 書くと revision が進み、動かしている途中の手の
//! 続きが、別の段になる。書く長さは、放したことになったところまで。

use aoto_core::{
    written, Automated, Automation, Beats, ClipId, ClipOrigin, ClipRef, Command, CommandClass,
    CommandError, EnvelopeTarget, Hand, Host, ParamValue, Project, Ref, ResumeScope, Session,
    Sounding, Stroke, TrackId, Written, MAX_ENVELOPES_PER_CLIP, TICKS_PER_BEAT,
};
use aoto_ipc::{
    DocumentId, Expected, HandGrip, HandMove, Heard, PlayheadChange, Request, RequestClass, View,
    WriteRefusal, WriteRefusalReason, Writing, WritingHand,
};

use std::path::Path;

use crate::{App, Entry, Error};

/// 放すときの分からない手が、これだけ動かなければ、放したことになる。
pub const LET_GO_MS: u64 = 800;
/// 掴んでいる手も、これだけ何も届かなければ、放したことになる。放したと言うはずの相手が、いなくなっている (窓の読み直し、途中で
/// 終わった台本)。
pub const LET_GO_HELD_MS: u64 = 60_000;
/// これより近い動きのあいだは、線で書く。画面も MIDI も、動いているあいだは、これよりずっと細かく届く。
pub const JOINED_MS: u64 = 100;
/// 動かしたときとして信じる、いちばん前。それより前のことは、時計が合っていない。
const OLDEST_MS: u64 = 2_000;
/// 数えた長さが、再生位置とこれだけ違ったら、数え直す (音が途切れた)。
const ADRIFT_MS: f64 = 150.0;

/// 触ってから放すまで。
#[derive(Debug, Clone)]
struct Pass {
    track: TrackId,
    target: Automated,
    clip: ClipId,
    launch: u64,
    origin: ClipOrigin,
    gesture: Option<String>,
    held: bool,
    /// 触る前の、つまみの値。
    before: ParamValue,
    /// 触り始めに読んだ時刻 (アプリの時計) と、そのときの、クリップの頭から進んだ長さ (tick)。
    anchor: (u64, u64),
    ticks_per_ms: f64,
    moves: Vec<(Beats, ParamValue)>,
    /// 最後に動いたとき。
    touched: u64,
    /// もう放したことになったなら、そこまでの長さ。
    ended: Option<u64>,
}

impl Pass {
    /// 時刻 `at` に、クリップの頭から進んでいた長さ。
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "f64 から u64 への変換は、範囲の外なら端になる。負にはならない"
    )]
    fn elapsed(&self, at: u64) -> u64 {
        let (from, elapsed) = self.anchor;
        let gone = |ms: u64| (ms as f64 * self.ticks_per_ms).round() as u64;
        if at >= from {
            elapsed.saturating_add(gone(at - from))
        } else {
            elapsed.saturating_sub(gone(from - at))
        }
    }

    /// 再生位置 `heard` と合わなくなっていたら、そこから数え直す。
    fn follow(&mut self, heard: &Heard) {
        let real = self.origin.elapsed(heard.position).ticks();
        let off = real.abs_diff(self.elapsed(heard.at_ms));
        if off as f64 > ADRIFT_MS * self.ticks_per_ms {
            self.anchor = (heard.at_ms, real);
        }
    }

    fn push(&mut self, at: u64, value: ParamValue) {
        // 依頼どうしが前後しても、動きの順は、届いた順。
        let last = self.moves.last().map_or(0, |own| own.0.ticks());
        let elapsed = self.elapsed(at).max(last);
        self.moves.push((Beats::from_ticks(elapsed), value));
        self.touched = self.touched.max(at);
    }

    /// 1 周より前の動きは、もう書かれない。溜まったら捨てる。
    fn forget(&mut self, length: Beats) {
        const KEEP: usize = 8_192;
        if self.moves.len() < KEEP {
            return;
        }
        let newest = self.moves.last().map_or(0, |own| own.0.ticks());
        let oldest = newest.saturating_sub(length.ticks());
        let gone = self.moves.partition_point(|own| own.0.ticks() <= oldest);
        // 1 周前のところの値は、その手前の動きで決まる。
        self.moves.drain(..gone.saturating_sub(1));
    }
}

/// 書いているところ。
#[derive(Debug, Default)]
pub(crate) struct Writer {
    passes: Vec<Pass>,
    refused: Option<WriteRefusal>,
    /// `refused` は、どの文書でのことか。
    of: Option<DocumentId>,
    /// `refused` を、まだ画面に知らせていないか。
    news: bool,
    /// 書いたもの。まだ画面に知らせていない。
    written: Vec<Request>,
}

impl Writer {
    /// 別の文書になった。保存していない作業と一緒に、触っているものも捨てる。
    pub(crate) fn drop_passes(&mut self) {
        self.passes.clear();
    }

    fn refuse(&mut self, reason: WriteRefusalReason, own: Option<(TrackId, Automated)>) {
        self.news = true;
        self.refused = Some(WriteRefusal {
            reason,
            track: own.map(|own| own.0),
            target: own.map(|own| own.1),
        });
    }

    fn take_out(&mut self, ends: impl Fn(&Pass) -> bool) -> Vec<Pass> {
        let (ended, rest) = std::mem::take(&mut self.passes).into_iter().partition(ends);
        self.passes = rest;
        ended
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
fn named(target: Automated) -> aoto_core::EnvelopeTargetRef {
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
    /// 書くところの知らせ ([`aoto_ipc::Playhead::writing`])。
    pub(crate) fn writing(&self) -> Option<Box<Writing>> {
        let armed = self.document.session().runtime().is_writing();
        let hands = self.writer.passes.iter().map(|pass| WritingHand {
            track: pass.track,
            clip: pass.clip,
            target: pass.target,
        });
        let writing = Writing {
            armed,
            hands: hands.collect(),
            refused: self
                .writer
                .refused
                .filter(|_| self.writer.of == Some(self.document.id())),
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
    /// 触っているものがなければ、何もしない。
    pub fn tend_writing(&mut self) -> Vec<(View, Request)> {
        if !self.writer.passes.is_empty() {
            let heard = self.sound.playhead(&self.document);
            self.settle_passes(heard.as_ref());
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
        let armed = self.document.session().runtime().is_writing();
        if self.writer.passes.is_empty() && !armed || request.class() == RequestClass::Read {
            return None;
        }
        let document = Some(self.document.id());
        if self.writer.of != document {
            self.writer.refused = None;
            self.writer.of = document;
        }
        let heard = self.sound.playhead(&self.document);
        self.settle_passes(heard.as_ref());
        heard
    }

    /// コマンド `commands` が終わらせるものを書く。写しの上で `run` を試して、断られるなら、何もしない (本物も断られる)。
    pub(crate) fn before_commands<T, E>(
        &mut self,
        commands: &[Command],
        gesture: Option<&str>,
        run: impl FnOnce(&mut Session) -> Result<T, E>,
    ) {
        if self.writer.passes.is_empty() {
            return;
        }
        let ends_all = !commands.iter().all(goes_with_writing);
        // 同じ値を、別の手が触る。前の手の線は、前の手の段に足すので、編集より先に書く。
        let touched: Vec<_> = self.document.session().touched_by(commands).collect();
        let ends = |pass: &Pass| {
            ends_all
                || pass.gesture.as_deref() != gesture
                    && touched.contains(&(pass.track, pass.target))
        };
        if self.writer.passes.iter().any(ends) && run(&mut self.document.session().clone()).is_ok()
        {
            self.end_passes(ends);
        }
    }

    /// `path` への保存が終わらせるものを書く。ディスクを見なくても断ると分かるなら、何もしない。
    pub(crate) fn before_saving(&mut self, path: Option<&Path>) {
        let known = path.or(self.document.path());
        let refused = known.is_none_or(|known| {
            aoto_file::save::check_destination(known, self.recovery_area.as_deref()).is_err()
        });
        // 音声ファイルも持っていく保存は、ほかの仕事が進んでいるあいだは、始められない。
        let elsewhere = path.is_some_and(|path| self.document.path() != Some(path));
        let copies = elsewhere && !self.document.session().asset_contents().is_empty();
        let busy = copies && self.jobs.running.is_some();
        if !refused && !busy {
            self.end_writing();
        }
    }

    /// 保存していない変更があるか。触っていて、まだ書いていないものも数える。
    #[must_use]
    pub fn dirty(&self) -> bool {
        self.document.dirty() || !self.writer.passes.is_empty()
    }

    /// 書いた線を変えるのに、その線を見ていない依頼を断る。
    pub(crate) fn expect_edits(
        &self,
        expected: Expected,
        commands: &[Command],
    ) -> Result<(), Error> {
        self.document.expect(expected)?;
        let (Some(seen), Some(written)) = (expected.revision, self.document.written_since()) else {
            return Ok(());
        };
        let actual = self.document.session().revision();
        let project = self.document.session().project();
        let stale = |command: &Command| {
            let line = envelope_of(project, command);
            line.is_some_and(|line| written.contains(&line))
        };
        if seen != actual && commands.iter().any(stale) {
            let expected = seen;
            return Err(CommandError::StaleRevision { expected, actual }.into());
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
        self.end_passes(|_| true);
    }

    /// 起動か曲が終わったものと、放したことになったものを書く。
    fn settle_passes(&mut self, heard: Option<&Heard>) {
        let Some(heard) = heard else {
            return self.end_passes(|_| true);
        };
        let runtime = self.document.session().runtime_as_of(&heard.launches);
        let mut ended = Vec::new();
        for mut pass in std::mem::take(&mut self.writer.passes) {
            let now = pass.elapsed(heard.at_ms);
            let sounding = runtime.sounding_on(pass.track);
            let goes_on = |own: &Sounding| (own.launch, own.clip) == (pass.launch, pass.clip);
            match sounding {
                Some(own) if goes_on(&own) && heard.rolling => {
                    // 曲のループを折り返すと、クリップの頭も動く。
                    pass.origin = own.origin;
                    pass.follow(heard);
                    let patience = if pass.held { LET_GO_HELD_MS } else { LET_GO_MS };
                    let let_go = pass.touched.saturating_add(patience);
                    if pass.ended.is_none() && heard.at_ms >= let_go {
                        pass.ended = Some(now);
                    }
                    self.writer.passes.push(pass);
                }
                next => {
                    let end = next
                        .filter(|own| !goes_on(own))
                        .and_then(|own| between(pass.origin, own.origin))
                        .filter(|end| *end <= now);
                    let end = pass.ended.or(end).unwrap_or(now);
                    ended.push((pass, end));
                }
            }
        }
        if self.writer.passes.iter().all(|pass| pass.ended.is_some()) {
            let done = self.writer.take_out(|_| true);
            ended.extend(done.into_iter().map(|pass| {
                let end = pass.ended.unwrap_or(0);
                (pass, end)
            }));
        }
        self.write_passes(ended);
    }

    /// `ends` のものを、いままでで書く。
    fn end_passes(&mut self, ends: impl Fn(&Pass) -> bool) {
        let ended = self.writer.take_out(ends);
        if ended.is_empty() {
            return;
        }
        let heard = self.sound.playhead(&self.document);
        let ended = ended.into_iter().map(|pass| {
            // 音の流れがなくなっていたら、最後に動いたところまで。
            let now = heard.as_ref().map_or(pass.touched, |heard| heard.at_ms);
            let end = pass.ended.unwrap_or_else(|| pass.elapsed(now));
            (pass, end)
        });
        self.write_passes(ended.collect());
    }

    fn write_passes(&mut self, ended: Vec<(Pass, u64)>) {
        let before = self.document.session().revision();
        let lines: Vec<_> = ended
            .iter()
            .map(|(pass, _)| (pass.clip, pass.target))
            .collect();
        for (pass, end) in ended {
            self.write_one(pass, Beats::from_ticks(end));
        }
        if self.document.session().revision() != before {
            self.document.overtake(before, lines);
            self.sequence = self.sequence.saturating_add(1);
            self.sound.publish(&self.document);
        }
    }

    fn write_one(&mut self, mut pass: Pass, end: Beats) {
        let own = (pass.track, pass.target);
        // 次の起動が始まってからの動きは、このクリップのものではない。
        pass.moves.retain(|(at, _)| *at < end);
        let project = self.document.session().project();
        let track = project.tracks.iter().find(|own| own.id == pass.track);
        let mut clips = track.into_iter().flat_map(|own| own.clips.iter().flatten());
        let clip = clips.find(|own| own.id == pass.clip);
        let Some((clip, length)) =
            clip.and_then(|own| Some((own, Beats::from_f64(own.length_beats).ok()?)))
        else {
            return self.writer.refuse(WriteRefusalReason::Gone, Some(own));
        };
        let stroke = Stroke {
            target: pass.target,
            moves: &pass.moves,
            end,
            joined: Beats::from_ticks(
                pass.elapsed(pass.anchor.0 + JOINED_MS)
                    .saturating_sub(pass.anchor.1),
            ),
        };
        let (points, full) = match written(clip.envelope(pass.target), pass.before, length, stroke)
        {
            Written::Whole(points) => (points, false),
            Written::Until(_, points) => (points, true),
            Written::Nothing if pass.moves.is_empty() => return,
            Written::Nothing => {
                return self
                    .writer
                    .refuse(WriteRefusalReason::TooManyPoints, Some(own))
            }
        };
        let command = Command::EnvelopeSet {
            track: Ref::Id { id: pass.track },
            scene: ClipRef::Clip { clip: pass.clip },
            target: named(pass.target),
            points,
        };
        let launches = self.sound.launches(&self.document);
        let gesture = pass.gesture;
        let done = self
            .document
            .dispatch(&command, gesture.as_deref(), &launches);
        if done.is_err() {
            return self.writer.refuse(WriteRefusalReason::Gone, Some(own));
        }
        self.journal(&Entry::Dispatch {
            command: command.clone(),
            gesture: gesture.clone(),
        });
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
            self.writer
                .refuse(WriteRefusalReason::TooManyPoints, Some(own));
        }
        self.writer.written.push(Request::Dispatch {
            command,
            expected: Expected::NOTHING,
            gesture,
        });
    }

    /// いま通った編集で、手が触ったものを溜める。放したなら、書く。
    pub(crate) fn after_touching(&mut self, touching: Touching<'_>, heard: Option<&Heard>) {
        if !self.document.session().runtime().is_writing() {
            return;
        }
        // 再生のコマンドは、前の編集の手を残している。
        let edits = |own: &Command| own.class() == CommandClass::Edit && goes_with_writing(own);
        let turned = !touching.commands.is_empty() && touching.commands.iter().all(edits);
        let hands = if turned {
            self.document.session().hands().to_vec()
        } else {
            Vec::new()
        };
        if turned && touching.commands.iter().any(is_of_master) {
            self.writer.refuse(WriteRefusalReason::Master, None);
        }
        for hand in hands {
            if let Err(reason) = self.gather(hand, touching, heard) {
                self.writer.refuse(reason, Some((hand.track, hand.target)));
            }
        }
        if let (HandGrip::Released { at }, Some(heard)) = (touching.grip, heard) {
            let at = told(at, heard);
            let ended = self
                .writer
                .take_out(|pass| pass.gesture.as_deref() == touching.gesture);
            let ended = ended.into_iter().map(|pass| {
                let end = pass.elapsed(at.max(pass.touched));
                (pass, end)
            });
            self.write_passes(ended.collect());
        }
    }

    /// 手 1 つの動きを、触っているものに足す。触り始めなら、始める。
    fn gather(
        &mut self,
        hand: Hand,
        touching: Touching<'_>,
        heard: Option<&Heard>,
    ) -> Result<(), WriteRefusalReason> {
        let own = touching.moves.iter();
        let own: Vec<&HandMove> = own.filter(|own| own.command == hand.command + 1).collect();
        let project = self.document.session().project();
        let track = project.tracks.iter().find(|own| own.id == hand.track);
        let track = track.ok_or(WriteRefusalReason::Gone)?;
        let now = track.stored(hand.target).ok_or(WriteRefusalReason::Gone)?;
        if own.is_empty() && !touching.moves.is_empty() && now == hand.before {
            // 一緒に送られてきただけで、動いていない。
            return Ok(());
        }
        let heard = heard.filter(|heard| heard.rolling);
        let heard = heard.ok_or(WriteRefusalReason::Stopped)?;
        if hand.target.automation() == Automation::Never {
            return Err(WriteRefusalReason::NotAutomatable);
        }
        let session = self.document.session();
        let sounding = session.runtime().sounding_on(hand.track);
        let sounding = sounding.ok_or(WriteRefusalReason::NoClip)?;
        let mut clips = track.clips.iter().flatten();
        let clip = clips.find(|own| own.id == sounding.clip);
        let clip = clip.ok_or(WriteRefusalReason::NoClip)?;
        let length = Beats::from_f64(clip.length_beats).unwrap_or(Beats::ZERO);
        let at = self
            .writer
            .passes
            .iter()
            .position(|pass| (pass.track, pass.target) == (hand.track, hand.target));
        if at.is_none() {
            let full = clip.envelopes.len() >= MAX_ENVELOPES_PER_CLIP;
            if full && clip.envelope(hand.target).is_none() {
                return Err(WriteRefusalReason::TooManyEnvelopes);
            }
            self.writer.refused = None;
            self.writer.passes.push(Pass {
                track: hand.track,
                target: hand.target,
                clip: clip.id,
                launch: sounding.launch,
                origin: sounding.origin,
                gesture: touching.gesture.map(str::to_owned),
                held: false,
                before: hand.before,
                anchor: (heard.at_ms, sounding.origin.elapsed(heard.position).ticks()),
                ticks_per_ms: project.tempo / 60_000.0 * TICKS_PER_BEAT as f64,
                moves: Vec::new(),
                touched: 0,
                ended: None,
            });
        }
        let pass = match at {
            Some(at) => self.writer.passes.get_mut(at),
            None => self.writer.passes.last_mut(),
        };
        let pass = pass.ok_or(WriteRefusalReason::Gone)?;
        pass.held = touching.grip == HandGrip::Held;
        pass.ended = None;
        for one in &own {
            if let Ok(value) = pass.target.accept(one.value) {
                pass.push(told(one.at, heard), value);
            }
        }
        // 詳しく言わなかった手は、いま動いた。言ったものも、終わりは、いまの値。
        if own.is_empty() || pass.moves.last().is_none_or(|own| own.1 != now) {
            pass.push(heard.at_ms, now);
        }
        pass.forget(length);
        Ok(())
    }
}

/// 頭 `from` から頭 `to` までの長さ。
fn between(from: ClipOrigin, to: ClipOrigin) -> Option<u64> {
    u64::try_from(to.ticks().checked_sub(from.ticks())?).ok()
}

/// `command` が変える線 (クリップと先)。
fn envelope_of(project: &Project, command: &Command) -> Option<(ClipId, Automated)> {
    let (Command::EnvelopeSet {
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
    }) = *command
    else {
        return None;
    };
    let clip = project.clip(track, scene).ok()?.1.id;
    Some((clip, project.envelope_target(track, target).ok()?))
}

/// 頼む側の言う時刻 (UNIX 時刻) を、アプリの時計で。これからのことも、ずっと前のことも、ない。
fn told(at: u64, heard: &Heard) -> u64 {
    let ago = heard.unix_ms.saturating_sub(at).min(OLDEST_MS);
    heard.at_ms.saturating_sub(ago)
}
