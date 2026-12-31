//! 録音と、録り終えたテイクの行き先。

use crate::jobs::{Commit, Plan, Stopped};
use crate::recording::{Aim, Life, Recorded, Taping};
use crate::{App, Begun, Error};
use aoto_core::{ClipId, CommandError, QuantizeGrid, SceneId, TakeEnd, TrackId};
use aoto_file::takes::{About, Hold, Takes, TAKE_VERSION};
use aoto_ipc::{AudioRefusal, JobId, KeptReason, Request, SlotRef, View};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;

impl App {
    /// 終える。どの道から終わるときも、ここを通る。編集の記録を書き出し (消さない)、このあとは何も始めない: 録っていたら、そこまで、
    /// 進んでいる仕事はやめ、入れるのを待っているテイクは置き場に残す。変える依頼は断る ([`Error::Quitting`])。
    /// 待たない (録音も仕事も、終わりはいつもどおり届く)。何度呼んでもよい。終えられなかったら [`App::resume`]。
    pub fn leave(&mut self) {
        self.end_writing();
        let _ = self.stop_performance(TakeEnd::Quit);
        self.end_notes(TakeEnd::Quit);
        self.settle_journal();
        self.flush();
        self.quitting = true;
        self.sound.hush();
        self.stop_if_overtaken();
        self.follow_recording();
    }

    fn cut_recording(&mut self) {
        self.recordings.cut(TakeEnd::Quit);
        self.sound.stop_recording();
    }

    /// テイク `take` は、スロット `slot` のクリップになった。
    pub(crate) fn took(&mut self, take: &str, hold: Hold, slot: (TrackId, SceneId)) {
        let Some(clip) = clip_at(self.document.session().project(), slot) else {
            return;
        };
        self.recordings.placed(take, clip);
        // 書き留められなくても、クリップは入っている。テイクは「録り終えた」のままなので、一覧に残り、また入れられる。
        // もう別のところに入ったテイクは、最初の行き先のまま。
        let document = self.document.id().to_string();
        let _ = hold.published(&self.files, &document, clip.get());
    }

    /// テイクの置き場。
    pub(crate) fn takes(&mut self) -> Result<Takes, Error> {
        if let Some(takes) = &self.recordings.takes {
            return Ok(takes.clone());
        }
        let recovery = self.recovery.as_ref();
        let recovery = recovery.map_err(|reason| Error::NoTakes(reason.clone()))?;
        let takes = recovery.takes();
        let takes = takes.map_err(|error| Error::NoTakes(error.to_string()))?;
        Ok(self.recordings.takes.insert(takes).clone())
    }

    /// 録音を始める。オーディオトラックなら入力の音を、音源のトラックなら弾いた音を。
    pub(crate) fn record(
        &mut self,
        slot: SlotRef,
        quantize: Option<QuantizeGrid>,
    ) -> Result<(), Error> {
        let project = self.document.session().project();
        if project.empty_note_slot(slot.track, slot.scene).is_ok()
            || project.note_clip(slot.track, slot.scene).is_ok()
        {
            return self.start_notes(slot, quantize);
        }
        if quantize.is_some() {
            // オーディオトラックか、ノートを録れないところ。
            project.empty_audio_slot(slot.track, slot.scene)?;
            return Err(Error::NothingToQuantize);
        }
        self.record_input(slot)
    }

    fn record_input(&mut self, SlotRef { track, scene }: SlotRef) -> Result<(), Error> {
        if let Some(live) = self.recordings.live() {
            let take = live.take.clone();
            return Err(Error::AlreadyRecording { take });
        }
        if self.performing.is_live() {
            return Err(Error::AlreadyRecordingTheSong);
        }
        let project = self.document.session().project();
        let slot = project.empty_audio_slot(track, scene)?;
        let target = project.tracks.iter().find(|it| it.id == slot.0);
        let target = target.filter(|it| it.strip.armed);
        let track_name = target.ok_or(Error::NotArmed { track })?.name.clone();
        let row = project.scenes.iter().find(|row| row.id == slot.1);
        let scene_name = row.map_or_default(|row| row.name.clone());
        // 録り終えてから「入れられない」とならないように、先に確かめる。
        project.check_room_for_asset()?;
        let takes = self.takes()?;
        if self.recordings.scribe.is_none() {
            return Err(AudioRefusal::needs_app().into());
        }
        let aim = Aim {
            document: self.document.id(),
            track: slot.0,
            scene: slot.1,
        };
        let path = self.document.path().map(Path::to_owned);
        // ここから先で断っても、入力は閉じる。
        let reel = self.sound.start_recording(&self.document)?;
        let about = |sample_rate, channels, started_ms| About {
            version: TAKE_VERSION,
            document: aim.document.to_string(),
            path,
            track: aim.track.get(),
            track_name,
            scene: aim.scene.get(),
            scene_name,
            sample_rate,
            channels,
            started_ms,
        };
        let disk = Arc::clone(&self.files);
        let (taping, scribing) = self.recordings.thread(reel, (takes, disk), aim, about);
        let refused = match &mut self.recordings.scribe {
            Some(scribe) => scribe.start(scribing).err(),
            None => Some(Box::new(scribing)),
        };
        if let Some(scribing) = refused {
            taping.line.cut(TakeEnd::WriteFailed);
            let _ = self.sound.end_recording(scribing.finish().husk);
            return Err(Error::NoWorker("the recorder is gone".to_owned()));
        }
        self.sound.hush();
        self.recordings.life = Life::Taping(taping);
        Ok(())
    }

