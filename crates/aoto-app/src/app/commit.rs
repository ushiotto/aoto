//! 準備の終わった仕事を、確定する。

use crate::app::assets::{asset_file, left_asset, left_behind, references, report};
use crate::jobs::{AssetsOf, Commit, Finished, Line, Prepared, Running, Stopped};
use crate::keeping::Leaving;
use crate::placing::{Copied, Laid, Named, Settled};
use crate::purging::Onward;
use crate::table_cuts::TableReady;
use crate::{jobs, App, AssetWork, Error, Withheld};
use aoto_core::{asset_file_name, whole_beats, Command, SceneRef, TrackRef};
use aoto_file::assets::Located;
use aoto_file::LeftFile;
use aoto_ipc::{AssetReport, View};
use std::collections::BTreeSet;
use std::sync::Arc;

impl App {
    /// 準備の終わった仕事 `running` を確定する。短い: 音は、もう置いてある ([`crate::placing`])。
    ///
    /// 確定しなかった仕事が準備したものは、錠を放してから手放す: 書きかけが消え、置いた音は、文書が指していないものだけ取り下げる。
    pub(crate) fn commit(
        &mut self,
        running: Running,
        finished: Finished,
    ) -> Result<AssetWork, Error> {
        let Running {
            commit,
            stopped,
            named,
            ..
        } = running;
        // ライブラリと音のフォルダの仕事と、MIDI ファイルを書く仕事は、準備の中で済む。やめると言うのが間に合わなかったなら、済んだと答える。
        // 片付けを途中でやめたら、もう移したものを答える: 隔離にあって、戻せる。
        let done = match (&commit, &finished.outcome) {
            (Commit::Library | Commit::Sounds | Commit::MidiExport, outcome) => {
                (outcome.as_ref()).map_or_else(Error::is_not_durable, |_| true)
            }
            (Commit::Purge, Ok(Prepared::PutAway(own))) => {
                own.moved_to.is_some() || !own.removed.is_empty()
            }
            _ => false,
        };
        if let Some(why) = stopped.filter(|_| !done) {
            self.let_go(finished, named);
            return Err(Error::Cancelled { why });
        }
        let Finished {
            outcome,
            mut sounds,
            ..
        } = finished;
        let what = match outcome {
            Ok(what) => what,
            Err(error) => {
                self.take_back(sounds, named);
                return Err(error);
            }
        };
        // 仕事の押さえを手放す前に、いまの文書のものとして押さえる。
        // 動かす音のない仕事では、ディスクに触らない: 答えないドライブを待つことになる。
        if what.moves_sounds() {
            self.hold_assets_anew();
        }
        let left = (sounds.as_mut()).map_or_else(Vec::new, Laid::take_left);
        let here = sounds.as_ref().map(Laid::of);
        let done = match here.filter(|of| **of != self.place_for(&commit)) {
            // 参照を足す文書のフォルダではない。
            Some(_) => Err(Error::Cancelled {
                why: Stopped::Moved,
            }),
            None => self.settle(commit, what, left),
        };
        if done.is_err() {
            self.take_back(sounds, named);
            return done;
        }
        let kept = |own| Settled::kept(own, self.keeping.as_ref());
        let kept = sounds.map(kept).map(Box::new);
        self.leaving.extend(kept.map(Leaving::Sounds));
        done
    }

    /// `commit` が参照を足す文書の、音のフォルダ。
    fn place_for(&self, commit: &Commit) -> AssetsOf {
        match (commit, &self.recovery) {
            (Commit::Recover { .. }, Ok(recovery)) => {
                AssetsOf::Unsaved(recovery.path().to_owned(), self.document.next_id())
            }
            _ => self.assets_of(),
        }
    }

