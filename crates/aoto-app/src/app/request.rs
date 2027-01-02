//! 依頼を 1 つ実行する、ただ 1 つの入口。

use crate::ahead::{Ahead, Fetched, Found};
use crate::jobs::Commit;
use crate::later::Later;
use crate::midi_files::MidiWant;
use crate::order::Asked;
use crate::presets::{Act, Spot};
use crate::reads::ReadFor;
use crate::recovery::Gate;
use crate::sounds::{Look, Seek};
use crate::writing::Touching;
use crate::{sounds, App, AssetWork, AudioAsk, Begun, Error, MidiAsk, Order, Withheld};
use aoto_core::TakeEnd;
use aoto_ipc::{AudioRefusal, AudioReport, Expected, Heard, JobState, Request, RequestClass, View};
use std::sync::Arc;

#[cfg(doc)]
use crate::Finished;

/// 依頼 1 つを、することへ渡したあとの答え方。
pub(crate) enum Reply {
    /// 済んだ。答えは、いまの状態だけ。
    Done,
    /// 音を鳴らす側の答え。
    Audio(Box<AudioReport>),
    /// 仕事を始めたか、続けて終わらせた。
    Work(Begun),
    /// もう作った答え。
    Answer(Box<View>),
}

impl From<()> for Reply {
    fn from((): ()) -> Self {
        Self::Done
    }
}

impl From<AudioReport> for Reply {
    fn from(report: AudioReport) -> Self {
        Self::Audio(Box::new(report))
    }
}

impl From<Begun> for Reply {
    fn from(begun: Begun) -> Self {
        Self::Work(begun)
    }
}

impl From<View> for Reply {
    fn from(view: View) -> Self {
        Self::Answer(Box::new(view))
    }
}

