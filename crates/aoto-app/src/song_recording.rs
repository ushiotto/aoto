//! 演奏を曲に録る 1 回の、始まりから終わりまで ([`Request::SongRecordStart`](aoto_ipc::Request::SongRecordStart))。
//!
//! - 何が鳴ったかは、エンジンの印だけから知る ([`crate::performance`])。印は、アプリが短い間隔で読む ([`App::tend_performance`])。
//! - 終わったら、Undo 1 段の編集で曲に並べる。曲を止めた・位置を動かした・デバイスがいなくなったときも、そこまでを並べて、理由を結果に出す。
//! - 演奏には、音の録音のテイクのような置き場がない。だから、録り始めてから並べるまでは、**保存していない変更がある**ことにする:
//!   別の文書にすると、ほかの変更と一緒に捨てる (画面は、先に尋ねる)。終える依頼は、捨てると言わなければ断り、録音は続く。
//!   尋ねずに終わるとき ([`App::leave`]) は、並べてから終わる。
//! - つまみの動きは、曲の時間の線にして、同じ 1 段に入れる ([`crate::knobs`])。
//! - 途中でアプリが落ちても、およそ [`crate::DRAFT_EVERY`] 前までの演奏は取り戻せる: いま終えたら並ぶものを、復旧用の記録に、
//!   ときどき書く ([`App::draft`])。
//! - パンチを入れていれば、並べるのは範囲の中だけ。範囲は、頼まれたときのもの。曲がもう範囲に戻らなくなったら、そこで終えて並べる。
//! - 曲の上限には、録りながら気をつける: 入りきらなくなる印の手前で終える。

use std::collections::BTreeSet;
use std::time::Duration;

use aoto_core::{
    Beats, ClipId, Command, CommandClass, CommandError, Hand, Laying, Performed, Position,
    PunchWindow, Revision, SampleFrame, Session, TakeEnd,
};
use aoto_engine::marks::{Marked, PlayedMark};
use aoto_file::recovery::Ready;
use aoto_ipc::{
    song_beats, DocumentId, Expected, PerformanceChange, PerformedTrack, PunchedRange, Request,
    SongRecorded, SongRecording, View,
};

use crate::knobs::{Knobs, Lines, Now, Turn};
use crate::performance::Performance;
use crate::writing::grip::grips;
use crate::writing::{moves_of, Touching};
use crate::{App, Entry, Error, Withheld};

/// 曲に入りきるかを確かめるまでに、続けて聞く印の数。
const MARKS_AT_ONCE: usize = 64;

/// 録っている演奏と、最後の結果。
#[derive(Default)]
pub(crate) struct Performing {
    live: Option<(DocumentId, Performance)>,
    /// その演奏のつまみ。
    knobs: Knobs,
    /// いまのか、最後に録った演奏の番号 ([`SongRecording::turn`])。
    turn: u32,
    /// 録り始めたことを、画面に知らせたか。
    told: bool,
    /// この演奏で、画面に最後に送った中身と、その番号 ([`App::performance_change`])。
    shown: Vec<PerformedTrack>,
    number: u32,
    last: Option<SongRecorded>,
}

impl Performing {
    pub(crate) const fn is_live(&self) -> bool {
        self.live.is_some()
    }

    /// もう録り始めているか。始めていれば、終えて並べるまでは、保存していない変更がある。
    pub(crate) fn has_begun(&self) -> bool {
        let live = self.live.as_ref();
        live.is_some_and(|(_, own)| own.began().is_some())
    }

    pub(crate) fn shown(&self) -> Option<SongRecording> {
        let (_, own) = self.live.as_ref()?;
        Some(SongRecording {
            turn: self.turn,
            began: song_beats(own.began()),
            clips: own.clips(),
            knobs: self.knobs.count(),
            punch: own.window().map(|own| PunchedRange {
                start: own.start().to_f64(),
                end: own.end().to_f64(),
            }),
        })
    }

    /// 頼まれた演奏 `turn` を、いま録っているか。書いていなければ、どれでもよい。
    pub(crate) fn check(&self, turn: Option<u32>) -> Result<(), Error> {
        let now = self.turn;
        match (turn, self.is_live()) {
            (_, false) => Err(Error::NotRecording),
            (Some(turn), true) if turn != now => Err(Error::OtherPerformance { turn, now }),
            _ => Ok(()),
        }
    }

    pub(crate) const fn last(&self) -> Option<&SongRecorded> {
        self.last.as_ref()
    }
}

