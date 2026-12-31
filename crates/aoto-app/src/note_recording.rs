//! 手で弾いた音をノートに録る 1 回の、始まりから終わりまで (アームした音源のトラックへの `RecordStart`)。
//!
//! - 何を弾いたかは、エンジンの印だけから知る ([`aoto_engine::jot`])。ノートにするのは [`crate::noting`]、置くのは [`aoto_core::Noted`]。
//! - 終わったら、Undo 1 段の編集で置く。録っているあいだは、文書にも、Undo にも、revision にも触らない。重ねて弾いた音は、次の周から
//!   クリップから聞こえる ([`crate::overdub`])。
//! - 何も弾かなければ、何も置かず、保存していない変更にもならない。1 つでも弾いたら、置くまで、保存していない変更がある。
//! - 録っている先を消す編集 (トラック・シーン・クリップ) の前には、先に置く: 消したのを Undo で戻せば、弾いたノートも戻る。
//! - 途中でアプリが落ちても、およそ [`crate::DRAFT_EVERY`] 前までに弾いたものは取り戻せる。
//! - 演奏を曲に録るのとは、同時にできない。入力の録音とは、別の録音として、同時にできる。

use std::time::Duration;

use aoto_core::{
    Beats, ClipId, Command, CommandError, Noted, NotedAt, Project, QuantizeGrid, SceneId, TakeEnd,
    TrackId, MAX_CLIP_BEATS, MAX_NOTES_PER_CLIP, MAX_PARTS,
};
use aoto_engine::jot::{Jot, Jotted};
use aoto_ipc::{DocumentId, Expected, NoteRecorded, NoteRecording, Request, SlotRef, View};

use crate::noting::{From, Into, Noting, Written};
use crate::overdub::Overdub;
use crate::overdub_seen::Seen;
use crate::{App, Entry, Error, Withheld};

/// 録っている 1 回。
pub(crate) struct Live {
    /// 何度めの録音か (仮の ID に入れる)。
    pub(crate) number: u32,
    pub(crate) document: DocumentId,
    pub(crate) take: String,
    track: TrackId,
    scene: SceneId,
    pub(crate) into: Option<ClipId>,
    pub(crate) quantize: Option<QuantizeGrid>,
    pub(crate) own: Noting,
    stopping: bool,
    /// 始まったことを、画面に知らせたか。
    told: bool,
    /// 入りきらずに、そこで終えることになった鍵の数。
    beyond: usize,
    /// 始めたときの、音にならなかった鍵の動きの数。
    lost: u32,
}

/// 録っているノートと、最後の結果。
#[derive(Default)]
pub(crate) struct NoteRecordings {
    pub(crate) live: Option<Live>,
    /// 重ねて聞かせているもの。
    pub(crate) over: Overdub,
    /// 重ねて録っているもののうち、画面に知らせたもの。
    pub(crate) seen: Seen,
    count: u32,
    last: Option<NoteRecorded>,
}

/// いまの文書に置くなら、こうなる。
pub(crate) struct Placing {
    /// 入れられるだけにしてある。
    pub(crate) noted: Noted,
    /// `noted.notes` の 1 つずつが、どの鍵のものか (入りきらないぶん、こちらが長いことがある)。
    pub(crate) of: Vec<From>,
    /// 範囲の外の数と、入りきらない数。
    outside: usize,
    cut: usize,
}

impl Live {
    /// いままでに弾いたものを、いまの `project` に置くなら。
    pub(crate) fn noted(&self, project: &Project) -> Placing {
        let track = project.tracks.iter().find(|own| own.id == self.track);
        let over = self.into.and_then(|clip| project.clip_wherever(clip));
        let into = match (over, self.own.lap()) {
            (Some(clip), _) => Into::Over {
                length: Beats::from_f64(clip.length_beats).unwrap_or(Beats::ZERO),
            },
            // 重ねていたクリップが、もうない。鳴っていたときの長さの、新しいクリップにする。
            (None, Some(length)) => Into::Over { length },
            (None, None) => Into::New {
                // スロットのクリップに拍子はないので、録り始めたところの 1 小節で切り上げる。
                bar: {
                    let began = self.own.began().unwrap_or_default();
                    project.time().meter().at(began).bar()
                },
                most: Beats::from_f64(MAX_CLIP_BEATS).unwrap_or(Beats::ZERO),
            },
        };
        let Written {
            beats,
            mut notes,
            outside,
            of,
        } = self.own.written(into, self.quantize);
        let found = notes.len();
        notes.truncate(self.room(project).0);
        let cut = found - notes.len();
        let noted = Noted {
            track: self.track,
            scene: self.scene,
            into: self.into,
            name: track.map_or_default(|own| own.name.clone()),
            beats,
            notes,
        };
        Placing {
            noted,
            of,
            outside,
            cut,
        }
    }

