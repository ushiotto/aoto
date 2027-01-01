//! 記録の頭を錠の外で書いても、答えた編集を失わないこと。待っている答えが、必ず放されること。

mod disk;
mod saves;

use std::collections::VecDeque;
use std::ops::Range;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};

use aoto_core::{Command, Session};
use aoto_file::Identify as _;
use aoto_ipc::{Expected, JobId, Protection, Request, View};
use proptest::prelude::*;

use super::*;
use crate::{App, Error, Store, Stored, Withheld};
use disk::{Contents, Crash, Folder, Mortal};

/// もう受け取らない書く側。
struct Gone;

impl Journalist for Gone {
    fn start(&mut self, _: Writing) -> Result<(), String> {
        Err("the thread is gone".to_owned())
    }
}

type Answer = Withheld<Result<View, Error>>;

/// 保存してある曲を開いたアプリと、書く側。
struct Rig {
    dir: Folder,
    disk: Mortal,
    shelf: Receiver<Writing>,
    /// 錠の外で書く保存。書く側をつないだときだけ ([`Rig::apart`])。
    stores: Option<Receiver<Store>>,
    stored: VecDeque<Stored>,
    app: App,
    /// 編集を通した順の、保存される形。
    states: Vec<String>,
    waiting: Vec<(usize, Answer)>,
    edits: u32,
}

fn saved_form(session: &Session) -> String {
    aoto_file::format::encode(session).expect("encode")
}

const fn save() -> Request {
    Request::Save {
        path: None,
        overwrite: None,
        expected: Expected::NOTHING,
    }
}

impl Rig {
    fn new() -> Self {
        let dir = Folder::new();
        let (projects, recovery) = (dir.0.join("projects"), dir.0.join("recovery"));
        std::fs::create_dir_all(&projects).expect("dir");
        let song = projects.join("song.aoto");
        // 中身は小さく: 読み書きは、1 つの例で何十回もする。
        std::fs::write(&song, saved_form(&Session::default())).expect("save");

        let disk = Mortal::new(vec![projects, recovery.clone()]);
        let (sender, shelf) = channel();
        let app = App::with_recovery_on(Session::default(), &recovery, disk.clone(), |_| {});
        let mut app = app.with_journalist(sender);
        let open = Request::Open {
            path: song,
            expected: Expected::NOTHING,
        };
        app.execute(&open).expect("open");
        let states = vec![saved_form(app.document().session())];
        Self {
            dir,
            disk,
            shelf,
            stores: None,
            stored: VecDeque::new(),
            app,
            states,
            waiting: Vec::new(),
            edits: 0,
        }
    }

    /// 保存を、錠の外で書くようにする。
    fn apart(mut self) -> Self {
        let (sender, stores) = channel();
        self.app = self.app.with_storer(sender);
        self.stores = Some(stores);
        self
    }

    /// 渡された保存を、書く。
    fn write_the_save(&mut self) {
        let stores = self.stores.as_ref().map(|own| own.try_iter().collect());
        let stores: Vec<Store> = stores.unwrap_or_default();
        self.stored.extend(stores.into_iter().map(Store::run));
    }

    fn recovery(&mut self) -> &mut Recovery {
        self.app.recovery.as_mut().expect("a recovery folder")
    }

    /// いまの状態を覚える。返すのは、その番号。
    fn now(&mut self) -> usize {
        let form = saved_form(self.app.document().session());
        if self.states.last() != Some(&form) {
            self.states.push(form);
        }
        self.states.len() - 1
    }

    fn tempo(&mut self) -> Request {
        self.edits += 1;
        Request::dispatch(Command::TempoSet {
            bpm: 60.0 + f64::from(self.edits),
        })
    }

    fn ask(&mut self, request: &Request) {
        let answer = self.app.execute_apart(request);
        let state = self.now();
        self.waiting.push((state, answer));
        self.hear();
    }

    /// 言ってよくなった答えを聞く。守られていると言われたものだけが、約束。
    fn hear(&mut self) {
        let waiting = std::mem::take(&mut self.waiting);
        let (ready, waiting): (Vec<_>, _) = waiting.into_iter().partition(|own| own.1.is_ready());
        self.waiting = waiting;
        for (state, answer) in ready {
            if answer
                .wait()
                .is_ok_and(|view| view.protection == Protection::Protected)
            {
                self.disk.answered(state);
            }
        }
    }

    fn hand(&mut self, written: Written) {
        self.app.journalled(written);
        self.hear();
    }