    /// 録音を終えるよう頼む。もう頼んであっても、同じ。`wanted` があれば、そのテイクの録音のときだけ。
    pub(crate) fn stop_recording(&mut self, wanted: Option<&str>) -> Result<(), Error> {
        let notes = self.notes.take();
        if notes.is_some() && wanted.is_none_or(|wanted| notes == Some(wanted)) {
            self.stop_notes();
            // 名指しされていなければ、入力の録音も。
            if wanted.is_some() || !matches!(self.recordings.life, Life::Taping(_)) {
                return Ok(());
            }
        }
        let Life::Taping(taping) = &self.recordings.life else {
            return Err(match (wanted, self.notes.take()) {
                (Some(take), Some(now)) => Error::OtherRecording {
                    take: take.to_owned(),
                    now: now.to_owned(),
                },
                _ => Error::NotRecording,
            });
        };
        if let Some(wanted) = wanted.filter(|wanted| *wanted != taping.take) {
            return Err(Error::OtherRecording {
                take: wanted.to_owned(),
                now: taping.take.clone(),
            });
        }
        self.recordings.cut_before_it_begins(TakeEnd::Asked);
        self.sound.stop_recording();
        Ok(())
    }

    /// 録音が終わった。録れたものがあれば、クリップにするところへ進む (始めるのは [`App::follow_recording`])。
    pub(crate) fn recorded(&mut self, recorded: Recorded) -> View {
        // 音を鳴らす側が壊れても (panic)、録音は終わる。録れたところまでを、途中で壊れた録音として残す。
        let (sound, husk) = (&mut self.sound, recorded.husk);
        let closed = catch_unwind(AssertUnwindSafe(|| sound.end_recording(husk)));
        let outcome = recorded.outcome.filter(|_| closed.is_ok());
        let input = closed.unwrap_or_default();
        if let Life::Taping(taping) = &self.recordings.life {
            if taping.take == recorded.take {
                let taping = taping.clone();
                (self.recordings).ended(taping, outcome, input);
                self.sequence = self.sequence.saturating_add(1);
            }
        }
        self.bare_view()
    }

    /// 進んでいる録音を、いまの文書に合わせる。どの依頼のあとにも呼ぶ。返すのは、録り終えたものの行き先が決まったか。
    pub(crate) fn follow_recording(&mut self) -> bool {
        let now = self.document.id();
        let (taping, job) = match &self.recordings.life {
            Life::Idle => return false,
            Life::Taping(taping) => {
                if self.quitting {
                    self.cut_recording();
                } else if taping.aim.document != now {
                    // 録っていたら、エンジンが、文書の替わったフレームで終える。
                    (self.recordings).cut_before_it_begins(TakeEnd::DocumentReplaced);
                }
                return false;
            }
            Life::Publishing(publishing) => (publishing.taping.clone(), publishing.job),
        };
        let (take, aim) = (taping.take.clone(), taping.aim);
        if let Some(job) = job {
            // 仕事がなくなっていれば、終わっている ([`App::finish`] が、行き先を決めた)。
            if (self.jobs.running.as_ref()).is_some_and(|running| running.id == job) {
                return false;
            }
        }
        let why = if self.quitting {
            Some("the app is quitting".to_owned())
        } else if aim.document != now {
            Some("another project was opened".to_owned())
        } else if self.jobs.running.is_some() {
            // ほかの仕事が終わったら、また来る。
            return false;
        } else {
            let slot = SlotRef {
                track: aim.track.into(),
                scene: aim.scene.into(),
            };
            match self.put(&take, slot, None) {
                Ok(Begun::Started(id)) => {
                    if let Life::Publishing(publishing) = &mut self.recordings.life {
                        publishing.job = Some(id);
                    }
                    return false;
                }
                // [`App::took`] が、行き先を決めた。
                Ok(Begun::Done(_)) => None,
                Err(error) => Some(error.to_string()),
            }
        };
        self.sequence = self.sequence.saturating_add(1);
        if let Some(why) = why {
            self.keep_take(&taping, false, why);
        } else {
            self.hold_assets();
            self.lend_samples();
            self.sound.publish(&mut self.document, &mut self.notes);
        }
        true
    }

    /// テイク `take` を、`slot` のクリップにする仕事を始める。録り終えたものも、あとから取り戻すものも、ここを通る。
    /// `lap` は、クリップにする周の番号。
    pub(crate) fn put(
        &mut self,
        take: &str,
        slot: SlotRef,
        lap: Option<u32>,
    ) -> Result<Begun, Error> {
        let project = self.document.session().project();
        let aim = project.empty_audio_slot(slot.track, slot.scene)?;
        project.check_room_for_asset()?;
        let folder = self.asset_folder()?;
        let takes = self.takes()?;
        let take = take.to_owned();
        let request = Request::TakeRecover {
            take: take.clone(),
            slot,
            lap,
            expected: aoto_ipc::Expected::NOTHING,
        };
        let commit = Commit::Take {
            take: take.clone(),
            slot: aim,
        };
        let plan = Plan::Take {
            folder,
            takes,
            take,
            lap,
        };
        self.begin(&request, commit, plan)
    }