    /// あといくつ入るかと、それより弾いたときの理由。
    pub(crate) fn room(&self, project: &Project) -> (usize, TakeEnd) {
        let over = self.into.and_then(|clip| project.clip_wherever(clip));
        let there = over.map_or(0, |clip| clip.notes().len());
        let clip = MAX_NOTES_PER_CLIP.saturating_sub(there);
        let all = MAX_PARTS.saturating_sub(project.parts());
        if all < clip {
            (all, TakeEnd::SongFull)
        } else {
            (clip, TakeEnd::ClipFull)
        }
    }

    /// 印を聞く。入りきらなくなる印か、クリップの長さの上限の手前で終える。
    fn hear(&mut self, jots: &[Jot], project: &Project) {
        if jots.is_empty() {
            return;
        }
        let (room, full) = self.room(project);
        for jot in jots {
            if self.own.ended().is_some() {
                return;
            }
            if let Some(end) = self.own.limit().filter(|end| jot.at > *end) {
                self.end(TakeEnd::TooLong, end);
                return;
            }
            let struck = matches!(jot.what, Jotted::Struck { .. } | Jotted::Early { .. });
            // 鍵 1 つは、多くて 2 つのノートになる。半分までは、数えるまでもなく入る。
            let near = struck && (self.own.count() + 1) * 2 > room;
            let before = near.then(|| self.own.clone());
            self.own.hear(jot);
            if let Some(before) = before.filter(|_| self.now(jot.at).noted(project).cut > 0) {
                self.own = before;
                self.beyond += 1;
                self.end(full, jot.at);
                return;
            }
        }
    }

    /// いま `at` で終えたとしたら。
    pub(crate) fn now(&self, at: Beats) -> Self {
        let mut own = Self {
            own: self.own.clone(),
            take: String::new(),
            ..*self
        };
        own.end(TakeEnd::Asked, at);
        own
    }

    fn end(&mut self, why: TakeEnd, at: Beats) {
        self.own.hear(&Jot {
            frame: aoto_core::SampleFrame::ZERO,
            at,
            what: Jotted::Ended(why),
        });
    }
}

impl NoteRecordings {
    /// 1 つでも弾いたか。弾いていれば、置くまでは、保存していない変更がある。
    pub(crate) fn has_notes(&self) -> bool {
        self.live.as_ref().is_some_and(|own| own.own.count() > 0)
    }

    pub(crate) fn shown(&self) -> Option<NoteRecording> {
        let own = self.live.as_ref()?;
        Some(NoteRecording {
            take: own.take.clone(),
            document: own.document,
            track: own.track,
            scene: own.scene,
            over: own.into.is_some(),
            begun: own.own.has_begun(),
            notes: own.own.count(),
            stopping: own.stopping,
        })
    }

    pub(crate) const fn last(&self) -> Option<&NoteRecorded> {
        self.last.as_ref()
    }

    pub(crate) fn take(&self) -> Option<&str> {
        self.live.as_ref().map(|own| own.take.as_str())
    }

    /// `take` は、録っているか、最後に録ったものか。
    pub(crate) fn knows(&self, take: &str) -> bool {
        self.take() == Some(take) || self.last.as_ref().is_some_and(|own| own.take == take)
    }
}

/// 録っている先を消しうるコマンドか。
const fn may_remove(command: &Command) -> bool {
    matches!(
        command,
        Command::TrackRemove { .. } | Command::SceneRemove { .. } | Command::ClipClear { .. }
    )
}

impl App {
    /// 弾いた音を、`slot` のクリップに録り始める。空なら新しいクリップ、ノートのクリップがあれば、重ねる。
    pub(crate) fn start_notes(
        &mut self,
        SlotRef { track, scene }: SlotRef,
        quantize: Option<QuantizeGrid>,
    ) -> Result<(), Error> {
        if let Some(take) = self.notes.take() {
            let take = take.to_owned();
            return Err(Error::AlreadyRecording { take });
        }
        if self.performing.is_live() {
            return Err(Error::AlreadyRecordingTheSong);
        }
        let project = self.document.session().project();
        let (slot, into) = match project.empty_note_slot(track, scene) {
            Ok(slot) => (slot, None),
            Err(CommandError::SlotTaken { .. }) => {
                let found = project.note_clip(track, scene)?;
                ((found.0, found.1), Some(found.2))
            }
            Err(error) => return Err(error.into()),
        };
        let target = project.tracks.iter().find(|own| own.id == slot.0);
        if !target.is_some_and(|own| own.strip.armed) {
            return Err(Error::NotArmed { track });
        }
        let live = Live {
            number: self.notes.count.saturating_add(1),
            document: self.document.id(),
            take: String::new(),
            track: slot.0,
            scene: slot.1,
            into,
            quantize,
            own: Noting::default(),
            stopping: false,
            told: false,
            beyond: 0,
            lost: self.sound.lost_keys(),
        };
        if live.room(project).0 == 0 {
            return Err(Error::NoRoomForNotes);
        }
        self.sound.start_notes(&self.document, slot.0, into)?;
        self.notes.count = live.number;
        let take = format!("notes-{}", self.notes.count);
        self.notes.live = Some(Live { take, ..live });
        Ok(())
    }