/// まだ何も並べていない、`own` の結果。`why` は、終わりの印がないときの理由。
fn result(
    turn: u32,
    (document, revision): (DocumentId, Revision),
    own: &Performance,
    why: TakeEnd,
) -> SongRecorded {
    let (to, end) = own.ended().map_or((None, why), |(at, why)| (Some(at), why));
    SongRecorded {
        turn,
        document,
        end,
        from: song_beats(own.began()),
        to: song_beats(to.filter(|_| own.began().is_some())),
        placed: 0,
        from_copies: 0,
        left_out: 0,
        knobs: 0,
        knobs_left_out: Vec::new(),
        macros: Vec::new(),
        changed: false,
        revision,
        problem: None,
        why: None,
    }
}

/// いま終えたら曲に並ぶものを作る材料。いまの文書の写しなので、アプリの錠なしで作れる ([`Drafting::build`])。
#[derive(Debug)]
pub struct Drafting {
    whose: (DocumentId, u32),
    session: Session,
    own: Performance,
    knobs: Knobs,
    at: Beats,
}

/// 作り終えた下書き。
#[derive(Debug)]
pub struct Drafted {
    whose: (DocumentId, u32),
    ready: Option<Ready>,
    empty: bool,
    /// 写しを付けずに、ID で指したクリップ。
    clips: Vec<ClipId>,
}

impl Drafting {
    #[must_use]
    pub fn build(self) -> Drafted {
        let Self {
            whose,
            session,
            mut own,
            knobs,
            at,
        } = self;
        own.hear(&PlayedMark {
            frame: SampleFrame::ZERO,
            beat: at,
            what: Marked::Ended(TakeEnd::Asked),
        });
        let performed = own.performed(session.project());
        let lines = knob_lines(&session, &knobs, &own, &performed).drawn;
        let all = performed.iter().flat_map(|own| &own.stretches);
        let clips = all.filter_map(|own| own.clip.as_ref());
        let clips = clips.filter(|own| own.kept.is_none()).map(|own| own.id);
        let clips = clips.collect();
        let empty = performed.is_empty() && lines.is_empty();
        Drafted {
            whose,
            ready: Entry::Draft { performed, lines }.ready().ok(),
            empty,
            clips,
        }
    }
}

/// 録っているあいだのつまみの動きを、曲の線にする。
fn knob_lines(
    session: &Session,
    knobs: &Knobs,
    own: &Performance,
    performed: &[Performed],
) -> Lines {
    let now = Now {
        project: session.project(),
        overrides: session.runtime().overrides(),
        performance: own,
    };
    // クリップが自分の線を持つところは、並べたあとの曲で見る。並べられないなら、線も並ばない。
    let mut trial = (knobs.count() > 0).then(|| session.without_history());
    let laid = trial.as_mut().map(|own| {
        let _ = own.perform(performed, &[]);
        own.project()
    });
    knobs.lines(now, laid.unwrap_or(session.project()))
}

impl App {
    /// 録っている演奏の下書きを、いま書くなら、その材料。何も変えない。`now` は、呼び手の時計。
    ///
    /// アプリ本体が、短い間隔で呼ぶ。返ったものは、錠を放してから作り ([`Drafting::build`])、[`App::keep_draft`] に渡す。
    #[must_use]
    pub fn draft(&self, now: Duration) -> Option<Drafting> {
        let recovery = self.recovery.as_ref().ok()?;
        let Performing {
            live, knobs, turn, ..
        } = &self.performing;
        let (document, own) = live.as_ref()?;
        let here = *document == self.document.id() && own.ended().is_none();
        if !here || own.began().is_none() || !recovery.takes_draft(now) {
            return None;
        }
        let nothing = own.is_the_song_alone() && knobs.count() == 0;
        if nothing && !recovery.has_draft() {
            return None;
        }
        Some(Drafting {
            whose: (*document, *turn),
            at: knobs.position(own)?,
            session: self.document.session().without_history(),
            own: own.clone(),
            knobs: knobs.clone(),
        })
    }

    /// 作り終えた下書きを、復旧用の記録に書く。その演奏がもう終わっているか、指しているクリップが消えていたら、書かない
    /// (まだ録っていれば、次のものは写しを持つ)。
    pub fn keep_draft(&mut self, drafted: Drafted, now: Duration) {
        let Drafted {
            whose,
            ready,
            empty,
            clips,
        } = drafted;
        let live = self.performing.live.as_ref();
        let live = live.map(|(document, _)| (*document, self.performing.turn));
        let session = self.document.session();
        let tracks = session.project().tracks.iter();
        let there: BTreeSet<ClipId> = tracks
            .flat_map(|own| own.clips.iter().flatten())
            .map(|own| own.id)
            .collect();
        if live != Some(whose) || clips.iter().any(|own| !there.contains(own)) {
            return;
        }
        if let (Ok(recovery), Some(ready)) = (&mut self.recovery, ready) {
            if !empty || recovery.has_draft() {
                let origin = self.document.origin();
                recovery.draft((whose.0, now), &origin, session, ready);
            }
        }
    }

