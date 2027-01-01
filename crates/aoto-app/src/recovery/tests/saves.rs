//! 保存のどの操作の途中で落ちても (プロセスだけでも、電源でも)、次の起動で `recover` を頼めば、断られずに、答えた編集がすべて戻る。
//!
//! 記録を自分で読まずに、残ったものだけを置いたフォルダから、アプリを起動して頼む: 記録は読めても、`recover` が
//! 「ファイルが変わっている」と断ることがある。

use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;

use super::*;

/// すること 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    New,
    Edit,
    /// 続いているジェスチャーの編集。
    Drag,
    Undo,
    Save,
    SaveElsewhere,
    /// 始めた保存を書く (錠の外)。
    Write,
    /// 書いた保存を、アプリに渡す。
    Settle,
    Flush,
    /// ほかのソフトが、曲のファイルを書き換える。
    Foreign,
}

/// ジェスチャーを終えた、保存される形。ファイルにあるのは、いつもこの形。
fn settled_form(session: &Session) -> String {
    let mut own = session.clone();
    let ended: Result<(), ()> = own.end_gesture_with(|_| Ok(()));
    ended.expect("ended");
    saved_form(&own)
}

fn file_form(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let session = aoto_file::format::decode(&text).ok()?;
    Some(saved_form(&session))
}

const fn save_to(path: Option<PathBuf>) -> Request {
    Request::Save {
        path,
        overwrite: None,
        expected: Expected::NOTHING,
    }
}

/// 落ちたあとに残ったものと、戻るはずのもの。
pub(super) struct Wreck {
    dir: Folder,
    states: Vec<String>,
    /// 書き出しを確かめられなかった保存が、あったかもしれないか。
    shaky: bool,
    /// もう起動してみた、残りもの。違う操作の途中で落ちても、残るものは同じことが多い。
    known: Vec<(Contents, Result<usize, String>)>,
}

impl Rig {
    pub(super) fn wreck(self, shaky: bool) -> Wreck {
        let Self { dir, states, .. } = self;
        Wreck {
            dir,
            states,
            shaky,
            known: Vec::new(),
        }
    }

    fn act(&mut self, act: Act) {
        let projects = self.dir.0.join("projects");
        let request = match act {
            Act::New => Request::New {
                expected: Expected::NOTHING,
            },
            Act::Edit => self.tempo(),
            Act::Drag => {
                let mut request = self.tempo();
                if let Request::Dispatch { gesture, .. } = &mut request {
                    *gesture = Some("drag".to_owned());
                }
                request
            }
            Act::Undo => Request::dispatch(Command::Undo),
            Act::Save => save_to(None),
            Act::SaveElsewhere => save_to(Some(projects.join("other.aoto"))),
            Act::Flush => return self.app.flush(),
            Act::Write => return self.write_the_save(),
            Act::Settle => {
                while let Some(stored) = self.stored.pop_front() {
                    let _ = self.app.execute(stored);
                }
                return;
            }
            Act::Foreign => {
                let mut other = Session::demo();
                let edit = Command::TempoSet { bpm: 33.0 };
                other.dispatch(&edit).expect("an edit");
                let song = projects.join("song.aoto");
                return std::fs::write(song, saved_form(&other)).expect("the other writer");
            }
        };
        let done = self.app.execute(&request);
        let state = self.now();
        if done.is_ok_and(|view| view.protection == Protection::Protected) {
            self.disk.answered(state);
        }
    }
}

impl Wreck {
    /// `left` だけを置く。フォルダは同じ場所: 記録は、曲を場所で指す。
    fn put(&self, left: &Contents) {
        for folder in ["projects", "recovery"] {
            let folder = self.dir.0.join(folder);
            for own in std::fs::read_dir(&folder).expect("list") {
                let own = own.expect("entry").path();
                if own.is_file() {
                    std::fs::remove_file(own).expect("clear");
                }
            }
        }
        for ((folder, name), bytes) in left {
            let own = self.dir.0.join(folder).join(name);
            std::fs::write(&own, bytes).expect("put back");
            let private = std::fs::Permissions::from_mode(0o600);
            std::fs::set_permissions(own, private).expect("private");
        }
    }

