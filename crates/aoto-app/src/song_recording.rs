//! 演奏を曲に録る 1 回の、始まりから終わりまで ([`Request::SongRecordStart`](aoto_ipc::Request::SongRecordStart))。
//!
//! - 何が鳴ったかは、エンジンの印だけから知る ([`crate::performance`])。印は、アプリが短い間隔で読む ([`App::tend_performance`])。
//! - 終わったら、Undo 1 段の編集で曲に並べる。曲を止めた・位置を動かした・デバイスがいなくなったときも、そこまでを並べて、理由を結果に出す。
//! - 演奏には、音の録音のテイクのような置き場がない。だから、録り始めてから並べるまでは、**保存していない変更がある**ことにする:
//!   別の文書にすると、ほかの変更と一緒に捨てる (画面は、先に尋ねる)。終える依頼は、捨てると言わなければ断り、録音は続く。
//!   尋ねずに終わるとき ([`App::leave`]) は、並べてから終わる。
//! - つまみの動きは、曲の時間の線にして、同じ 1 段に入れる ([`crate::knobs`])。
//! - 曲の上限には、録りながら気をつける: 入りきらなくなる印の手前で終える。

use aoto_core::{
    Command, CommandClass, CommandError, Laying, Performed, Position, Revision, TakeEnd,
};
use aoto_engine::marks::{Marked, PlayedMark};
use aoto_ipc::{
    song_beats, DocumentId, Expected, PerformanceChange, PerformedTrack, Request, SongRecorded,
    SongRecording, View,
};

use crate::knobs::{Knobs, Lines, Now, Turn};
use crate::performance::Performance;
use crate::writing::{moves_of, Touching};
use crate::{App, Entry, Error};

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
        changed: false,
        revision,
        problem: None,
    }
}

impl App {
    /// 演奏を曲に録り始める。止まっていれば、動き出したフレームから。
    pub(crate) fn start_performance(&mut self) -> Result<(), Error> {
        if let Some(live) = self.recordings.live() {
            let take = live.take.clone();
            return Err(Error::AlreadyRecording { take });
        }
        if self.performing.is_live() {
            return Err(Error::AlreadyRecordingTheSong);
        }
        self.sound.start_performance(&self.document)?;
        self.performing.live = Some((self.document.id(), Performance::default()));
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
            knobs.hear(heard, own, session.project().tempo);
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
            let hands = self.document.session().hands().iter();
            let hands = hands.filter(|own| edits && own.moved).copied();
            self.performing.knobs.touched_early(hands, since);
            return;
        }
        let marks = self.sound.performed();
        let _ = self.hear_performance(&marks);
        let heard = self.sound.playhead(&self.document);
        if let Some(heard) = heard.filter(|own| edits && own.rolling) {
            let session = self.document.session();
            let mut turns = Vec::new();
            for hand in session.hands() {
                let stored = session.project().stored(hand.track, hand.target);
                let moves = moves_of(touching, hand, stored, heard.unix_ms);
                turns.extend(moves.map(|moves| Turn { hand: *hand, moves }));
            }
            let hands: Vec<_> = turns.iter().map(|own| own.hand).collect();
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
                knobs.hear(&heard, own, session.project().tempo);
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
    pub fn tend_performance(&mut self) -> Option<(View, Request)> {
        if !self.performing.is_live() {
            return None;
        }
        let marks = self.sound.performed();
        let end = self.hear_performance(&marks);
        self.follow_knobs();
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
        Some((self.view(), told))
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
        let mut lines = self.knob_lines(&knobs, &own, &performed);
        if !performed.is_empty() || !lines.lines.is_empty() {
            match self.lay(&performed, &mut lines) {
                Ok((laying, changed)) => {
                    result.placed = laying.placed;
                    result.from_copies = laying.from_copies;
                    result.left_out = laying.left_out;
                    result.knobs = lines.lines.len();
                    result.changed = changed;
                }
                Err(error) => result.problem = Some(error.to_string()),
            }
        }
        result.knobs_left_out = lines.left_out;
        result.revision = self.document.session().revision();
        self.performing.last = Some(result);
    }

    /// 録っているあいだのつまみの動きを、曲の線にする。
    fn knob_lines(&self, knobs: &Knobs, own: &Performance, performed: &[Performed]) -> Lines {
        let session = self.document.session();
        let now = Now {
            project: session.project(),
            overrides: session.runtime().overrides(),
            performance: own,
        };
        // クリップが自分の線を持つところは、並べたあとの曲で見る。並べられないなら、線も並ばない。
        let mut trial = (knobs.count() > 0).then(|| session.clone());
        let laid = trial.as_mut().map(|own| {
            let _ = own.perform(performed, &[]);
            own.project()
        });
        knobs.lines(now, laid.unwrap_or(session.project()))
    }

    /// 曲に並べる。返すのは、その結果と、曲が変わったか (曲が空のトラックを止めただけなら、変わらない)。つまみの線は、文書に入らなければ、
    /// 入るまで、うしろからやめる。
    fn lay(&mut self, performed: &[Performed], lines: &mut Lines) -> Result<(Laying, bool), Error> {
        let laying = self.document.session().project().would_lay(performed)?;
        loop {
            let entry = Entry::Perform {
                performed: performed.to_vec(),
                lines: lines.lines.clone(),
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
        self.sound.publish(&self.document);
        Ok((laying, true))
    }
}
