//! 依頼を 1 つ実行する、ただ 1 つの入口。

use crate::app::hear::pictured;
use crate::document::Document;
use crate::jobs::{Commit, Plan, Stopped};
use crate::midi_files::MidiWant;
use crate::order::Asked;
use crate::plays::Play;
use crate::presets;
use crate::presets::{Act, Part, Spot};
use crate::sounds;
use crate::sounds::{Look, Seek};
use crate::writing::Touching;
use crate::{App, AssetWork, AudioAsk, Begun, Error, MidiAsk, Order, Sound};
use aoto_core::TakeEnd;
use aoto_file::library::PresetName;
use aoto_file::recovery::Entry;
use aoto_file::Identity;
use aoto_ipc::{AudioRefusal, AudioReport, JobKind, JobState, Request, RequestClass, View};

impl App {
    /// 依頼を実行し、そのあとの状態を返す。画面からも CLI からも、状態を変える操作はすべてここを通る。
    ///
    /// 依頼に前提 (`expected`: 文書と revision) があれば、何かを変える前に、いまの文書と比べる。
    ///
    /// 通し番号 ([`View::sequence`]) は、読むだけでない依頼が通るたびに 1 増える。失敗した依頼と、読むだけの依頼では増えない。
    ///
    /// # Errors
    ///
    /// 前提がいまと違うとき ([`Error::is_stale`])、コマンドが通らないとき ([`Error::Command`])、
    /// ファイルが読めない・書けないとき ([`Error::File`])、音を鳴らす側が音声の依頼を断ったとき ([`Error::Audio`])、
    /// 終える依頼が通ったあとに届いたとき ([`Error::Quitting`])。
    /// その場合、何も変わらず、`publish` も呼ばれない。
    ///
    /// [`Error::is_not_durable`] だけは別: 依頼は実行されていて (ファイルは置き換わった・記録は消えた)、
    /// アプリの状態はディスクに合わせてあり、通し番号も進んでいる。
    ///
    /// 渡すのは、依頼 (`&Request`) か、準備の終わった仕事 ([`Finished`])。仕事になる依頼は、進める先
    /// ([`App::with_worker`]) があれば、始めたところで答える ([`View::started`]。まだ何も変わっておらず、通し番号も
    /// 進まない)。[`Finished`] を渡すと確定し、そのときに、依頼が通ったのと同じことが起きる。
    pub fn execute<'r>(&mut self, order: impl Into<Order<'r>>) -> Result<View, Error> {
        let asked = order.into().0;
        let named = match &asked {
            Asked::Request(Request::TakeStatus { take }) => Some(take.clone()),
            _ => None,
        };
        let done = match asked {
            Asked::Request(request) => self.request(request, None),
            Asked::Pressed(request, at) => self.request(request, Some(at)),
            Asked::Finished(finished) => self.finish(*finished),
            Asked::Scanned(scanned) => self.scanned(scanned),
            Asked::Searched(searched) => self.searched(searched),
            Asked::Read(done) => self.read_done(done),
            Asked::Exported(done) => self.exported(done),
            Asked::Loaded(loaded) => Ok(self.loaded(loaded)),
            Asked::Recorded(recorded) => Ok(self.recorded(*recorded)),
        };
        let dropped = self.drop_lost_performance();
        self.stop_if_overtaken();
        let settled = self.follow_recording();
        self.load_samples();
        // 名前で尋ねられたら、その録音の結果だけを答える。まだ終わっていなければ、何も載せない。
        let take = match &named {
            Some(take) => self.recordings.result(take),
            None => self.recordings.newest(),
        };
        let take = take.cloned();
        done.map(|view| View {
            // 録り終えたものの行き先が決まったら、この答えにも出す。
            song_recording: self.performing.shown(),
            song_recorded: self.performing.last().cloned().map(Box::new),
            recording: self.recordings.shown(),
            take: take.map(Box::new),
            ..if settled || dropped {
                self.after(view)
            } else {
                view
            }
        })
        .map(|view| View {
            // やめたことは、やめさせた依頼の答えにも出る。
            job: view
                .job
                .map(|job| self.job().filter(|now| now.id == job.id).unwrap_or(job)),
            scan: view
                .scan
                .map(|scan| self.scan().filter(|now| now.id == scan.id).unwrap_or(scan)),
            read: view
                .read
                .filter(|read| read.state == JobState::Done || self.read().is_some()),
            export: view
                .export
                .filter(|job| job.state == JobState::Done || self.export().is_some()),
            ..view
        })
    }

    #[expect(clippy::too_many_lines, reason = "組ごとのファイルに分けるまで (#392)")]
    pub(crate) fn request(
        &mut self,
        request: &Request,
        pressed: Option<u64>,
    ) -> Result<View, Error> {
        if self.quitting && request.class() != RequestClass::Read {
            return Err(Error::Quitting);
        }
        if request.class() != RequestClass::Read {
            self.listen_to_performance();
        }
        let heard = self.before_request(request);
        let mut audio = None;
        let mut begun = Begun::Done(Box::default());
        let mut ask = |sound: &mut dyn Sound, ask, document: &Document| {
            sound
                .audio(ask, document)
                .map(|report| audio = Some(report))
        };
        match request {
            Request::Show => {}
            Request::JobStatus { job } => {
                let running = [
                    self.job(),
                    self.scan(),
                    self.read(),
                    self.export(),
                    self.searches.find(*job),
                ];
                if running.iter().flatten().all(|running| running.id != *job) {
                    let (job, work) = self.jobs.result(*job).ok_or(Error::NoSuchJob)??;
                    let view = self.passed(request, None, &work);
                    let job = Some(job);
                    return Ok(match job.as_ref().map(|job| job.kind) {
                        Some(JobKind::Scan) => View { scan: job, ..view },
                        Some(JobKind::Outline) => View { read: job, ..view },
                        Some(JobKind::Export) => View {
                            export: job,
                            ..view
                        },
                        _ => View { job, ..view },
                    });
                }
                if let Some(search) = self.searches.find(*job) {
                    let job = Some(search);
                    return Ok(View {
                        job,
                        ..self.passed(request, None, &AssetWork::default())
                    });
                }
            }
            Request::JobCancel { job } => {
                let (jobs, reads, searches) = (&mut self.jobs, &mut self.reads, &mut self.searches);
                let exports = &mut self.exports;
                if reads.cancel(jobs, *job)?
                    || searches.cancel(jobs, *job)?
                    || exports.cancel(jobs, *job)?
                {
                    return Ok(self.passed(request, None, &AssetWork::default()));
                }
                let running = self.jobs.running.as_mut();
                let running = running.filter(|running| job.is_none_or(|job| job == running.id));
                // 名前がなければ、並んで進んでいるほうは、やめない: 何をやめるのか、頼んだ人が知らないかもしれない。
                let scan = self.scans.running.as_mut();
                let scan = scan.filter(|going| *job == Some(going.id));
                let (job, stopping) = match (running, scan) {
                    (Some(running), _) => (running.id, running.stop(Stopped::Asked)),
                    (None, Some(going)) => (going.id, going.stop(Stopped::Asked)),
                    (None, None) => return Err(Error::NoSuchJob),
                };
                if !stopping {
                    return Err(Error::TooLateToCancel { job });
                }
            }
            Request::AssetVerify => {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                begun = self.verify(request)?;
            }
            Request::SampleOutline { asset, part } => {
                let project = self.document.session().project();
                let asset = project.asset(*asset)?;
                // 読み込んだ音は中身で引く。同じ中身の別のファイルが鳴っていても、使っていないファイルの絵は返さない。
                let used = project
                    .tracks
                    .iter()
                    .any(|track| track.sounds().any(|id| id == asset.id));
                let sound = self.document.samples().get(&asset.source).filter(|_| used);
                let sound = sound.ok_or(Error::NoOutline(asset.id))?;
                let named = (asset.id, asset.source.content);
                let outline = pictured(named, sound, *part)?;
                return Ok(View {
                    sample_outline: Some(Box::new(outline)),
                    ..self.passed(request, None, &AssetWork::default())
                });
            }
            Request::ClipDetail { track, scene } => {
                let (_, clip) = self.document.session().project().clip(*track, *scene)?;
                let detail = Box::new(clip.clone());
                return Ok(View {
                    clip_detail: Some(detail),
                    ..self.passed(request, None, &AssetWork::default())
                });
            }
            Request::LineDetail { track, target } => {
                let project = self.document.session().project();
                let (track, line) = project.song_line(*track, *target)?;
                let detail = Box::new(aoto_ipc::LineDetail {
                    track,
                    line: line.clone(),
                });
                return Ok(View {
                    line_detail: Some(detail),
                    ..self.passed(request, None, &AssetWork::default())
                });
            }
            Request::AssetUnused => {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                begun = self.unused(request, false)?;
            }
            Request::AssetPurge { expected } => {
                self.may_begin(*expected)?;
                begun = self.unused(request, true)?;
            }
            Request::AssetRestore { folder, expected } => {
                self.may_begin(*expected)?;
                begun = self.restore(request, folder.as_deref())?;
            }
            Request::AssetCollect { folder, expected } => {
                self.may_begin(*expected)?;
                begun = self.collect(request, folder)?;
            }
            Request::AssetImport {
                path,
                into,
                seen,
                expected,
            } => {
                self.may_begin(*expected)?;
                begun = self.import(request, path, into.as_ref(), seen.as_ref())?;
            }
            Request::AssetsImport { order, expected } => {
                self.may_begin(*expected)?;
                begun = self.import_several(request, order)?;
            }
            Request::Bounce { order, expected } => {
                self.may_begin(*expected)?;
                begun = self.bounce(request, order)?;
            }
            Request::ClipSlice { order, expected } => {
                self.document.expect(*expected)?;
                let report = self.slice(order)?;
                begun = Begun::Done(Box::new(AssetWork {
                    sliced: Some(Box::new(report)),
                    ..AssetWork::default()
                }));
            }
            Request::AssetLocate {
                asset,
                path,
                replace,
                expected,
            } => {
                self.may_begin(*expected)?;
                begun = self.locate(request, *asset, path, *replace)?;
            }
            Request::AudioStatus => ask(&mut *self.sound, AudioAsk::Status, &self.document)?,
            Request::AudioDevices => ask(&mut *self.sound, AudioAsk::Devices, &self.document)?,
            Request::Meters => ask(&mut *self.sound, AudioAsk::Meters, &self.document)?,
            Request::MeterReset => {
                ask(&mut *self.sound, AudioAsk::MeterReset, &self.document)?;
            }
            Request::MidiStatus => {
                let status = AudioAsk::Midi(MidiAsk::Status);
                ask(&mut *self.sound, status, &self.document)?;
            }
            Request::MidiSet { inputs, refused } => {
                without_precondition(refused)?;
                let set = AudioAsk::Midi(MidiAsk::Set(inputs));
                ask(&mut *self.sound, set, &self.document)?;
            }
            Request::MidiSend { bytes, refused } => {
                without_precondition(refused)?;
                let messages = aoto_ipc::midi_messages(bytes)?;
                let send = AudioAsk::Midi(MidiAsk::Send(&messages));
                ask(&mut *self.sound, send, &self.document)?;
            }
            Request::MidiLearn {
                target,
                only,
                expected,
            } => {
                self.document.expect(*expected)?;
                let project = self.document.session().project();
                let target = target
                    .map(|target| project.map_target(target))
                    .transpose()?;
                let learn = AudioAsk::Midi(MidiAsk::Learn {
                    target,
                    only: *only,
                });
                ask(&mut *self.sound, learn, &self.document)?;
            }
            Request::AudioSet { change, refused } => {
                without_precondition(refused)?;
                ask(&mut *self.sound, AudioAsk::Set(change), &self.document)?;
            }
            Request::AudioRestart { refused } => {
                without_precondition(refused)?;
                ask(&mut *self.sound, AudioAsk::Restart, &self.document)?;
            }
            Request::MonitorListen {
                listening,
                turn,
                expected,
            } => {
                self.document.expect(*expected)?;
                let listen = match (listening, expected.document, turn) {
                    (false, _, _) => AudioAsk::Quiet,
                    (true, Some(_), Some(turn)) => AudioAsk::Listen { turn: *turn },
                    (true, _, _) => return Err(AudioRefusal::stale_listen(None).into()),
                };
                ask(&mut *self.sound, listen, &self.document)?;
            }
            Request::SoundPlay { path, seen, over } => {
                if self.is_recording() {
                    return Err(AudioRefusal::recording().into());
                }
                let play = Play::new(&self.files, path, seen.as_ref());
                audio = Some(self.sound.play(play, *over, &self.document)?);
            }
            Request::ClipHear {
                track,
                scene,
                start,
                end,
                over,
                expected,
            } => {
                self.document.expect(*expected)?;
                if self.is_recording() {
                    return Err(AudioRefusal::recording().into());
                }
                let play = self.part_to_hear(*track, *scene, (*start, *end))?;
                audio = Some(self.sound.play(play, *over, &self.document)?);
            }
            Request::PadPlay {
                track,
                pad,
                velocity,
                expected,
            } => {
                self.document.expect(*expected)?;
                let hit = self.pad_to_hear(*track, *pad, *velocity)?;
                ask(&mut *self.sound, hit, &self.document)?;
            }
            Request::SoundStop => ask(&mut *self.sound, AudioAsk::Hush, &self.document)?,
            Request::SoundPlaySet { change } => {
                ask(&mut *self.sound, AudioAsk::Preview(*change), &self.document)?;
            }
            Request::Dispatch {
                command,
                expected,
                gesture,
            } => {
                let entry = Entry::Dispatch {
                    command: command.clone(),
                    gesture: gesture.clone(),
                };
                let since = self.change(*expected, entry, pressed)?;
                let touching = Touching::now(gesture.as_deref(), std::slice::from_ref(command));
                self.turn_knobs(touching, since);
                self.after_touching(touching, since, heard.as_ref());
            }
            Request::Batch {
                commands,
                expected,
                gesture,
            } => {
                let entry = Entry::Batch {
                    commands: commands.clone(),
                    gesture: gesture.clone(),
                };
                let since = self.change(*expected, entry, None)?;
                let touching = Touching::now(gesture.as_deref(), commands);
                self.turn_knobs(touching, since);
                self.after_touching(touching, since, heard.as_ref());
            }
            Request::Touch {
                gesture,
                grip,
                commands,
                moves,
                expected,
            } => {
                self.document.expect(*expected)?;
                self.check_moves(commands, moves)?;
                let since = if commands.is_empty() {
                    self.document.session().position()
                } else {
                    let entry = Entry::Batch {
                        commands: commands.clone(),
                        gesture: Some(gesture.clone()),
                    };
                    self.change(*expected, entry, None)?
                };
                let touching = Touching {
                    gesture: Some(gesture),
                    grip: *grip,
                    moves,
                    commands,
                };
                self.turn_knobs(touching, since);
                self.after_touching(touching, since, heard.as_ref());
            }
            Request::New { expected } => {
                self.document.expect(*expected)?;
                let replaced = self.document.id();
                self.document.reset();
                self.writer.drop_passes();
                self.forget_journal(replaced);
            }
            Request::Open { path, expected } => {
                self.document.expect(*expected)?;
                let replaced = self.document.id();
                self.document.open(path)?;
                self.writer.drop_passes();
                self.forget_journal(replaced);
            }
            Request::Save {
                path,
                overwrite,
                expected,
            } => {
                self.document.expect(*expected)?;
                let acknowledged = overwrite
                    .as_ref()
                    .map(|identity| Identity::from_parts(identity.bytes, &identity.sha256))
                    .transpose()?;
                match self.save(request, path.as_deref(), acknowledged) {
                    Ok(done) => begun = done,
                    Err(error) => return Err(self.applied_but_not_durable(error)),
                }
            }
            Request::Recover {
                journal,
                force,
                expected,
            } => {
                self.document.expect(*expected)?;
                begun = self.recover(request, *journal, *force)?;
            }
            Request::RecoveryDiscard { journal, expected } => {
                self.document.expect(*expected)?;
                if let Err(error) = self.discard(*journal) {
                    return Err(self.applied_but_not_durable(error));
                }
            }
            Request::RecordStart { slot, expected } => {
                self.document.expect(*expected)?;
                self.record(*slot)?;
            }
            Request::RecordStop { take, expected } => {
                self.document.expect(*expected)?;
                self.stop_recording(take.as_deref())?;
            }
            Request::SongRecordStart { expected } => {
                self.document.expect(*expected)?;
                self.start_performance()?;
            }
            Request::SongRecordStop { turn, expected } => {
                self.document.expect(*expected)?;
                self.performing.check(*turn)?;
                self.stop_performance(TakeEnd::Asked)?;
            }
            Request::SongRecordCancel { turn, expected } => {
                self.document.expect(*expected)?;
                self.performing.check(*turn)?;
                self.cancel_performance()?;
            }
            Request::TakeStatus { take } => {
                if !self.recordings.is_live(take) && self.recordings.result(take).is_none() {
                    return Err(Error::UnknownTake { take: take.clone() });
                }
            }
            Request::MidiRead { path } => {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                begun = self.read_midi(request, path, Commit::MidiRead, MidiWant::Listing)?;
            }
            Request::MidiExport { order } => {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                begun = self.write_midi(request, &order.out, &order.what)?;
            }
            Request::MidiImport { order, expected } => {
                self.may_begin(*expected)?;
                let project = self.document.session().project();
                let (track, scene) = project.empty_note_slot(order.track, order.scene)?;
                let commit = Commit::MidiImport(track, scene);
                let want = MidiWant::Clip(order.from, order.channel);
                begun = self.read_midi(request, &order.path, commit, want)?;
            }
            Request::TakeList => {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                let takes = self.takes()?;
                begun = self.begin(request, Commit::ListTakes, Plan::ListTakes { takes })?;
            }
            Request::TakeRecover {
                take,
                slot,
                expected,
            } => {
                self.may_begin(*expected)?;
                if self.recordings.is_live(take) {
                    return Err(Error::TakeInUse { take: take.clone() });
                }
                begun = self.put(take, *slot)?;
            }
            Request::TakeDiscard { take, expected } => {
                self.document.expect(*expected)?;
                if let Err(error) = self.discard_take(take) {
                    return Err(self.applied_but_not_durable(error));
                }
            }
            Request::PresetList => {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                begun = self.shelve(request, |_| Ok(Act::List))?;
            }
            Request::PresetSave {
                name,
                track,
                device,
                rack,
                overwrite,
                expected,
            } => {
                self.may_begin(*expected)?;
                let part = match (*device, *rack) {
                    (None, None) => Part::Chain,
                    (Some(device), None) => Part::Device(device),
                    (None, Some(rack)) => Part::Rack(rack),
                    (Some(_), Some(_)) => return Err(Error::OnePart),
                };
                let act = |app: &Self| {
                    let project = app.document.session().project();
                    let (preset, left_out) = presets::snapshot(project, *track, part)?;
                    Ok(Act::Save {
                        name: PresetName::new(name)?,
                        overwrite: overwrite.as_ref().map(|seen| seen.0.as_str().into()),
                        from: (!preset.sounds().is_empty()).then(|| app.assets_of()),
                        preset: Box::new(preset),
                        left_out,
                    })
                };
                begun = self.shelve(request, act)?;
            }
            Request::PresetLoad {
                name,
                track,
                position,
                replaces,
                replaces_rack,
                chain,
                expected,
            } => {
                self.may_begin(*expected)?;
                let project = self.document.session().project();
                let spot = Spot::find(
                    project,
                    *track,
                    *position,
                    (*replaces, *replaces_rack),
                    *chain,
                )?;
                begun = self.load_preset(request, name, spot)?;
            }
            Request::PresetRename {
                from,
                seen,
                to,
                expected,
            } => {
                self.may_begin(*expected)?;
                let act = |_: &Self| {
                    let (from, to) = (PresetName::new(from)?, PresetName::new(to)?);
                    let seen = seen.0.as_str().into();
                    Ok(Act::Rename { from, seen, to })
                };
                begun = self.shelve(request, act)?;
            }
            Request::PresetDelete {
                name,
                seen,
                expected,
            } => {
                self.may_begin(*expected)?;
                let act = |_: &Self| {
                    let name = PresetName::new(name)?;
                    let seen = seen.0.as_str().into();
                    Ok(Act::Delete { name, seen })
                };
                begun = self.shelve(request, act)?;
            }
            Request::LibrarySet { folder, expected } => {
                self.may_begin(*expected)?;
                begun = self.shelve(request, |_| Ok(Act::Choose(folder.clone())))?;
            }
            Request::SoundFolders => {
                begun = self.search(request, Seek::Folders)?;
            }
            Request::SoundSearch {
                query,
                limit,
                after,
            } => {
                let query = sounds::query(query, *limit, after.as_ref());
                begun = self.search(request, Seek::Sounds(query))?;
            }
            Request::SoundOutline { path, seen } => {
                begun = self.outline(request, path, seen)?;
            }
            Request::Export { order } => {
                begun = self.start_export(request, order)?;
            }
            Request::SoundFolderRemove { path, expected } => {
                self.may_begin(*expected)?;
                let home = self.sounds.clone().map_err(Error::NoSounds)?;
                let path = path.clone();
                begun = self.begin(request, Commit::Sounds, Plan::Sounds { home, path })?;
            }
            Request::SoundFolderAdd { path, expected } => {
                begun = self.look(request, *expected, Look::Add(path.clone()))?;
            }
            Request::SoundScan { expected } => {
                begun = self.look(request, *expected, Look::Scan)?;
            }
            // 終えてよいかを決めるだけ。プロセスを終えるのは、通ったのを見たアプリ本体 (窓を持つ側)。
            Request::Quit { discard, expected } => {
                self.document.expect(*expected)?;
                if self.dirty() && !*discard {
                    return Err(Error::UnsavedChanges);
                }
                self.writer.drop_passes();
                // 通った依頼は、作業の終わり: 保存してあるか、捨てると決めた。記録を残すと、次の起動が、
                // 捨てたはずの作業を「前の起動が残した作業」として並べる。
                self.forget_journal(self.document.id());
                self.quitting = true;
                // 答えを書き終えて本当に終わるまでのあいだにも、何も鳴り始めない。
                self.sound.hush();
            }
        }
        // ここへ来るのは、依頼が通ったときだけ。
        Ok(match begun {
            Begun::Done(work) => self.passed(request, audio, &work),
            // 始めただけ。何も変わっていない。
            Begun::Started(job) => View {
                started: Some(job),
                ..self.view()
            },
        })
    }

    /// 依頼が通った (仕事なら、確定した) あとにすることと、その答え。
    pub(crate) fn passed(
        &mut self,
        request: &Request,
        audio: Option<AudioReport>,
        work: &AssetWork,
    ) -> View {
        self.hold_assets();
        if !matches!(request.class(), RequestClass::Read | RequestClass::Check) {
            self.sequence = self.sequence.saturating_add(1);
        }
        if may_mend_samples(request) {
            self.library.retry();
        }
        self.lend_samples();
        if reaches_the_sound(request) {
            self.sound.publish(&self.document);
        }
        View {
            audio,
            left_behind: work.left_behind.clone(),
            imported: work.imported,
            imported_together: work.imported_together.clone(),
            asset_report: work.report.clone(),
            result_of: work.of.clone(),
            takes: work.takes.clone(),
            presets: work.presets.clone(),
            sounds: work.sounds.clone(),
            exported: work.exported.clone(),
            bounced: work.bounced.clone(),
            sliced: work.sliced.clone(),
            midi_listing: work.midi_listing.clone(),
            midi_placed: work.midi_placed.clone(),
            midi_written: work.midi_written.clone(),
            ..self.view()
        }
    }
}