    fn place(&self, form: &str) -> Option<usize> {
        self.states.iter().rposition(|own| own == form)
    }

    /// `left` から起動して、戻す。返すのは、戻った状態の番号。
    fn come_back(&self, left: &Contents) -> Result<usize, String> {
        self.put(left);
        let recovery = self.dir.0.join("recovery");
        // 装置に届くのを、待たない。
        let mut app =
            App::with_recovery_on(Session::default(), &recovery, Mortal::default(), |_| {});
        let mut best = None;
        for name in ["song.aoto", "other.aoto"] {
            let form = file_form(&self.dir.0.join("projects").join(name));
            best = best.max(form.and_then(|own| self.place(&own)));
        }
        let listed = app.view().recovery;
        let Some(own) = listed.first() else {
            return best.ok_or_else(|| "nothing is left".to_owned());
        };
        let ours = own.path.as_deref().is_none_or(|path| {
            let form = file_form(Path::new(path));
            form.is_none_or(|own| self.place(&own).is_some())
        });
        let recover = |force| Request::Recover {
            journal: own.journal,
            force,
            expected: Expected::NOTHING,
        };
        let done = app.execute(&recover(false));
        match (&done, ours) {
            (Err(error), true) => return Err(error.to_string()),
            (Ok(_), false) => return Err("a file of somebody else was taken for ours".to_owned()),
            (Err(_), false) => drop(app.execute(&recover(true)).map_err(|own| own.to_string())?),
            (Ok(_), true) => {}
        }
        let session = app.document().session();
        let place = self.place(&saved_form(session));
        let place = place.ok_or("what came back is none of the states")?;
        // 「保存してある」と言うのは、ファイルがちょうどその状態のときだけ。
        if let Some(path) = app.document().path().map(Path::to_owned) {
            let file = file_form(&path);
            let same = file.as_ref() == Some(&settled_form(session));
            let project = |form: &str| {
                let session = aoto_file::format::decode(form).expect("a form");
                session.project().clone()
            };
            // 取り消して保存したところに戻れば、履歴は違っても、保存してある。
            let holds = file.is_some_and(|own| project(&own) == *session.project());
            let dirty = app.document().dirty();
            // 書き出しを確かめられなかった保存のあとは、同じでも「変更あり」。
            if !dirty && !holds || dirty && same && !self.shaky {
                return Err(format!("dirty is {dirty}, but same is {same}"));
            }
            let edit = Request::dispatch(Command::TempoSet { bpm: 222.0 });
            let view = app.execute(&edit).map_err(|own| own.to_string())?;
            if !view.dirty {
                return Err("an edit after the recovery is said to be saved".to_owned());
            }
            if ours {
                app.execute(&save()).map_err(|own| own.to_string())?;
            }
        }
        Ok(place.max(best.unwrap_or(0)))
    }

    /// 落ちたあとに、答えたものが戻るか。
    pub(super) fn check(&mut self, crash: &Crash) -> Result<(), String> {
        let unsynced = usize::try_from(SYNC_EVERY).unwrap() - 1;
        for (how, left, lost) in [
            ("process", &crash.process, 0),
            ("power", &crash.power, unsynced),
        ] {
            let known = self.known.iter().find(|own| own.0 == *left);
            let known = known.map(|own| own.1.clone());
            let kept = known.unwrap_or_else(|| {
                let kept = self.come_back(left);
                self.known.push((left.clone(), kept.clone()));
                kept
            });
            let kept = kept.map_err(|problem| format!("{how}: {problem}"))?;
            if kept + lost < crash.answered {
                let answered = crash.answered;
                return Err(format!("{how}: {answered} was answered, {kept} came back"));
            }
        }
        Ok(())
    }
}

/// どの台本の操作も、これより少ない。
const MOST: usize = 200;