    /// 演奏が、何も並べずに終わった。
    fn drop_draft(&mut self) {
        if let Ok(recovery) = &mut self.recovery {
            let own = &self.document;
            recovery.drop_draft(own.id(), &own.origin(), own.session(), own.dirty());
        }
    }

    /// 演奏を曲に録り始める。止まっていれば、動き出したフレームから。
    pub(crate) fn start_performance(&mut self) -> Result<(), Error> {
        if let Some(live) = self.recordings.live() {
            let take = live.take.clone();
            return Err(Error::AlreadyRecording { take });
        }
        if let Some(take) = self.notes.take() {
            let take = take.to_owned();
            return Err(Error::AlreadyRecording { take });
        }
        if self.performing.is_live() {
            return Err(Error::AlreadyRecordingTheSong);
        }
        let transport = self.document.session().project().transport;
        let window = PunchWindow::of(&transport).map(PunchWindow::range);
        let own = Performance::within(window);
        let heard = self.sound.playhead(&self.document);
        // 止まっている曲は、動き出す前に、まだ位置を動かせる。
        let looped = transport.loop_range.active();
        if heard.is_some_and(|heard| heard.rolling && own.is_past(heard.position, looped)) {
            return Err(Error::PunchIsOver);
        }
        self.sound.start_performance(&self.document)?;
        self.performing.live = Some((self.document.id(), own));
        self.performing.knobs = Knobs::default();
        self.performing.told = false;
        self.performing.shown = Vec::new();
        self.performing.number = 0;
        self.performing.turn = self.performing.turn.saturating_add(1);
        Ok(())
    }

    /// 終えて、曲に並べる。
    pub(crate) fn stop_performance(&mut self, why: TakeEnd) -> Result<(), Error> {
        if !self.performing.is_live() {
            return Err(Error::NotRecording);
        }
        let left = self.sound.end_performance(why);
        self.hear_performance(&left);
        // 終わりの印がなくても (流れが 1 度も書いていない)、終える。
        self.settle_performance(why);
        Ok(())
    }

    /// 捨てる。曲は変わらない。
    pub(crate) fn cancel_performance(&mut self) -> Result<(), Error> {
        if self.performing.live.take().is_none() {
            return Err(Error::NotRecording);
        }
        let _ = self.sound.end_performance(TakeEnd::Asked);
        self.drop_draft();
        Ok(())
    }

    /// 依頼を実行する前に、もう鳴ったものを聞く: この依頼がクリップを消しても、写しが残る。
    pub(crate) fn listen_to_performance(&mut self) {
        if self.performing.is_live() {
            let marks = self.sound.performed();
            let _ = self.hear_performance(&marks);
            self.follow_knobs();
        }
    }

    /// 印を聞いたすぐあとで、つまみのほうも、いままでに進める。
    fn follow_knobs(&mut self) {
        let heard = self.sound.playhead(&self.document);
        let session = self.document.session();
        let Performing { live, knobs, .. } = &mut self.performing;
        let Some((_, own)) = live.as_mut().filter(|(_, own)| own.began().is_some()) else {
            return;
        };
        if let Some(heard) = &heard {
            knobs.hear(heard, own, session.project());
        }
        let report = heard.map(|heard| heard.launches);
        let overrides = session
            .runtime()
            .overrides_as_of(&report.unwrap_or_default());
        knobs.follow(Now {
            project: session.project(),
            overrides: &overrides,
            performance: own,
        });
        own.forget(knobs.oldest());
    }