    /// 終えるよう頼む。新しいクリップなら次の境界、重ねているならすぐ。もう頼んであって、まだ終わっていなければ、境界を待たずに、
    /// いま終えて置く (文書を離れる前に、画面が使う)。
    pub(crate) fn stop_notes(&mut self) {
        match &mut self.notes.live {
            Some(own) if own.stopping => self.end_notes(TakeEnd::Asked),
            Some(own) => {
                own.stopping = true;
                self.sound.stop_notes();
            }
            None => {}
        }
    }

    /// 依頼を実行する前に、もう弾いたものを聞く。
    pub(crate) fn listen_to_notes(&mut self) {
        if let Some(own) = &mut self.notes.live {
            let jots = self.sound.noted();
            own.hear(&jots, self.document.session().project());
        }
    }

    /// 編集 `commands` が、録っている先を消すなら、先に置く。通らない編集なら、何もしない。返すのは、置いたか。
    pub(crate) fn settle_before(&mut self, commands: &[Command]) -> bool {
        let Some(own) = self.notes.live.as_ref() else {
            return false;
        };
        if own.document != self.document.id() || !commands.iter().any(may_remove) {
            return false;
        }
        let there = |project: &Project| {
            let track = project.tracks.iter().any(|it| it.id == own.track);
            let scene = project.scenes.iter().any(|it| it.id == own.scene);
            let clip = own.into.map(|clip| project.clip_wherever(clip).is_some());
            (track, clip.unwrap_or(scene))
        };
        let mut trial = self.document.session().clone();
        if trial.transact(commands, None, None).is_err()
            || there(trial.project()) == there(self.document.session().project())
        {
            return false;
        }
        self.end_notes(TakeEnd::ClipLeft);
        true
    }

    /// いま終えて、置く。
    pub(crate) fn end_notes(&mut self, why: TakeEnd) {
        let Some(own) = &mut self.notes.live else {
            return;
        };
        let left = self.sound.end_notes(why);
        own.hear(&left, self.document.session().project());
        self.settle_notes(why);
    }

    /// 依頼のあとで。録っていた文書が替わったか、終えることになったら、捨てる (捨てると、依頼が言っている)。返すのは、捨てたか。
    pub(crate) fn drop_lost_notes(&mut self) -> bool {
        let here = self.document.id();
        let end = match &self.notes.live {
            Some(own) if own.document != here => TakeEnd::DocumentReplaced,
            Some(_) if self.quitting => TakeEnd::Quit,
            _ => return false,
        };
        let _ = self.sound.end_notes(end);
        if let Ok(recovery) = &mut self.recovery {
            recovery.lose_draft();
        }
        if let Some(own) = self.notes.live.take() {
            let left_out = own.own.count();
            self.keep_result(&own, end, Err(None), left_out);
        }
        true
    }

    /// 届いた印を読む。アプリ本体が、短い間隔で呼ぶ。返すのは、始まった・終わって置いたときの、画面に知らせるもの。待たない。
    pub fn tend_notes(&mut self) -> Option<(Withheld<View>, Request)> {
        self.let_the_dub_go();
        let project = self.document.session().project();
        let own = self.notes.live.as_mut()?;
        let jots = self.sound.noted();
        own.hear(&jots, project);
        if own.own.ended().is_none() {
            let now = self.sound.noting_at();
            let limit = own.own.limit();
            if let Some(end) = limit.filter(|end| now.is_some_and(|now| now >= *end)) {
                own.end(TakeEnd::TooLong, end);
            } else if !project.tracks.iter().any(|it| it.id == own.track) {
                // Undo で、トラックごとなくなった。
                own.end(TakeEnd::ClipLeft, now.unwrap_or(Beats::ZERO));
            }
        }
        if own.own.ended().is_none() && self.notes.is_due(project, self.sound.noting_at()) {
            self.sound.publish(&mut self.document, &mut self.notes);
        }
        let own = self.notes.live.as_mut()?;
        let expected = Expected::NOTHING;
        let told = if let Some(end) = own.own.ended() {
            let take = Some(own.take.clone());
            self.settle_notes(end);
            Request::RecordStop { take, expected }
        } else if own.own.has_begun() && !own.told {
            own.told = true;
            Request::RecordStart {
                slot: SlotRef {
                    track: own.track.into(),
                    scene: own.scene.into(),
                },
                quantize: own.quantize,
                expected,
            }
        } else {
            return None;
        };
        self.sequence = self.sequence.saturating_add(1);
        Some((self.news(self.bare_view()), told))
    }