    /// テイクを捨てる。
    pub(crate) fn discard_take(&mut self, take: &str) -> Result<(), Error> {
        let running = self.jobs.running.as_ref();
        let moving = running.is_some_and(
            |running| matches!(&running.commit, Commit::Take { take: it, .. } if it == take),
        );
        if moving || self.recordings.is_live(take) {
            return Err(Error::TakeInUse {
                take: take.to_owned(),
            });
        }
        let done = self.takes()?.discard(&self.files, take);
        let done = done.map_err(Error::from);
        // 捨てたあとの片づけが終わらなかっただけなら、テイクはもうない。
        if done.as_ref().err().is_none_or(Error::is_not_durable) {
            self.recordings.forget(take);
        }
        done
    }

    /// 仕事 `job` が通らなかった。録り終えたテイクを入れる仕事だったなら、テイクは置き場に残る。行き先が決まったので、通し番号を
    /// 進める (同じ番号のままだと、見ている側には、録音がまだ進んでいるところと区別が付かない)。
    pub(crate) fn unplaced(&mut self, job: JobId, error: &Error) {
        let Life::Publishing(publishing) = &mut self.recordings.life else {
            return;
        };
        if publishing.job != Some(job) {
            return;
        }
        if let Error::Cancelled {
            why: Stopped::Moved,
        } = error
        {
            // 別の場所に保存しただけ。文書も、スロットも、そのまま: 新しい場所に向けて、やり直す。
            publishing.job = None;
            return;
        }
        let taping = publishing.taping.clone();
        let asked = matches!(
            error,
            Error::Cancelled {
                why: Stopped::Asked
            }
        );
        self.keep_take(&taping, asked, error.to_string());
        self.sequence = self.sequence.saturating_add(1);
    }

    /// 録り終えた `taping` を、クリップにせず、置き場に残す。種類は、いまの文書とスロットを見て決める: どの道で分かっても、
    /// 同じことは同じ種類になる。`cancelled` は、やめるよう頼まれたか。
    fn keep_take(&mut self, taping: &Taping, cancelled: bool, why: String) {
        let Aim {
            document,
            track,
            scene,
        } = taping.aim;
        let project = self.document.session().project();
        let same = document == self.document.id();
        let slot = project.empty_audio_slot(track.into(), scene.into());
        let reason = match slot.err() {
            _ if self.quitting => KeptReason::Quitting,
            _ if !same => KeptReason::OtherDocument,
            Some(CommandError::SlotTaken { .. }) => KeptReason::SlotTaken,
            Some(CommandError::NoSuchTrack(_)) => KeptReason::TrackGone,
            Some(CommandError::NoSuchScene(_)) => KeptReason::SceneGone,
            _ if cancelled => KeptReason::Cancelled,
            _ => KeptReason::Failed,
        };
        let [mut track_name, mut scene_name] = taping.names.clone();
        if same {
            // 録っているあいだに名前を変えたなら、いまの名前で言う。
            let found = project.tracks.iter().find(|it| it.id == track);
            track_name = found.map_or(track_name, |it| it.name.clone());
            let found = project.scenes.iter().find(|it| it.id == scene);
            scene_name = found.map_or(scene_name, |it| it.name.clone());
        }
        (self.recordings).kept(&taping.take, reason, [track_name, scene_name], why);
    }

    /// [`Request::TakeStatus`]
    pub(crate) fn take_status(&self, take: &str) -> Result<(), Error> {
        if self.notes.knows(take) {
            return Ok(());
        }
        if !self.recordings.is_live(take) && self.recordings.result(take).is_none() {
            return Err(Error::UnknownTake {
                take: take.to_owned(),
            });
        }
        Ok(())
    }

    /// [`Request::TakeList`]
    pub(crate) fn take_list(&mut self, request: &Request) -> Result<Begun, Error> {
        let takes = self.takes()?;
        self.begin(request, Commit::ListTakes, Plan::ListTakes { takes })
    }

    /// [`Request::TakeRecover`]
    pub(crate) fn take_recover(
        &mut self,
        take: &str,
        slot: SlotRef,
        lap: Option<u32>,
    ) -> Result<Begun, Error> {
        if self.recordings.is_live(take) {
            return Err(Error::TakeInUse {
                take: take.to_owned(),
            });
        }
        self.put(take, slot, lap)
    }
}

/// スロットにあるクリップ。
fn clip_at(project: &aoto_core::Project, (track, scene): (TrackId, SceneId)) -> Option<ClipId> {
    let row = project.scenes.iter().position(|row| row.id == scene)?;
    let track = project.tracks.iter().find(|it| it.id == track)?;
    Some(track.clips.get(row)?.as_ref()?.id)
}