/// `before` をしたあと、`acts` のあいだの、すべての操作の途中で落ちる。`fails` なら、その前のどれか 1 つの操作も失敗する。
fn at_every_operation(limit: Option<u64>, before: &[Act], acts: &[Act], fails: bool) {
    at_every_operation_of(Rig::new, limit, before, acts, fails);
}

/// [`at_every_operation`]。保存は、錠の外で書く: `Save` は始めるだけで、`Write` と `Settle` で済む。
fn at_every_operation_apart(before: &[Act], acts: &[Act], fails: bool) {
    let rig = || Rig::new().apart();
    at_every_operation_of(rig, None, before, acts, fails);
}

fn at_every_operation_of(
    rig: fn() -> Rig,
    limit: Option<u64>,
    before: &[Act],
    acts: &[Act],
    fails: bool,
) {
    let mut wrong = Vec::new();
    let mut tried = 0;
    // 返すのは、操作の数。落ちるのは、`from` 回めからのすべてと、終わったあと。
    let mut run = |from: usize, fails: Option<usize>| {
        let mut rig = rig();
        if let Some(limit) = limit {
            rig.recovery().limit = limit;
        }
        for act in before {
            rig.act(*act);
        }
        rig.disk.arm(from..MOST, fails);
        for act in acts {
            rig.act(*act);
        }
        let (operations, mut crashes) = rig.disk.disarm();
        assert!(operations < MOST, "it never ends");
        crashes.push(rig.disk.dies_now());
        let mut wreck = rig.wreck(fails.is_some());
        for crash in crashes {
            if let Err(problem) = wreck.check(&crash) {
                let dies = crash.at;
                wrong.push(format!("dies at {dies}, fails at {fails:?}: {problem}"));
            }
            tried += 1;
        }
        operations
    };
    let last = run(1, None);
    for failing in (1..=last).filter(|_| fails) {
        run(failing + 1, Some(failing));
    }
    assert!(last > 4, "a save has more operations than {last}");
    assert!(
        wrong.is_empty(),
        "{} of {tried} went wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

use Act::{Drag, Edit, Flush, Foreign, New, Save, SaveElsewhere, Settle, Undo, Write};

#[test]
fn a_save_in_its_own_place_can_be_cut_off_anywhere() {
    at_every_operation(None, &[Edit, Edit], &[Save], false);
    at_every_operation(None, &[Edit, Edit, Undo], &[Save, Edit, Save], false);
}

#[test]
fn a_save_that_fails_somewhere_and_the_next_one_can_be_cut_off_anywhere() {
    at_every_operation(None, &[Edit], &[Save, Edit, Save], true);
}

#[test]
fn a_save_elsewhere_can_be_cut_off_anywhere() {
    at_every_operation(None, &[Edit], &[SaveElsewhere, Edit], true);
}

#[test]
fn the_first_save_can_be_cut_off_anywhere() {
    at_every_operation(None, &[New, Edit], &[SaveElsewhere, Edit], true);
}

#[test]
fn a_save_during_a_gesture_can_be_cut_off_anywhere() {
    at_every_operation(None, &[Edit, Drag, Drag], &[Save, Drag, Drag], true);
}

#[test]
fn a_save_over_the_work_of_somebody_else_is_never_taken_for_ours() {
    let before = [Edit, Drag, Foreign];
    at_every_operation(None, &before, &[Save, Drag, Flush, Save], false);
}

#[test]
fn a_journal_begun_anew_still_knows_what_the_file_may_hold() {
    // 編集 2 つで、始め直す長さ。
    let acts = [Save, Edit, Edit, Edit, Save];
    at_every_operation(Some(150), &[Edit], &acts, true);
}

/// 書いているあいだも、済んだと分かるまでのあいだも、編集は通る。どこで落ちても、答えた編集は戻り、断られない。
#[test]
fn edits_during_a_save_come_back_wherever_the_app_dies() {
    let acts = [Save, Edit, Write, Edit, Settle, Edit];
    at_every_operation_apart(&[Edit], &acts, true);
}

/// 保存してある文書では、記録は、書いているあいだの編集で始まる。
#[test]
fn a_journal_begun_during_a_save_knows_what_is_being_written() {
    let acts = [Save, Edit, Write, Edit, Settle, Edit];
    at_every_operation_apart(&[], &acts, true);
}

#[test]
fn edits_during_a_save_elsewhere_come_back_wherever_the_app_dies() {
    let acts = [SaveElsewhere, Edit, Write, Edit, Settle, Edit];
    at_every_operation_apart(&[Edit], &acts, true);
    at_every_operation_apart(&[New, Edit], &acts, true);
}

/// 済んだ保存のあとの、次の保存も。
#[test]
fn a_save_after_a_save_with_edits_in_between_can_be_cut_off_anywhere() {
    let first = [Edit, Save, Edit, Write, Settle];
    at_every_operation_apart(&first, &[Save, Drag, Write, Drag, Settle], false);
    let first = [Edit, SaveElsewhere, Edit, Write, Settle];
    at_every_operation_apart(&first, &[Save, Drag, Write, Undo, Settle], false);
}

/// 保存の始まりを書かなかった aoto (4bc0c9c65) の残した作業も、いままでどおり並び、取り戻せる。
#[test]
fn the_work_left_by_an_aoto_that_did_not_write_the_line_is_recovered() {
    let folder = Folder::new();
    let recovery = folder.0.join("recovery");
    drop(App::with_recovery(Session::default(), &recovery, |_| {}));
    let left = include_bytes!("../../../../aoto-file/tests/fixtures/journals/untitled.journal");
    let own = recovery.join("00000000000000aa.1.journal");
    std::fs::write(&own, left).expect("the folder it left");
    std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o600)).expect("private");

    let mut app = App::with_recovery(Session::default(), &recovery, |_| {});
    let [listed] = &app.view().recovery[..] else {
        panic!("{:?}", app.view().recovery);
    };
    // 編集 3 つと、記録が始まるまでの 1 つ以上。
    assert_eq!(
        listed.edits,
        Some(aoto_ipc::EditCount::AtLeast { count: 4 })
    );
    let recover = Request::Recover {
        journal: listed.journal,
        force: false,
        expected: Expected::NOTHING,
    };
    let view = app.execute(&recover).expect("recover");
    assert!(view.dirty);
    assert!((view.project.tempo_at_start() - 102.0).abs() < f64::EPSILON);
    assert_eq!(view.project.tracks.last().expect("a track").name, "Lead");
}