    /// 弾いているノートの下書きを、いま書くなら、書く。`now` は、呼び手の時計。
    ///
    /// 作るのは、クリップ 1 つぶんのノートだけなので、錠の中で作る。
    pub fn draft_notes(&mut self, now: Duration) {
        let Ok(recovery) = &mut self.recovery else {
            return;
        };
        let live = self.notes.live.as_ref();
        let live = live.filter(|own| own.own.count() > 0 && own.document == self.document.id());
        let Some(live) = live.filter(|_| recovery.takes_draft(now)) else {
            return;
        };
        let Some(at) = self.sound.noting_at() else {
            return;
        };
        let session = self.document.session();
        let Placing { noted, .. } = live.now(at).noted(session.project());
        if let Ok(ready) = (Entry::DraftNotes { noted }).ready() {
            let origin = self.document.origin();
            recovery.draft((live.document, now), &origin, session, ready);
        }
    }

    /// 終わったものを置いて、結果を覚える。
    fn settle_notes(&mut self, why: TakeEnd) {
        let Some(own) = self.notes.live.take() else {
            return;
        };
        // 音声の側にも、終わったと伝える (上限で終えたときは、まだ終わっていない)。
        let _ = self.sound.end_notes(why);
        let project = self.document.session().project();
        let Placing {
            mut noted,
            of,
            outside,
            cut,
        } = own.noted(project);
        let length = own.into.and_then(|clip| project.clip_wherever(clip));
        let length = length.map(|clip| clip.length_beats);
        let mut left_out = outside + cut + own.beyond;
        let placed = loop {
            let (_, at) = match noted.commands(self.document.session().project()) {
                Ok(found) => found,
                Err(CommandError::EmptyBatch) => break Err(None),
                Err(error) => break Err(Some(Error::Command(error))),
            };
            let entry = Entry::Noted {
                noted: noted.clone(),
            };
            match self.edit_with(entry) {
                Ok(()) => break Ok(at),
                Err(Error::Command(CommandError::TooManyParts { .. }))
                    if noted.notes.pop().is_some() =>
                {
                    left_out += 1;
                }
                Err(error) => break Err(Some(error)),
            }
        };
        match &placed {
            // 縮めたクリップの終わりより後ろのもの。
            Ok(at) => left_out += noted.notes.len().saturating_sub(at.notes),
            Err(Some(_)) => left_out += noted.notes.len(),
            Err(None) => {}
        }
        if let (Ok(at), Some(length)) = (&placed, length) {
            self.settle_the_dub(&own, (&noted, &of), (at.notes, length));
        }
        if placed.is_ok() {
            self.hold_assets();
            self.lend_samples();
            self.sound.publish(&mut self.document, &mut self.notes);
        } else if let Ok(recovery) = &mut self.recovery {
            let own = &self.document;
            recovery.drop_draft(own.id(), &own.origin(), own.session(), own.dirty());
        }
        let end = own.own.ended().unwrap_or(why);
        self.keep_result(&own, end, placed, left_out);
    }

    fn keep_result(
        &mut self,
        own: &Live,
        end: TakeEnd,
        placed: Result<NotedAt, Option<Error>>,
        left_out: usize,
    ) {
        let at = placed.as_ref().ok();
        let unplaced = placed.as_ref().err().and_then(Option::as_ref);
        self.notes.last = Some(NoteRecorded {
            take: own.take.clone(),
            document: own.document,
            track: own.track,
            end,
            scene: at.map(|at| at.scene),
            notes: at.map_or(0, |at| at.notes),
            as_asked: at.is_none_or(|at| at.as_asked),
            new_scene: at.is_some_and(|at| at.new_scene),
            left_out,
            lost: self.sound.lost_keys().wrapping_sub(own.lost),
            bent: own.own.bent(),
            revision: self.document.session().revision(),
            problem: unplaced.map(ToString::to_string),
            why: match unplaced {
                Some(Error::Command(why)) => Some(Box::new(why.clone())),
                _ => None,
            },
        });
    }
}