    /// 準備したもの `prepared` を、いまの文書に入れる。断るなら、文書は何も変わらない。`left` は、写せなかった音。
    fn settle(
        &mut self,
        commit: Commit,
        prepared: Prepared,
        left: Vec<LeftFile>,
    ) -> Result<AssetWork, Error> {
        let mut work = AssetWork::default();
        match (commit, prepared) {
            (Commit::Take { take, slot }, Prepared::Take(found)) => {
                let jobs::TakeReady { source, turn, hold } = *found;
                let session = self.document.session();
                session.check_room_for_edit(2)?;
                let project = session.project();
                project.check_room_for_asset()?;
                let added = project.assets.len() + 1;
                let (track, scene) = (TrackRef::from(slot.0), SceneRef::from(slot.1));
                let mut edits = vec![
                    Command::AssetAdd {
                        source: Box::new(source),
                    },
                    Command::ClipSetAudio {
                        track,
                        scene,
                        asset: added.into(),
                        name: None,
                    },
                ];
                if let Some(turn) = turn {
                    edits.push(Command::ClipSetRegion {
                        track,
                        scene: scene.into(),
                        start: turn.start,
                        end: turn.start.saturating_add(turn.frames),
                    });
                    edits.push(Command::ClipSetLength {
                        track,
                        scene: scene.into(),
                        beats: whole_beats(turn.beats),
                    });
                }
                self.edit_together(edits)?;
                self.took(&take, hold, slot);
            }
            (Commit::Library, Prepared::Library(report)) => work.presets = Some(report),
            (Commit::Sounds, Prepared::Sounds(report)) => work.sounds = Some(report),
            (Commit::Preset { name, spot }, Prepared::Preset(ready)) => {
                let report = self.apply_preset(name, &spot, *ready)?;
                work.presets = Some(Box::new(report));
            }
            (Commit::MidiRead, Prepared::MidiListing(listing)) => work.midi_listing = Some(listing),
            (Commit::MidiExport, Prepared::MidiWritten(own)) => work.midi_written = Some(own),
            (Commit::MidiImport { slot, tempos_at }, Prepared::MidiClip(clip)) => {
                let project = self.document.session().project();
                let (commands, placed) = clip.place(project, slot, tempos_at)?;
                self.edit_together(commands)?;
                work.midi_placed = Some(Box::new(placed));
            }
            (Commit::ListTakes, Prepared::Takes(listing)) => {
                work.takes = Some(Box::new(self.recordings.listed(listing)));
            }
            (Commit::Import { landing }, Prepared::Import(source, hits)) => {
                // 行き先がいまもあることは、`stop_if_overtaken` が見ている。
                let session = self.document.session();
                session.check_room_for_edit(landing.new_ids())?;
                let commands = landing.clone().commands(session, source, &hits)?;
                self.edit_together(commands)?;
                work.imported = landing.landed(self.document.session().project());
            }
            (Commit::Several(landings), Prepared::Several(sources)) => {
                let session = self.document.session();
                session.check_room_for_edit(landings.new_ids())?;
                let commands = landings.commands(session.project(), sources)?;
                self.edit_together(commands)?;
                let project = self.document.session().project();
                work.imported_together = Some(landings.landed(project));
            }
            (Commit::Bounce(bouncing), Prepared::Bounce(source, heard)) => {
                let session = self.document.session();
                bouncing.rehearse(session, &source, &heard.rests)?;
                let commands = bouncing.commands(session.project(), &source, &heard.rests);
                self.edit_together(commands)?;
                let report = bouncing.report(self.document.session().project(), &heard);
                work.bounced = report.map(Box::new);
            }
            (Commit::TableCut(landing), Prepared::TableCut(ready)) => {
                let TableReady { made, mut report } = *ready;
                if let Some((landing, source)) = landing.zip(made) {
                    let session = self.document.session();
                    session.check_room_for_edit(landing.new_ids())?;
                    let commands = landing.clone().commands(session, source, &[])?;
                    self.edit_together(commands)?;
                    let landed = landing.landed(self.document.session().project());
                    report.asset = landed.map(|own| own.asset);
                    report.track = landed.and_then(|own| own.track);
                }
                work.table_cut = Some(Box::new(report));
            }
            (Commit::Locate { asset, wanted }, Prepared::Locate(located)) => {
                // 準備のあいだの編集で、なくなった・別の中身に替わったアセットには、何もしない。
                let now = self.document.session().project().asset(asset.into())?;
                if now.source.content != wanted {
                    return Err(Error::Cancelled {
                        why: Stopped::Retargeted,
                    });
                }
                if let Located::Replacement(source) = located {
                    self.edit(Command::AssetReplace {
                        asset: asset.into(),
                        source: Box::new(source),
                    })?;
                }
            }
            (Commit::Collect, Prepared::Collect(from)) => {
                work.left_behind = left_behind(&from, left);
            }
            (Commit::Verify, Prepared::Verify(checked)) => work = self.verified(&checked),
            (Commit::Unused, Prepared::Unused(mut unused)) => {
                // 確かめているあいだに、指されはじめたもの。
                let keep = references(&self.document, &self.recovery, &self.saves)?.keep;
                let keep: BTreeSet<_> = keep.iter().map(asset_file_name).collect();
                unused.files.retain(|file| !keep.contains(&file.name));
                work.report = Some(Box::new(report(*unused)));
            }
            (Commit::Purge, Prepared::PutAway(done)) => {
                work.report = Some(Box::new(report(*done)));
            }
            (Commit::Restore, Prepared::Restored(restored, left)) => {
                work.report = Some(Box::new(AssetReport {
                    restored: restored.into_iter().map(asset_file).collect(),
                    left: left.into_iter().map(left_asset).collect(),
                    ..AssetReport::default()
                }));
            }
            (Commit::Save { path }, Prepared::SaveAs(target, ready)) => {
                work.left_behind =
                    self.write(Some(&path), None, Some((target, ready)), Vec::new())?;
            }
            (
                Commit::Recover {
                    journal, recovered, ..
                },
                Prepared::Bring,
            ) => work.left_behind = self.replace_with(journal, *recovered, true, left)?,
            // `begin` が、対になるものだけを渡す。
            _ => return Err(Error::JobBroke),
        }
        Ok(work)
    }