    /// 依頼が通ったあと。録っていれば、手が触ったものを溜める。`since` は、依頼の前の、履歴の位置。
    pub(crate) fn turn_knobs(&mut self, touching: Touching<'_>, since: Position) {
        if !self.performing.is_live() {
            return;
        }
        // Undo / Redo と再生のコマンドは、前の編集の手を残している。
        let is_turn = |own: &Command| {
            own.class() == CommandClass::Edit && !matches!(own, Command::Undo | Command::Redo)
        };
        let edits = !touching.commands.is_empty() && touching.commands.iter().all(is_turn);
        if !self.performing.has_begun() {
            let session = self.document.session();
            let hands = grips(session.project(), session.hands()).into_iter();
            let hands = hands.filter(|own| edits && own.moved);
            self.performing.knobs.touched_early(hands, since);
            return;
        }
        let marks = self.sound.performed();
        let _ = self.hear_performance(&marks);
        let heard = self.sound.playhead(&self.document);
        if let Some(heard) = heard.filter(|own| edits && own.rolling) {
            let session = self.document.session();
            let mut turns = Vec::new();
            for hand in grips(session.project(), session.hands()) {
                let stored = session.project().line_value(hand.host, hand.target);
                let moves = moves_of(touching, &hand, stored, heard.unix_ms);
                turns.extend(moves.map(|moves| Turn { hand, moves }));
            }
            let taken = |own: &&Hand| turns.iter().any(|turn| turn.hand.is_of(own));
            let hands: Vec<Hand> = session.hands().iter().filter(taken).copied().collect();
            // 値の戻った手も、鳴っている線から、つまみを取っている。
            self.document.take_over(&hands);
            let session = self.document.session();
            let overrides = session.runtime().overrides_as_of(&heard.launches);
            let armed = session.runtime().is_writing();
            let Performing { live, knobs, .. } = &mut self.performing;
            if let Some((_, own)) = live {
                let now = Now {
                    project: session.project(),
                    overrides: &overrides,
                    performance: own,
                };
                knobs.hear(&heard, own, session.project());
                knobs.turned(turns, (since, armed), &heard, now);
            }
        }
        self.follow_knobs();
    }

    /// 依頼のあとで。録っていた文書が替わったか、終えることになったら、捨てる (捨てると、依頼が言っている)。返すのは、捨てたか。
    pub(crate) fn drop_lost_performance(&mut self) -> bool {
        let here = self.document.id();
        let end = match &self.performing.live {
            Some((document, _)) if *document != here => TakeEnd::DocumentReplaced,
            Some(_) if self.quitting => TakeEnd::Quit,
            _ => return false,
        };
        let _ = self.sound.end_performance(end);
        if let Ok(recovery) = &mut self.recovery {
            recovery.lose_draft();
        }
        if let Some((document, own)) = self.performing.live.take() {
            let revision = self.document.session().revision();
            self.performing.last = Some(result(
                self.performing.turn,
                (document, revision),
                &own,
                end,
            ));
        }
        true
    }

    /// 届いた印を読む。アプリ本体が、短い間隔で呼ぶ。返すのは、録り始めた・終わって曲に並べたときの、画面に知らせるもの。待たない。
    pub fn tend_performance(&mut self) -> Option<(Withheld<View>, Request)> {
        if !self.performing.is_live() {
            return None;
        }
        let marks = self.sound.performed();
        let end = self.hear_performance(&marks);
        self.follow_knobs();
        let end = end.or_else(|| self.punch_out());
        let expected = Expected::NOTHING;
        let told = if let Some(end) = end {
            self.settle_performance(end);
            Request::SongRecordStop {
                turn: Some(self.performing.turn),
                expected,
            }
        } else if self.performing.has_begun() && !self.performing.told {
            self.performing.told = true;
            Request::SongRecordStart { expected }
        } else {
            return None;
        };
        self.sequence = self.sequence.saturating_add(1);
        Some((self.news(self.bare_view()), told))
    }

    /// パンチの範囲が終わって、曲がもう戻ってこないなら、範囲の終わりで終える。返すのは、終えた理由。
    fn punch_out(&mut self) -> Option<TakeEnd> {
        let transport = self.document.session().project().transport;
        let Performing { live, knobs, .. } = &mut self.performing;
        let (_, own) = live.as_mut()?;
        let position = knobs.position(own)?;
        if !own.is_past(position, transport.loop_range.active()) {
            return None;
        }
        // 範囲を過ぎてから始めていたら、始めたところで。
        let end = own.window()?.end();
        let end = own.began().filter(|began| end < *began).unwrap_or(end);
        own.hear(&PlayedMark {
            frame: SampleFrame::ZERO,
            beat: end,
            what: Marked::Ended(TakeEnd::PunchedOut),
        });
        Some(TakeEnd::PunchedOut)
    }