/// 頼まれたら、復旧用のフォルダでだけ、作ることも消すこともできないディスク。
#[derive(Clone, Default)]
struct BrokenShelf(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl BrokenShelf {
    fn set(&self, broken: bool) {
        self.0.store(broken, std::sync::atomic::Ordering::Relaxed);
    }

    fn check(&self, dir: &aoto_file::Dir) -> std::io::Result<()> {
        let broken = self.0.load(std::sync::atomic::Ordering::Relaxed);
        if broken && dir.path().ends_with("recovery") {
            return Err(std::io::Error::other("the disk failed"));
        }
        Ok(())
    }
}

aoto_props::files!(BrokenShelf);
impl aoto_props::Over for BrokenShelf {
    fn create(
        &self,
        dir: &aoto_file::Dir,
        name: &std::ffi::OsStr,
        mode: u32,
    ) -> std::io::Result<std::fs::File> {
        self.check(dir)?;
        aoto_file::Files::create(&aoto_file::Disk, dir, name, mode)
    }

    fn unlink(
        &self,
        dir: &aoto_file::Dir,
        name: &std::ffi::OsStr,
        permit: aoto_file::removal::Permit,
    ) -> std::io::Result<()> {
        self.check(dir)?;
        aoto_file::Files::unlink(&aoto_file::Disk, dir, name, permit)
    }
}

/// 消せなかった記録は、次の保存が、同じ名前で書き直す。書き直せもしないときだけ、残った記録は、次の起動で断られる: 保存は通り、
/// ファイルには、答えたものがすべてある。
#[test]
fn an_old_journal_is_refused_only_if_it_could_neither_be_removed_nor_replaced() {
    for heals in [true, false] {
        let folder = Folder::new();
        std::fs::create_dir(folder.0.join("projects")).expect("projects");
        let (song, recovery) = (
            folder.0.join("projects/song.aoto"),
            folder.0.join("recovery"),
        );
        let disk = BrokenShelf::default();
        let app = App::with_recovery_on(Session::demo(), &recovery, disk.clone(), |_| {});
        let (sender, shelf) = channel();
        let mut app = app.with_journalist(sender);
        let edit = |bpm| Request::dispatch(Command::TempoSet { bpm });
        app.execute(&save_to(Some(song.clone()))).expect("saved");
        app.execute(&edit(101.0)).expect("an edit");
        disk.set(true);
        assert!(!app.execute(&save_to(None)).expect("saved").dirty);
        // 次の記録は、錠の外で書いている途中。
        drop(app.execute_apart(&edit(102.0)));
        assert_eq!(shelf.try_iter().count(), 1);
        disk.set(!heals);
        let view = app.execute(&save_to(None)).expect("saved");
        assert!(!view.dirty);
        let degraded = matches!(view.protection, Protection::Degraded { .. });
        assert_eq!(degraded, !heals, "{:?}", view.protection);
        let last = saved_form(app.document().session());
        drop(app);

        assert_eq!(file_form(&song), Some(last));
        let mut app = App::with_recovery(Session::default(), &recovery, |_| {});
        let listed = app.view().recovery;
        assert_eq!(listed.len(), usize::from(!heals));
        if let Some(own) = listed.first() {
            let recover = Request::Recover {
                journal: own.journal,
                force: false,
                expected: Expected::NOTHING,
            };
            let refused = app.execute(&recover).expect_err("the old one");
            assert!(
                matches!(refused, Error::JournalMismatch { .. }),
                "{refused}"
            );
        }
    }
}

/// 記録にだけ、書けないディスク。
#[derive(Clone, Default)]
struct NoJournal(std::sync::Arc<std::sync::atomic::AtomicBool>);

aoto_props::files!(NoJournal);
impl aoto_props::Over for NoJournal {
    fn write(&self, file: &mut std::fs::File, bytes: &[u8]) -> std::io::Result<()> {
        let holds = |own: &[u8]| bytes.windows(own.len()).any(|part| part == own);
        let journal = holds(br#"{"saving":"#) || holds(br#""format":"aoto-journal""#);
        if journal && self.0.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        aoto_file::Files::write(&aoto_file::Disk, file, bytes)
    }
}

/// 保存の始まりを書き留められなくても、保存は断られない。断られた保存のあとなら、守りが弱まったと言う。
#[test]
fn a_save_does_not_need_the_journal() {
    let folder = Folder::new();
    std::fs::create_dir(folder.0.join("projects")).expect("projects");
    let song = folder.0.join("projects/song.aoto");
    let disk = NoJournal::default();
    let recovery = folder.0.join("recovery");
    let mut app = App::with_recovery_on(Session::demo(), &recovery, disk.clone(), |_| {});
    let edit = |bpm| Request::dispatch(Command::TempoSet { bpm });
    app.execute(&edit(101.0)).expect("an edit");
    app.execute(&save_to(Some(song.clone()))).expect("saved");
    app.execute(&edit(102.0)).expect("an edit");
    assert_eq!(app.protection(), Protection::Protected);
    let ours = std::fs::read(&song).expect("ours");
    std::fs::write(&song, "somebody's").expect("the other writer");

    disk.0.store(true, std::sync::atomic::Ordering::Relaxed);
    app.execute(&save_to(None)).expect_err("somebody's");
    let told = app.protection();
    assert!(matches!(told, Protection::Degraded { .. }), "{told:?}");

    std::fs::write(&song, ours).expect("back");
    let view = app.execute(&save_to(None)).expect("saved");
    assert!(!view.dirty);
    assert_eq!(file_form(&song), Some(saved_form(app.document().session())));
}