    /// 確定しない仕事の準備したものを、錠を放してから手放す。
    fn let_go(&mut self, finished: Finished, named: Named) {
        let prepared = finished.outcome.ok().map(Box::new);
        self.leaving.extend(prepared.map(Leaving::Prepared));
        self.take_back(finished.sounds, named);
    }

    /// 参照を足さなかった音 `sounds` を、錠を放してから取り下げる。`named` といまの文書が指しはじめたものは残す。
    fn take_back(&mut self, sounds: Option<Laid>, mut named: Named) {
        named.note(self.document.session().project());
        let back = sounds.map(|own| Settled::dropped(own, &named, &self.going));
        self.leaving.extend(back.map(Box::new).map(Leaving::Sounds));
    }

    /// 準備の終わった仕事を、始めた依頼の続きとして確定する (ファイルモード)。答えも断りも、仕事に分けずに実行したときのもの。
    ///
    /// 音は、ここで置く: 呼び手が、プロジェクトファイルを排他している。先に置くと、越されて取り下げるときに、ほかの aoto が指しはじめた音を消しうる。
    pub(crate) fn conclude(&mut self, copied: Copied) -> Result<Withheld<View>, Error> {
        let running = self.jobs.running.take().ok_or(Error::NoSuchJob)?;
        let request = running.request.clone();
        let work = self.commit(running, copied.placed())?;
        let view = self.passed(&request, None, &work);
        Ok(self.news(view))
    }

    /// 仕事の準備が終わった。確定して、結果を覚える。
    pub(crate) fn finish(&mut self, finished: Finished) -> Result<View, Error> {
        let running = self
            .jobs
            .running
            .take_if(|running| running.id == finished.id);
        // 知らない仕事の準備は、手放す (書きかけが消える)。場所を譲った仕事には、もう答えがある。
        let Some(running) = running else {
            let known = self.jobs.result(finished.id).and_then(Result::err);
            self.let_go(finished, Named::default());
            return Err(known.unwrap_or(Error::NoSuchJob));
        };
        let (request, name) = (running.request.clone(), running.name());
        let finished = match (&running.commit, finished.outcome) {
            // 音を写し終えた保存は、書くところも錠の外。
            (Commit::Save { path }, Ok(Prepared::SaveAs(target, ready)))
                if running.stopped.is_none() && self.saves.has_thread() =>
            {
                let path = path.clone();
                return self
                    .hand_over(running, &path, (target, ready))
                    .map_err(|error| {
                        self.unplaced(name.0, &error);
                        let error = Arc::new(error);
                        self.jobs
                            .remember(Line::Jobs, name, Err(Arc::clone(&error)));
                        Error::Job(error)
                    });
            }
            (_, outcome) => Finished {
                outcome,
                ..finished
            },
        };
        let finished = match self.onward(&running, finished) {
            Onward::Commit(finished) => *finished,
            Onward::Again(work) => {
                return self.go_on(running, *work).map_err(|error| {
                    let error = Arc::new(error);
                    self.jobs
                        .remember(Line::Jobs, name, Err(Arc::clone(&error)));
                    Error::Job(error)
                });
            }
        };
        match self.commit(running, finished) {
            Ok(work) => {
                let work = AssetWork {
                    of: Some(Box::new(self.result_of())),
                    ..work
                };
                self.jobs.remember(Line::Jobs, name, Ok(work.clone()));
                Ok(self.passed(&request, None, &work))
            }
            Err(error) => {
                self.unplaced(name.0, &error);
                let error = Arc::new(self.applied_but_not_durable(error));
                self.jobs
                    .remember(Line::Jobs, name, Err(Arc::clone(&error)));
                Err(Error::Job(error))
            }
        }
    }
}