    /// 渡されたものを、すべて書き終える。
    fn write_all(&mut self) {
        while let Ok(writing) = self.shelf.try_recv() {
            self.hand(writing.run());
        }
    }

    fn journals(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.dir.0.join("recovery")).expect("list");
        let names = entries.map(|own| own.expect("entry").file_name().into_string().unwrap());
        names.filter(|own| own.contains(".journal")).collect()
    }

    /// `left` から取り戻せる、いちばん新しい状態。
    fn recovered(&self, left: &Contents) -> usize {
        let place = |form: String| {
            let at = self.states.iter().rposition(|own| *own == form);
            at.expect("what came back is none of the states")
        };
        let mut best = 0;
        for ((_, name), bytes) in left {
            let name = Path::new(name);
            if name.extension().is_some_and(|own| own == EXTENSION) {
                let copy = self.dir.0.join("crashed.journal");
                std::fs::write(&copy, bytes).expect("write");
                let work = recovery::read(&copy).expect("a journal is always readable");
                best = best.max(place(saved_form(&work.session)));
            } else if name == Path::new("song.aoto") {
                let text = String::from_utf8(bytes.clone()).expect("text");
                let session = aoto_file::format::decode(&text).expect("a saved file");
                best = best.max(place(saved_form(&session)));
            }
        }
        best
    }

    /// 落ちたあとに、答えたものが、すべて (電源なら、最後の書き出しまで) 戻る。
    fn check(&self, crash: &Crash) {
        let kept = self.recovered(&crash.process);
        assert!(
            kept >= crash.answered,
            "state {} was answered, but only {kept} came back after a crash",
            crash.answered
        );
        let kept = self.recovered(&crash.power);
        let unsynced = usize::try_from(SYNC_EVERY).unwrap() - 1;
        assert!(
            kept + unsynced >= crash.answered,
            "state {} was answered, but only {kept} came back after a power loss",
            crash.answered
        );
    }
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Edit,
    /// 錠の中で、すぐに答える編集。
    EditAtOnce,
    Undo,
    Redo,
    Save,
    Show,
    Flush,
    /// 書く側が、1 つ書き終える。
    Write,
    /// 書き終えたものを渡す。
    Hand,
    /// 書く側が落ちる。
    Lose,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        12 => Just(Step::Edit),
        1 => Just(Step::EditAtOnce),
        1 => Just(Step::Undo),
        1 => Just(Step::Redo),
        1 => Just(Step::Save),
        1 => Just(Step::Show),
        1 => Just(Step::Flush),
        3 => Just(Step::Write),
        3 => Just(Step::Hand),
        1 => Just(Step::Lose),
    ]
}

/// 保存の多い並びの段。
fn saving_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => Just(Step::Edit),
        2 => Just(Step::EditAtOnce),
        4 => Just(Step::Save),
        1 => Just(Step::Undo),
        1 => Just(Step::Write),
        1 => Just(Step::Hand),
    ]
}

impl Rig {
    fn take(&mut self, step: Step, done: &mut VecDeque<Written>) {
        match step {
            Step::Edit => {
                let edit = self.tempo();
                self.ask(&edit);
            }
            Step::EditAtOnce => {
                let edit = self.tempo();
                let view = self.app.execute(&edit).expect("an edit");
                let state = self.now();
                if view.protection == Protection::Protected {
                    self.disk.answered(state);
                }
                self.hear();
            }
            Step::Undo => self.ask(&Request::dispatch(Command::Undo)),
            Step::Redo => self.ask(&Request::dispatch(Command::Redo)),
            Step::Save => {
                let saved = self.app.execute_apart(&save());
                let state = self.now();
                assert!(saved.is_ready(), "a save does not wait for the journal");
                if saved.wait().is_ok() {
                    self.disk.answered(state);
                    assert!(self.waiting.iter().all(|own| own.1.is_ready()));
                }
                self.hear();
            }
            Step::Show => {
                let shown = self.app.execute_apart(&Request::Show);
                assert!(shown.is_ready(), "a read never waits");
            }
            Step::Flush => self.app.flush(),
            Step::Write => done.extend(self.shelf.try_recv().ok().map(Writing::run)),
            Step::Hand => {
                if let Some(written) = done.pop_front() {
                    self.hand(written);
                }
            }
            Step::Lose => {
                drop(
                    done.pop_front()
                        .is_none()
                        .then(|| self.shelf.try_recv().ok()),
                );
                self.hear();
            }
        }
    }
}