/// 依頼の表。1 行が 1 つの依頼で、`variant(項目) 前提 => すること`。書き忘れた variant は、コンパイラが言う。
///
/// 前提は、何かをする前に確かめる: `begins` は、仕事を始めてよく、文書が見ていたものと同じか。`expects` は、文書だけ。
/// `refuses` は、前提の付けられない依頼に、付いていないか。書いていない行は、することの中で確かめるか、文書によらない。
macro_rules! table {
    ($app:ident, $request:ident, {
        $( $variant:ident($($field:ident),*) $($check:ident $expected:expr)? => $does:expr, )*
    }) => {
        match $request {
            $( Request::$variant { $($field),* } => {
                $( table!($check $app $expected); )?
                Ok(Reply::from($does))
            } )*
        }
    };
    (begins $app:ident $expected:expr) => { $app.may_begin(*$expected)? };
    (expects $app:ident $expected:expr) => { $app.document.expect(*$expected)? };
    (refuses $app:ident $expected:expr) => { without_precondition($expected)? };
}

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
    ///
    /// 答えは、すぐに言ってよい: 通った編集は、もう記録にある。そのために、記録の頭 (文書のまるごと) が要れば、この中で書く。
    /// 使っている音声ファイルも、この中で見る。錠の中で長く待ちたくなければ [`App::execute_apart`]。
    pub fn execute<'r>(&mut self, order: impl Into<Order<'r>>) -> Result<View, Error> {
        self.asked(true);
        let done = self.carry(order.into().0);
        self.answered(false);
        let later = self.later(&done);
        Withheld::new(done, None, later, std::mem::take(&mut self.leaving)).wait()
    }

    /// [`App::execute`] と同じ。ただし、記録の頭は錠の外で書き ([`App::with_journalist`])、書き終えるまで言えない答えは、
    /// 言えるまで取り出せない ([`Withheld::wait`])。音声ファイルを見るのも、取り出すとき。アプリ本体が使う。
    pub fn execute_apart<'r>(
        &mut self,
        order: impl Into<Order<'r>>,
    ) -> Withheld<Result<View, Error>> {
        let asked = order.into().0;
        // ほかの依頼がした編集の結果を言う依頼は、その編集と同じだけ待つ。
        let tells = matches!(
            asked,
            Asked::Request(
                Request::JobStatus { .. } | Request::JobCancel { .. } | Request::TakeStatus { .. }
            )
        );
        self.asked(false);
        let done = self.carry(asked);
        let gate = self.answered(tells);
        let later = self.later(&done);
        Withheld::new(done, gate, later, std::mem::take(&mut self.leaving))
    }

    /// [`App::execute_apart`] と同じ。ただし、だれも答えを待っていない依頼 (割り当てたつまみ) のためのもの: 通ったら、答えは、
    /// 知らせ ([`App::news`]) になる。
    pub(crate) fn execute_as_news<'r>(
        &mut self,
        order: impl Into<Order<'r>>,
    ) -> Result<Withheld<View>, Error> {
        self.asked(false);
        let done = self.carry(order.into().0);
        self.answered(false);
        self.picture = None;
        Ok(self.news(done?))
    }

    /// 答え `done` の、錠を放してからする仕上げ。断りには、ない。
    fn later(&mut self, done: &Result<View, Error>) -> Option<Later> {
        let picture = self.picture.take();
        // 断った答えでも、行き先は替わっていることがある (置き換えは済んだが、書き出しを確かめられなかった保存)。
        self.hold_assets();
        done.as_ref().ok()?;
        Some(Later {
            look: self.assets_to_look_at(),
            picture,
        })
    }

    fn asked(&mut self, at_once: bool) {
        self.files.asked(at_once);
        if let Ok(recovery) = &mut self.recovery {
            recovery.asked(at_once);
        }
    }

    fn answered(&mut self, tells: bool) -> Option<Arc<Gate>> {
        let recovery = self.recovery.as_mut().ok();
        recovery.and_then(|recovery| recovery.done(tells))
    }

    fn carry(&mut self, asked: Asked<'_>) -> Result<View, Error> {
        let named = match &asked {
            Asked::Request(Request::TakeStatus { take }) => Some(take.clone()),
            _ => None,
        };
        let done = match asked {
            // 読んでおいたものがなければ、ここで読む。錠を持つアプリ本体では読まず、要る依頼は断る ([`Error::Overtaken`])。
            Asked::Request(request) => {
                let here = self.files.here().is_some();
                let ahead = here.then(|| self.ahead(request)).flatten();
                let fetched = ahead.map(Ahead::read);
                self.request(request, None, fetched)
            }
            Asked::Fetched(request, fetched) => self.request(request, None, Some(*fetched)),
            Asked::Pressed(request, at) => self.request(request, Some(at), None),
            Asked::Finished(finished) => self.finish(*finished),
            Asked::Scanned(scanned) => self.scanned(scanned),
            Asked::Searched(searched) => self.searched(searched),
            Asked::Read(done) => self.read_done(done),
            Asked::Exported(done) => self.exported(done),
            Asked::Stored(stored) => self.stored(*stored),
            Asked::Recorded(recorded) => Ok(self.recorded(*recorded)),
        };
        let dropped = self.drop_lost_performance() | self.drop_lost_notes();
        self.stop_if_overtaken();
        let settled = self.follow_recording();
        self.load_samples(true);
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
            note_recording: self.notes.shown(),
            note_recorded: self.notes.last().cloned().map(Box::new),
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
            saving: self.saving(),
            ..view
        })
    }

    fn request(
        &mut self,
        request: &Request,
        pressed: Option<u64>,
        mut fetched: Option<Fetched>,
    ) -> Result<View, Error> {
        let folder = fetched.as_mut().and_then(|own| own.folder.take());
        let opened = fetched.iter().flat_map(|own| own.found.opened());
        self.leaving.extend(opened);
        let ready = match &fetched {
            Some(own) => self.not_overtaken(own),
            None => Ok(()),
        };
        let found = fetched.map(|own| own.found);
        let done = ready.and_then(|()| self.reply(request, pressed, found));
        self.adopt(folder, done.is_ok());
        // ここへ来るのは、依頼が通ったときだけ。
        Ok(match done? {
            Reply::Done => self.passed(request, None, &AssetWork::default()),
            Reply::Audio(report) => self.passed(request, Some(*report), &AssetWork::default()),
            Reply::Work(Begun::Done(work)) => self.passed(request, None, &work),
            // 始めただけ。何も変わっていない。
            Reply::Work(Begun::Started(job)) => View {
                started: Some(job),
                ..self.bare_view()
            },
            Reply::Answer(view) => *view,
        })
    }

    /// 依頼を実行する。`found` は、そのために読んでおいたもの。
    fn reply(
        &mut self,
        request: &Request,
        pressed: Option<u64>,
        found: Option<Found>,
    ) -> Result<Reply, Error> {
        if self.quitting && request.class() != RequestClass::Read {
            return Err(Error::Quitting);
        }
        if request.class() != RequestClass::Read {
            self.listen_to_performance();
            self.listen_to_notes();
        }
        let heard = self.before_request(request);
        self.carry_out(request, pressed, heard.as_ref(), found)
    }

    /// 依頼を、することへ渡す。
    fn carry_out(
        &mut self,
        request: &Request,
        pressed: Option<u64>,
        heard: Option<&Heard>,
        found: Option<Found>,
    ) -> Result<Reply, Error> {
        const NOTHING: Expected = Expected::NOTHING;
        table!(self, request, {
            Show() => (),
            JobStatus(job) => self.job_status(request, *job)?,
            JobCancel(job) => self.job_cancel(*job)?,
            AssetVerify() begins &NOTHING => self.verify(request)?,
            SampleOutline(asset, part) => self.sample_outline(request, *asset, *part)?,
            TableOutline(asset) => self.table_outline(request, *asset)?,
            ClipTempo(track, scene) => self.clip_tempo(request, *track, *scene)?,
            ClipDetail(track, scene) => self.clip_detail(request, *track, *scene)?,
            LineDetail(track, target) => self.line_detail(request, *track, *target)?,
            AssetUnused() begins &NOTHING => self.unused(request, false)?,
            AssetPurge(expected) begins expected => self.unused(request, true)?,
            AssetRestore(folder, expected) begins expected => self.restore(request, folder.as_deref())?,
            AssetCollect(folder, expected) begins expected => self.collect(request, folder)?,
            AssetImport(path, into, seen, expected) begins expected => self.import(request, path, into.as_ref(), seen.as_ref())?,
            AssetsImport(order, expected) begins expected => self.import_several(request, order)?,
            Bounce(order, expected) begins expected => self.bounce(request, order)?,
            TableCut(order, expected) begins expected => self.cut_table(request, order)?,
            ClipSlice(order, expected) expects expected => self.clip_slice(order)?,
            AssetLocate(asset, path, replace, expected) begins expected => self.locate(request, *asset, path, *replace)?,
            AudioStatus() => self.ask(AudioAsk::Status)?,
            AudioDevices() => self.ask(AudioAsk::Devices)?,
            Meters() => self.ask(AudioAsk::Meters)?,
            MeterReset() => self.ask(AudioAsk::MeterReset)?,
            MidiStatus() => self.ask(AudioAsk::Midi(MidiAsk::Status))?,
            MidiSet(inputs, refused) refuses refused => self.ask(AudioAsk::Midi(MidiAsk::Set(inputs)))?,
            MidiSend(bytes, refused) refuses refused => self.ask(AudioAsk::Midi(MidiAsk::Send(&aoto_ipc::midi_messages(bytes)?)))?,
            MidiLearn(target, only, expected) expects expected => self.midi_learn(*target, *only)?,
            AudioSet(change, refused) refuses refused => self.ask(AudioAsk::Set(change))?,
            AudioRestart(refused) refuses refused => self.ask(AudioAsk::Restart)?,
            MonitorListen(listening, turn, expected) expects expected => self.monitor_listen(*listening, *turn, expected)?,
            SoundPlay(path, seen, over) => self.sound_play(path, seen.as_ref(), *over)?,
            ClipHear(track, scene, start, end, over, expected) expects expected => self.clip_hear(*track, *scene, (*start, *end), *over)?,
            PadPlay(track, pad, velocity, expected) expects expected => self.ask(self.pad_to_hear(*track, *pad, *velocity)?)?,
            SoundStop() => self.ask(AudioAsk::Hush)?,
            SoundPlaySet(change) => self.ask(AudioAsk::Preview(*change))?,
            Dispatch(command, expected, gesture) => self.dispatch((command, gesture.as_deref()), *expected, pressed, heard)?,
            Batch(commands, expected, gesture) => self.batch((commands, gesture.as_deref()), *expected, heard)?,
            Touch(gesture, grip, commands, moves, expected) expects expected => {
                self.touch(Touching { gesture: Some(gesture), grip: *grip, moves, commands }, *expected, heard)?;
            },
            New(expected) expects expected => self.start_afresh(),
            Open(path, expected) expects expected => self.open(path, found)?,
            Save(path, overwrite, expected) expects expected => self.save_as(request, path.as_deref(), overwrite.as_ref(), found)?,
            Recover(journal, force, expected) expects expected => self.recover(request, *journal, *force, found)?,
            RecoveryDiscard(journal, expected) expects expected => self.discard(*journal).map_err(|error| self.applied_but_not_durable(error))?,
            RecordStart(slot, quantize, expected) expects expected => self.record(*slot, *quantize)?,
            RecordStop(take, expected) expects expected => self.stop_recording(take.as_deref())?,
            SongRecordStart(expected) expects expected => self.start_performance()?,
            SongRecordStop(turn, expected) expects expected => {
                self.performing.check(*turn)?;
                self.stop_performance(TakeEnd::Asked)?;
            },
            SongRecordCancel(turn, expected) expects expected => {
                self.performing.check(*turn)?;
                self.cancel_performance()?;
            },
            TakeStatus(take) => self.take_status(take)?,
            MidiRead(path) begins &NOTHING => self.read_midi(request, path, Commit::MidiRead, MidiWant::Listing)?,
            MidiExport(order) begins &NOTHING => self.write_midi(request, &order.out, &order.what, found)?,
            MidiImport(order, expected) begins expected => self.midi_import(request, order)?,
            TakeList() begins &NOTHING => self.take_list(request)?,
            TakeRecover(take, slot, lap, expected) begins expected => self.take_recover(take, *slot, *lap)?,
            TakeDiscard(take, expected) expects expected => self.discard_take(take).map_err(|error| self.applied_but_not_durable(error))?,
            PresetList() begins &NOTHING => self.shelve(request, |_| Ok(Act::List))?,
            PresetSave(name, track, device, rack, overwrite, expected) begins expected => {
                self.preset_save(request, name, *track, (*device, *rack), overwrite.as_ref())?
            },
            PresetLoad(name, track, position, replaces, replaces_rack, chain, expected) begins expected => {
                let project = self.document.session().project();
                let spot = Spot::find(project, *track, *position, (*replaces, *replaces_rack), *chain)?;
                self.load_preset(request, name, spot)?
            },
            PresetRename(from, seen, to, expected) begins expected => self.preset_rename(request, from, seen, to)?,
            PresetDelete(name, seen, expected) begins expected => self.preset_delete(request, name, seen)?,
            LibrarySet(folder, expected) begins expected => self.shelve(request, |_| Ok(Act::Choose(folder.clone())))?,
            SoundFolders() => self.search(request, Seek::Folders)?,
            SoundSearch(query, limit, after) => self.search(request, Seek::Sounds(sounds::query(query, *limit, after.as_ref())))?,
            SoundOutline(path, seen) => self.read_sound(request, path, seen, ReadFor::Outline)?,
            SoundTempo(path, seen) => self.read_sound(request, path, seen, ReadFor::Tempo)?,
            Export(order) => self.start_export(request, order, found)?,
            SoundFolderRemove(path, expected) begins expected => self.sound_folder_remove(request, path)?,
            SoundFolderAdd(path, expected) => self.look(request, *expected, Look::Add(path.clone()))?,
            SoundScan(expected) => self.look(request, *expected, Look::Scan)?,
            Keys() => self.keys_shown()?,
            KeysSet(operation, keys, take, expected) expects expected => self.keys_set(operation, keys, *take)?,
            KeysReset(operation, take, expected) expects expected => self.keys_reset(operation.as_deref(), *take)?,
            Quit(discard, expected) expects expected => self.quit(*discard)?,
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
            self.sound.publish(&mut self.document, &mut self.notes);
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
            clip_tempo: work.clip_tempo.clone(),
            keys: work.keys.clone(),
            exported: work.exported.clone(),
            bounced: work.bounced.clone(),
            sliced: work.sliced.clone(),
            table_cut: work.table_cut.clone(),
            midi_listing: work.midi_listing.clone(),
            midi_placed: work.midi_placed.clone(),
            midi_written: work.midi_written.clone(),
            ..self.bare_view()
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
        Request::TableCut { order, .. } if order.dry_run => false,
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
        | Request::TableOutline { .. }
        | Request::ClipDetail { .. } | Request::ClipTempo { .. }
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
        | Request::SoundOutline { .. } | Request::SoundTempo { .. } | Request::Keys | Request::KeysSet { .. } | Request::KeysReset { .. }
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
        | Request::TableCut { .. }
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
            | Request::TableCut { .. }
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