    /// 録っている演奏の、前に送ってから替わったところ。なければ `None`。`whole` なら (画面が開き直した、知らせを取りこぼした)、すべて。
    pub fn performance_change(&mut self, whole: bool) -> Option<PerformanceChange> {
        let Performing {
            live,
            turn,
            shown,
            number,
            ..
        } = &mut self.performing;
        let (document, own) = live.as_ref().filter(|(_, own)| own.began().is_some())?;
        let now = own.tracks();
        let whole = whole || *number == 0;
        let before = std::mem::replace(shown, now.clone());
        let tracks: Vec<PerformedTrack> = if whole {
            now
        } else {
            now.into_iter()
                .filter(|own| !before.contains(own))
                .collect()
        };
        if tracks.is_empty() && !whole {
            return None;
        }
        *number = number.saturating_add(1);
        Some(PerformanceChange {
            document: *document,
            turn: *turn,
            number: *number,
            whole,
            tracks,
        })
    }

    /// 印を聞く。返すのは、終わった理由。曲に入りきらなくなる印の手前で終える。
    fn hear_performance(&mut self, marks: &[PlayedMark]) -> Option<TakeEnd> {
        let project = self.document.session().project();
        let (_, own) = self.performing.live.as_mut()?;
        for some in marks.chunks(MARKS_AT_ONCE) {
            if own.ended().is_some() {
                break;
            }
            let before = own.clone();
            for mark in some {
                own.hear(mark);
            }
            own.keep_copies(project);
            if project.has_room_to_perform(&own.performed(project)) {
                continue;
            }
            // このなかのどこかで、入りきらなくなった。1 つずつ聞き直す。
            *own = before;
            for mark in some {
                let fitted = own.clone();
                own.hear(mark);
                own.keep_copies(project);
                if !project.has_room_to_perform(&own.performed(project)) {
                    *own = fitted;
                    own.hear(&PlayedMark {
                        what: Marked::Ended(TakeEnd::SongFull),
                        ..*mark
                    });
                    break;
                }
            }
        }
        own.ended().map(|(_, why)| why)
    }

    /// 終わった演奏を、曲に並べて、結果を覚える。
    fn settle_performance(&mut self, why: TakeEnd) {
        let Some((document, own)) = self.performing.live.take() else {
            return;
        };
        // 音声の側にも、終わったと伝える (曲がいっぱいのときは、まだ終わっていない)。
        let _ = self.sound.end_performance(why);
        let before = self.document.session().revision();
        let mut result = result(self.performing.turn, (document, before), &own, why);
        let performed = own.performed(self.document.session().project());
        let knobs = std::mem::take(&mut self.performing.knobs);
        let mut lines = knob_lines(self.document.session(), &knobs, &own, &performed);
        if !performed.is_empty() || !lines.drawn.is_empty() {
            match self.lay(&performed, &mut lines) {
                Ok((laying, changed)) => {
                    result.placed = laying.placed;
                    result.from_copies = laying.from_copies;
                    result.left_out = laying.left_out;
                    result.knobs = lines.drawn.len();
                    result.macros = std::mem::take(&mut lines.macros);
                    result.changed = changed;
                }
                Err(error) => {
                    result.problem = Some(error.to_string());
                    if let Error::Command(why) = error {
                        result.why = Some(Box::new(why));
                    }
                }
            }
        }
        // 並べたなら、もうない。
        self.drop_draft();
        result.knobs_left_out = lines.left_out;
        result.revision = self.document.session().revision();
        self.performing.last = Some(result);
    }

    /// 曲に並べる。返すのは、その結果と、曲が変わったか (曲が空のトラックを止めただけなら、変わらない)。つまみの線は、文書に入らなければ、
    /// 入るまで、うしろからやめる。
    fn lay(&mut self, performed: &[Performed], lines: &mut Lines) -> Result<(Laying, bool), Error> {
        let laying = self.document.session().project().would_lay(performed)?;
        loop {
            let entry = Entry::Perform {
                performed: performed.to_vec(),
                lines: lines.drawn.clone(),
            };
            match self.edit_with(entry) {
                Ok(()) => break,
                Err(Error::Command(CommandError::EmptyBatch)) => return Ok((laying, false)),
                Err(Error::Command(CommandError::TooManyParts { .. }))
                    if lines.drop_last(self.document.session().project()) => {}
                Err(error) => return Err(error),
            }
        }
        // 終わっても、つまみは、手が置いたまま。線が動かすのは、曲に戻してから。
        self.document.take_over(&lines.new);
        self.begin_passes_anew(&lines.targets);
        self.hold_assets();
        self.lend_samples();
        self.sound.publish(&mut self.document, &mut self.notes);
        Ok((laying, true))
    }
}