/// `steps` をして、`dies` 回めの操作の途中で落ちる (`fails` 回めの操作は失敗する)。どこで落ちても、答えたものは戻る。
fn die_on_the_way(steps: &[Step], dies: usize, fails: Option<usize>) {
    die_anywhere(steps, dies..dies + 1, fails);
}

/// [`die_on_the_way`]。`dies` のどの操作の途中で落ちたのも、1 度動かして調べる。
fn die_anywhere(steps: &[Step], dies: Range<usize>, fails: Option<usize>) {
    let mut rig = Rig::new();
    // 行がすぐに増えすぎて、始め直しと、取っておくもののたまりすぎが起こる長さ。
    rig.recovery().limit = 400;
    let between = dies.clone().any(|own| own.is_multiple_of(8));
    rig.disk.arm(dies, fails);
    let mut done = VecDeque::new();
    for own in steps {
        rig.take(*own, &mut done);
        // 段と段のあいだでも落ちる。
        if between {
            rig.check(&rig.disk.dies_now());
        }
    }
    for written in done {
        rig.hand(written);
    }
    rig.write_all();
    assert!(rig.waiting.is_empty(), "someone waits for ever");
    let (_, crashes) = rig.disk.disarm();
    for crash in &crashes {
        rig.check(crash);
    }
    let last = rig.now();
    if rig.app.protection() == Protection::Protected {
        assert_eq!(rig.recovered(&rig.disk.dies_now().process), last);
    }
    let dropped = steps.iter().any(|own| matches!(own, Step::Lose));
    if !dropped && fails.is_none() {
        assert!(
            rig.journals().len() <= 1,
            "left behind: {:?}",
            rig.journals()
        );
    }
    // アプリに頼んでも戻る: 記録は読めても、曲が変わっていると断られることがある。
    let end = rig.disk.dies_now();
    let mut wreck = rig.wreck(fails.is_some());
    for crash in crashes.iter().chain([&end]) {
        assert_eq!(wreck.check(crash), Ok(()), "dies at {}", crash.at);
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(250))]

    #[test]
    fn whatever_was_answered_comes_back_wherever_the_app_dies(
        steps in proptest::collection::vec(step(), 1..60),
        dies in 1usize..120,
        fails in proptest::option::weighted(0.3, 1usize..120),
    ) {
        die_on_the_way(&steps, dies, fails);
    }

    /// 保存が続き、そのあいだの操作が 1 つ失敗して、すぐに落ちる。上の並びでは、めったに出ない。
    #[test]
    fn saves_close_together_with_a_failure_between_leave_nothing_that_is_refused(
        steps in proptest::collection::vec(saving_step(), 3..14),
        fails in 1usize..50,
        later in 1usize..25,
    ) {
        die_on_the_way(&steps, fails + later, Some(fails));
    }
}

/// 保存のあとで、記録を消せなかった。前の記録が残っているあいだに、次の記録を錠の外で書きはじめ、もう 1 度保存した: 前の記録も、
/// 新しい中身を知っている。どの操作が失敗して、どこで落ちても。
#[test]
fn a_journal_that_could_not_be_removed_knows_the_next_save() {
    use Step::{Edit, EditAtOnce, Save};
    let steps = [EditAtOnce, Save, Edit, Save, Edit];
    for fails in 1..40 {
        die_anywhere(&steps, fails + 1..45, Some(fails));
    }
}

/// 電源でなく、アプリだけが落ちても同じ: 記録を消せず (17)、次の保存が曲を置き換えたすぐあとに落ちる (25)。
#[test]
fn the_song_of_a_second_save_is_not_refused_after_the_app_stops() {
    use Step::{Edit, EditAtOnce, Save};
    die_on_the_way(&[EditAtOnce, Save, Edit, Save], 25, Some(17));
}

/// CI で見つかった並び (#538)。
#[test]
fn the_song_of_a_second_save_is_not_refused_after_a_power_loss() {
    use Step::{Edit, EditAtOnce, Flush, Hand, Redo, Save, Undo, Write};
    let steps = [
        EditAtOnce, Undo, Redo, Edit, Edit, Edit, Flush, Edit, Flush, Write, Save, Edit, Write,
        Hand, Edit, Hand, Edit, Edit, Save, Edit, Save, Edit, Edit,
    ];
    die_on_the_way(&steps, 63, Some(52));
}

/// 同じく CI で見つかった並び。残っていたのは、消せなかった記録ではなく、行を足せなくなった記録。
#[test]
fn a_journal_that_took_no_more_lines_knows_the_next_save() {
    use Step::{Edit, Hand, Save, Write};
    let steps = [Edit, Write, Hand, Edit, Edit, Edit, Edit, Edit, Save];
    die_on_the_way(&steps, 17, Some(6));
}