/// 通った依頼のあと、音を鳴らす側へいまの文書を渡すか。
///
/// 渡すのは、プロジェクト・再生の状態・世代のどれかが変わりうる依頼。迷ったら渡す
/// (渡しすぎは同じものをもう 1 度渡すだけだが、渡し忘れると、画面と違うものが鳴る)。
#[deny(
    clippy::wildcard_enum_match_arm,
    clippy::match_wildcard_for_single_variants,
    reason = "Request に variant を足したら、音を鳴らす側へ渡すかどうかをここで選ぶ (「それ以外」の腕を書かない)"
)]
fn reaches_the_sound(request: &Request) -> bool {
    match request {
        // 切れ目を尋ねるだけ。
        Request::ClipSlice { order, .. } if order.dry_run => false,
        // 読むだけ。保存も、前の起動の記録を捨てるのも、鳴らすものを変えない。
        // 音声の依頼は、文書を変えない: 流れを開き直したときは、音を鳴らす側が、受け取った文書を自分で鳴らす。
        // 終える依頼は、文書を変えない (鳴っているものは、プロセスが終わるときに止まる)。
        // 仕事になる依頼は、確定したときに、その依頼として渡す。
        Request::Show
        | Request::JobStatus { .. }
        | Request::JobCancel { .. }
        | Request::AssetVerify
        | Request::AssetUnused
        | Request::SampleOutline { .. }
        | Request::ClipDetail { .. }
        | Request::LineDetail { .. }
        | Request::AssetPurge { .. }
        | Request::AssetRestore { .. }
        | Request::AssetCollect { .. }
        | Request::Save { .. }
        | Request::Quit { .. }
        | Request::RecoveryDiscard { .. }
        | Request::AudioStatus
        | Request::AudioDevices
        | Request::Meters
        | Request::AudioSet { .. }
        | Request::AudioRestart { .. }
        | Request::MidiStatus
        | Request::MidiSet { .. }
        | Request::MidiSend { .. }
        | Request::MidiLearn { .. }
        | Request::PadPlay { .. }
        | Request::ClipHear { .. }
        | Request::MonitorListen { .. }
        | Request::SoundPlay { .. }
        | Request::SoundStop | Request::MeterReset
        | Request::SoundPlaySet { .. }
        | Request::RecordStart { .. }
        | Request::RecordStop { .. }
        // 並べたときは、自分で渡す。
        | Request::SongRecordStart { .. }
        | Request::SongRecordStop { .. }
        | Request::SongRecordCancel { .. }
        | Request::TakeStatus { .. }
        | Request::TakeList
        | Request::MidiRead { .. }
        | Request::MidiExport { .. }
        | Request::TakeDiscard { .. }
        | Request::PresetList
        | Request::PresetSave { .. }
        | Request::PresetRename { .. }
        | Request::PresetDelete { .. }
        | Request::LibrarySet { .. }
        | Request::SoundFolders
        | Request::SoundFolderAdd { .. }
        | Request::SoundFolderRemove { .. }
        | Request::SoundScan { .. }
        | Request::SoundSearch { .. }
        | Request::SoundOutline { .. }
        | Request::Export { .. } => false,
        // 編集・Undo・Redo はプロジェクトを、再生のコマンドは再生の状態を変える。
        // バッチは、中のコマンドがいくつあっても 1 つの依頼なので、渡すのも 1 度。
        // 新規と開く、取り戻すは、別のプロジェクトに替わり、再生が止まり、世代が進む。
        Request::Dispatch { .. }
        | Request::Batch { .. }
        | Request::Touch { .. }
        | Request::AssetImport { .. }
        | Request::AssetsImport { .. }
        | Request::MidiImport { .. }
        | Request::Bounce { .. }
        | Request::ClipSlice { .. }
        | Request::AssetLocate { .. }
        | Request::TakeRecover { .. }
        | Request::PresetLoad { .. }
        | Request::New { .. }
        | Request::Open { .. }
        | Request::Recover { .. } => true,
    }
}

/// 通った依頼が、読めなかった音を読めるようにしたかもしれないか。ファイルの長さが変わらない直し方は、見ただけでは分からない
/// ので、ここで読み直す (`asset-verify` は、直したと言うための依頼にもなる)。
fn may_mend_samples(request: &Request) -> bool {
    matches!(
        request,
        Request::AssetVerify
            | Request::AssetImport { .. }
            | Request::AssetsImport { .. }
            | Request::Bounce { .. }
            | Request::AssetLocate { .. }
            | Request::AssetCollect { .. }
            | Request::AssetRestore { .. }
            | Request::PresetLoad { .. }
            | Request::New { .. }
            | Request::Open { .. }
            | Request::Recover { .. }
    )
}

/// 音声の依頼に、文書の前提が付いていないことを確かめる。付いていたら、断る: 音声の設定は文書の外にあるので、
/// 前提にできない。読み飛ばすと、頼んだ側は「見ていた文書のときだけ」のつもりで、いつでも実行される。
fn without_precondition(expected: &aoto_ipc::Expected) -> Result<(), Error> {
    if *expected == aoto_ipc::Expected::NOTHING {
        Ok(())
    } else {
        Err(Error::Audio(AudioRefusal::precondition()))
    }
}