/// 夜の乱数テストで見つかった並び (#545。#538 と同じ誤り): 操作が 1 つ失敗した保存のあとの、次の保存。
#[test]
fn the_nightly_finds_about_a_save_after_a_failure_come_back() {
    use Step::{Edit, EditAtOnce, Hand, Lose, Save, Undo, Write};
    let finds: [(&[Step], usize, usize); 5] = [
        (
            &[
                Edit, Edit, Undo, Edit, Edit, Edit, Edit, Edit, Write, Edit, Save, Save,
                EditAtOnce, Edit, Edit, Edit, Save,
            ],
            46,
            37,
        ),
        (
            &[
                EditAtOnce, Edit, Edit, Edit, Edit, Edit, Write, Edit, Hand, Edit, Save,
            ],
            27,
            15,
        ),
        (
            &[
                Edit, EditAtOnce, Edit, Save, Edit, Save, Edit, Edit, Edit, Edit, Undo, Edit, Edit,
                Edit, Edit,
            ],
            1,
            19,
        ),
        (
            &[EditAtOnce, Edit, Edit, Edit, Edit, Save, Edit, Save],
            1,
            22,
        ),
        (&[Edit, Write, Lose, Save, Edit, Undo, Edit, Save], 1, 20),
    ];
    for (steps, dies, fails) in finds {
        die_on_the_way(steps, dies, Some(fails));
    }
}

/// Linux の CI で見つかった並び。消えたファイルの i ノードの番号は、すぐに次のファイルのものになる: 置き換えた曲の番号を、次の記録が
/// もらい、電源が切れたときの曲の中身が、記録の中身だとされた ([`disk`] の間違いで、アプリのものではない)。
#[test]
fn a_power_loss_after_a_save_leaves_the_old_song_whatever_came_after() {
    use Step::{Edit, EditAtOnce, Hand, Save, Show, Undo};
    let steps = [
        EditAtOnce, Edit, Undo, Edit, EditAtOnce, Edit, Edit, Edit, Hand, Edit, Edit, Edit, Edit,
        Show, Hand, Hand, Hand, Save, Save,
    ];
    die_on_the_way(&steps, 112, Some(31));
}

#[test]
fn the_first_edit_after_a_save_waits_for_its_journal_and_reads_do_not() {
    let mut rig = Rig::new();
    let edit = rig.tempo();
    rig.ask(&edit);
    let edit = rig.tempo();
    rig.ask(&edit);
    assert_eq!(rig.waiting.len(), 2, "both edits wait");
    assert!(rig.app.execute_apart(&Request::Show).is_ready());
    // 仕事の結果を尋ねるのは、編集の結果を尋ねるのと同じ。
    let job = Request::JobStatus {
        job: JobId::fresh(),
    };
    let told = rig.app.execute_apart(&job);
    assert!(!told.is_ready(), "the outcome of an edit waits with it");
    assert_eq!(rig.journals(), Vec::<String>::new());

    rig.write_all();
    assert!(rig.waiting.is_empty() && told.is_ready());
    let last = rig.now();
    assert_eq!(rig.recovered(&rig.disk.dies_now().process), last);
    // 記録があれば、もう待たない。
    let edit = rig.tempo();
    assert!(rig.app.execute_apart(&edit).is_ready());
}

#[test]
fn a_journal_that_grew_too_long_is_begun_anew_beside_the_old_one() {
    let mut rig = Rig::new();
    let edit = rig.tempo();
    rig.ask(&edit);
    rig.write_all();
    rig.recovery().limit = 0;
    let edit = rig.tempo();
    rig.ask(&edit);
    let edit = rig.tempo();
    assert!(rig.waiting.is_empty(), "the old journal has the edit");
    rig.recovery().limit = LOG_LIMIT_BYTES;
    rig.ask(&edit);
    assert!(rig.waiting.is_empty());
    let entries = |rig: &mut Rig| {
        rig.recovery()
            .journal
            .as_ref()
            .expect("a journal")
            .entries()
    };
    assert_eq!(entries(&mut rig), 2);
    rig.write_all();
    assert_eq!(entries(&mut rig), 1, "only what came after the copy");
    let last = rig.now();
    assert_eq!(rig.recovered(&rig.disk.dies_now().process), last);
}

#[test]
fn a_save_lets_the_waiting_answers_go_and_the_late_journal_never_appears() {
    let mut rig = Rig::new();
    let edit = rig.tempo();
    rig.ask(&edit);
    let written = rig.shelf.try_recv().expect("begun").run();
    assert_eq!(rig.waiting.len(), 1);
    rig.app.execute(&save()).expect("save");
    rig.hear();
    assert!(rig.waiting.is_empty());
    rig.hand(written);
    assert_eq!(
        rig.journals(),
        Vec::<String>::new(),
        "nothing is left behind"
    );
    assert_eq!(rig.app.protection(), Protection::Protected);
}

#[test]
fn nobody_waits_for_a_writer_that_is_gone() {
    // 書いている途中で落ちた。
    let mut rig = Rig::new();
    let edit = rig.tempo();
    let answer = rig.app.execute_apart(&edit);
    drop(rig.shelf.try_recv().expect("begun"));
    let view = answer.wait().expect("the edit went through");
    assert!(matches!(view.protection, Protection::Degraded { .. }));
    assert_eq!(rig.app.protection(), view.protection);
    // 次の編集が、記録を作り直す。
    let edit = rig.tempo();
    rig.ask(&edit);
    rig.write_all();
    assert_eq!(rig.app.protection(), Protection::Protected);
    let last = rig.now();
    assert_eq!(rig.recovered(&rig.disk.dies_now().process), last);

    // 渡そうとしたら、もういなかった。
    let mut rig = Rig::new();
    rig.recovery().hand_to(Box::new(Gone));
    let edit = rig.tempo();
    let answer = rig.app.execute_apart(&edit);
    assert!(answer.is_ready());
    let view = answer.wait().expect("an edit");
    assert_eq!(view.protection, Protection::Protected);
    assert_eq!(rig.journals().len(), 1);
}

#[test]
fn a_disk_too_slow_to_begin_a_journal_holds_nobody_up_for_ever() {
    let mut rig = Rig::new();
    rig.recovery().limit = 200;
    let mut asked = 0;
    while rig.waiting.len() == asked {
        let edit = rig.tempo();
        rig.ask(&edit);
        asked += 1;
        assert!(asked < 20, "the edits wait for ever");
    }
    assert!(rig.waiting.is_empty(), "all of them were let go");
    assert!(matches!(rig.app.protection(), Protection::Degraded { .. }));
}

#[test]
fn an_app_that_ends_writes_the_journal_itself() {
    let mut rig = Rig::new();
    let edit = rig.tempo();
    rig.ask(&edit);
    let last = rig.now();
    rig.app.leave();
    rig.hear();
    assert!(rig.waiting.is_empty());
    let crash = rig.disk.dies_now();
    assert_eq!(rig.recovered(&crash.process), last);
    assert_eq!(rig.recovered(&crash.power), last);
}

/// 音声ファイルを見るのは、書き終えるのを待ったあと: 見えたものが、答えより古いことはない。
#[test]
#[expect(clippy::disallowed_methods, reason = "待つスレッドの代わり")]
fn the_sounds_are_looked_at_after_the_wait_for_the_journal() {
    let mut rig = Rig::new();
    let sound = rig.dir.0.join("kick.wav");
    let wav = aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100]);
    std::fs::write(&sound, &wav).expect("a sound");
    let song = rig.app.document().path().expect("saved").to_owned();
    // 取り込みと保存を、待たせずに済ませる。
    let import = Request::AssetImport {
        path: sound,
        into: None,
        seen: None,
        expected: Expected::NOTHING,
    };
    rig.app.execute(&import).expect("imported");
    rig.write_all();
    rig.app.execute(&save()).expect("saved");
    rig.write_all();
    let edit = rig.tempo();
    let answer = rig.app.execute_apart(&edit);
    assert!(!answer.is_ready());
    let written = rig.shelf.try_recv().expect("begun").run();
    let mut folder = song.into_os_string();
    folder.push(".assets");
    let name = aoto_core::asset_file_name(&aoto_file::Identity::of(&wav));
    let stored = Path::new(&folder).join(name);
    // 待ちはじめてから消える。待つ前に見ていれば、「ある」と言う。
    let view = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| answer.wait());
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!waiting.is_finished(), "it waits for the journal");
        std::fs::remove_file(stored).expect("gone while the answer waits");
        rig.app.journalled(written);
        waiting.join().expect("no panic")
    });
    let view = view.expect("the edit went through");
    assert_eq!(view.assets.len(), 1);
    assert_eq!(view.assets[0].state, aoto_ipc::AssetStatus::Missing);
}
