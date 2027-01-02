//! 画面からの依頼の答えを待つところ ([`answers::apart`])。ディスクが答えない依頼があっても、ほかの依頼は進む。

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aoto_core::Command;
use aoto_file::{Dir, Files, Which};
use aoto_ipc::{
    AppReason, AppSetting, Expected, FailureKind, PreviewChange, Request, SendTurn, Sounding,
};
use aoto_props::Over;

use super::answers::{answer, apart, give, reply_to_cli};
use super::state::AppState;
use super::tests::state;

/// テストが、来ないものを待っているとみなすまで。
const DEADLINE: Duration = Duration::from_secs(60);

/// 着いたと言う口と、放されるまで待つ口。
type Stop = (Sender<()>, Arc<Mutex<Receiver<()>>>);

/// 頼まれているあいだ、フォルダを開くところで止まるディスク。
#[derive(Clone, Default)]
struct Door(Arc<Mutex<Option<Stop>>>);

impl Door {
    /// これからは、開くところで止まる。返すのは、着いたと聞く口と、落とすと放すもの。
    fn shut(&self) -> (Receiver<()>, Sender<()>) {
        let ((here, arrived), (free, freed)) = (channel(), channel());
        *self.0.lock().expect("lock") = Some((here, Arc::new(Mutex::new(freed))));
        (arrived, free)
    }
}

aoto_props::files!(Door);
impl Over for Door {
    fn open_folder(&self, which: Which<'_>) -> std::io::Result<Dir> {
        let stop = self.0.lock().expect("lock").clone();
        if let Some((here, freed)) = stop {
            let _ = here.send(());
            let _ = freed.lock().expect("lock").recv_timeout(DEADLINE);
        }
        aoto_file::Disk.open_folder(which)
    }
}

/// コアの数より多い依頼が、どれもディスクで止まっていても、頼んだスレッドも、次の依頼も待たない。放せば、どれも終わる。
#[test]
fn requests_that_wait_for_the_disk_hold_up_neither_the_caller_nor_the_next_request() {
    let folder = aoto_cases::Folder::new("answers");
    let door = Door::default();
    let (state, _mock) = state();
    let files = door.clone();
    let state = Arc::new(state.with(|app| app.with_files(files)));
    let run = |request: Request| {
        let state = Arc::clone(&state);
        tauri::async_runtime::spawn(apart(move || give(&state, &request, None).map(drop)))
    };
    let wait = |request| tauri::async_runtime::block_on(run(request)).expect("joined");
    let sound = folder.join("kick.wav");
    std::fs::write(&sound, aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100])).expect("a sound");
    let song = folder.join("one.aoto");
    let save = Request::Save {
        path: Some(song.clone()),
        overwrite: None,
        expected: Expected::NOTHING,
    };
    let import = Request::AssetImport {
        path: sound,
        into: None,
        seen: None,
        expected: Expected::NOTHING,
    };
    for request in [save, import] {
        wait(request).expect("done");
    }

    // 開くファイルは、答えが来るまで待つ。音声ファイルの状態は、もう待たない ([`super::seeing`])。
    let open = Request::Open {
        path: song,
        expected: Expected::NOTHING,
    };
    let (arrived, free) = door.shut();
    let cores = std::thread::available_parallelism().map_or(8, usize::from);
    let stuck: Vec<_> = (0..=cores * 2).map(|_| run(open.clone())).collect();
    for _ in &stuck {
        arrived
            .recv_timeout(DEADLINE)
            .expect("it looks at the disk");
    }
    // 次の依頼にも、スレッドがある。
    let (told, heard) = channel();
    let next = tauri::async_runtime::spawn(apart(move || {
        told.send(()).expect("told");
        Ok(())
    }));
    heard.recv_timeout(DEADLINE).expect("the next one runs");
    assert!(stuck.iter().all(|own| !own.inner().is_finished()));
    drop(free);
    tauri::async_runtime::block_on(async {
        next.await.expect("joined").expect("done");
        for own in stuck {
            // 先に開いたものに追い越されたら、断られる。
            let _ = own.await.expect("joined");
        }
    });
}

/// 途中で落ちた依頼は、結果の分からない依頼として答える: 画面は、読み直す。
#[test]
fn a_request_that_breaks_is_answered_as_unknown() {
    let broken = apart(|| -> Result<(), aoto_ipc::Refusal> { panic!("a test") });
    let refusal = tauri::async_runtime::block_on(broken).expect_err("broken");
    assert_eq!(refusal.kind, FailureKind::OutcomeUnknown);
}

/// 画面が送った `number` 番めの依頼。
fn turn(page: &str, number: u64, starts: Option<Sounding>, stops: &[Sounding]) -> SendTurn {
    SendTurn {
        page: page.to_owned(),
        number,
        starts,
        stops: stops.to_vec(),
        sets: None,
    }
}

/// 錠が空くのを待っているあいだに停止が送られたら、先に送ってあった起動は、どちらが先に錠を取っても、曲を鳴らさない。
#[test]
fn a_start_sent_before_the_stop_does_not_play_after_it_whichever_runs_first() {
    let (state, _mock) = state();
    let state = Arc::new(state);
    let start = Request::dispatch(Command::TransportStart);
    let stop = Request::dispatch(Command::TransportStop);
    for round in 0..20 {
        let page = format!("page {round}");
        let held = state.app();
        let spawn = |request: &Request, own: SendTurn| {
            let (state, request) = (Arc::clone(&state), request.clone());
            let run = apart(move || give(&state, &request, Some(&own)).map(drop));
            tauri::async_runtime::spawn(run)
        };
        let started = spawn(&start, turn(&page, 1, Some(Sounding::Song), &[]));
        let stopped = spawn(&stop, turn(&page, 2, None, &[Sounding::Song]));
        drop(held);
        let [started, stopped] =
            [started, stopped].map(|own| tauri::async_runtime::block_on(own).expect("joined"));
        stopped.expect("the stop always passes");
        if let Err(refusal) = started {
            assert_eq!(refusal.kind, FailureKind::Rejected);
            assert_eq!(refusal.app.as_deref(), Some(&AppReason::Silenced));
        }
        assert!(!state.app().view().runtime.transport().playing());
    }
}

/// 断るのは、同じ画面が、同じ音を止める前に送ったものだけ。あとで送ったもの、ほかの音、読み込み直した画面のものは通る。
#[test]
fn only_an_earlier_start_of_the_same_sound_from_the_same_page_is_refused() {
    let (state, _mock) = state();
    let start = Request::dispatch(Command::TransportStart);
    let stop = Request::dispatch(Command::TransportStop);
    let song = Some(Sounding::Song);
    let send = |request, own: &SendTurn| give(&state, request, Some(own)).map(drop);
    send(&stop, &turn("one", 5, None, &[Sounding::Song])).expect("stopped");
    assert!(send(&start, &turn("one", 4, song, &[])).is_err());
    assert!(!state.app().view().runtime.transport().playing());
    // 遅れて届いた、もっと前の停止は、番号を戻さない。
    send(&stop, &turn("one", 2, None, &[Sounding::Song])).expect("stopped");
    assert!(send(&start, &turn("one", 4, song, &[])).is_err());
    let preview = turn("one", 4, Some(Sounding::Preview), &[]);
    for passes in [
        turn("one", 6, song, &[]),
        turn("two", 1, song, &[]),
        preview,
    ] {
        send(&start, &passes).expect("started");
    }
}

/// 試し聞きの大きさ。
fn heard_level(state: &AppState) -> i32 {
    let view = answer(state, &Request::AudioStatus, None).expect("the status");
    let report = view.into_view().audio.expect("audio");
    report.status.preview.settings.level_db
}

/// 画面が待つのを諦めた設定が、あとから選んだ設定のあとで実行されても、元に戻さない。錠をどちらが先に取っても、同じ。
#[test]
fn a_setting_given_up_by_the_window_never_undoes_a_newer_one() {
    let (state, _mock) = state();
    let state = Arc::new(state);
    let level = |db| Request::SoundPlaySet {
        change: PreviewChange {
            level_db: Some(db),
            ..PreviewChange::default()
        },
    };
    let of = |page: &str, number, sets| SendTurn {
        sets: Some(sets),
        ..turn(page, number, None, &[])
    };
    for round in 0..20 {
        let page = format!("page {round}");
        let held = state.app();
        let spawn = |request: Request, own: SendTurn| {
            let state = Arc::clone(&state);
            let run = apart(move || give(&state, &request, Some(&own)).map(drop));
            tauri::async_runtime::spawn(run)
        };
        let old = spawn(level(-20), of(&page, 1, AppSetting::Preview));
        let new = spawn(level(-6), of(&page, 2, AppSetting::Preview));
        drop(held);
        let [old, new] = [old, new].map(|own| tauri::async_runtime::block_on(own).expect("joined"));
        new.expect("the newer one always passes");
        if let Err(refusal) = old {
            assert_eq!(refusal.app.as_deref(), Some(&AppReason::SettingOvertaken));
        }
        assert_eq!(heard_level(&state), -6);
    }
    let send = |db, own: &SendTurn| give(&state, &level(db), Some(own)).map(drop);
    send(-3, &of("one", 5, AppSetting::Preview)).expect("set");
    assert!(send(-9, &of("one", 4, AppSetting::Preview)).is_err());
    assert_eq!(heard_level(&state), -3);
    // ほかの設定、あとで送ったもの、読み込み直した画面のものは通る。
    for (db, passes) in [
        (-9, of("one", 4, AppSetting::Midi)),
        // ほかの設定の新しい番号は、この設定のものではない。
        (-10, of("one", 7, AppSetting::Midi)),
        (-8, of("one", 6, AppSetting::Preview)),
        (-7, of("two", 1, AppSetting::Preview)),
    ] {
        send(db, &passes).expect("set");
        assert_eq!(heard_level(&state), db);
    }
}

/// 音を 1 つ使う、保存した曲を開いているアプリ。
fn with_a_sound(name: &str) -> (Arc<AppState>, Door, aoto_cases::Folder) {
    let folder = aoto_cases::Folder::new(name);
    let door = Door::default();
    let (state, _mock) = state();
    let files = door.clone();
    let state = Arc::new(state.with(|app| app.with_files(files)));
    let sound = folder.join("kick.wav");
    std::fs::write(&sound, aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100])).expect("a sound");
    for request in [
        Request::Save {
            path: Some(folder.join("one.aoto")),
            overwrite: None,
            expected: Expected::NOTHING,
        },
        Request::AssetImport {
            path: sound,
            into: None,
            seen: None,
            expected: Expected::NOTHING,
        },
    ] {
        give(&state, &request, None).map(drop).expect("done");
    }
    (state, door, folder)
}

fn tempo(bpm: f64) -> Request {
    Request::dispatch(Command::TempoSet { bpm })
}

/// CLI の編集は、答えないドライブでその CLI がまだ待っていても、画面に届く。届くのは 1 度だけ。
#[test]
fn the_window_hears_of_an_edit_while_the_command_line_still_waits_for_the_drive() {
    let (state, door, _folder) = with_a_sound("told-hung");
    let (arrived, free) = door.shut();
    let (told, heard) = channel();
    let asked = {
        let state = Arc::clone(&state);
        std::thread::spawn(move || {
            let tell = |view| told.send(view).expect("heard");
            drop(reply_to_cli(&state, &tempo(91.0), tell, |_| {}));
        })
    };
    arrived.recv_timeout(DEADLINE).expect("it looks");
    let view = heard.recv_timeout(DEADLINE).expect("told");
    assert!((view.project.tempo_at_start() - 91.0).abs() < 1e-9);
    assert!(!asked.is_finished(), "the command line still waits");
    drop(free);
    asked.join().expect("joined");
    assert!(heard.try_recv().is_err(), "told once");
}

/// 答えるドライブでは、編集 1 つに 1 度、した順に、見えたものも入って届く。断られた依頼と、読んだだけの依頼は届かない。
#[test]
fn on_a_healthy_drive_the_window_hears_of_each_edit_once_in_order_and_with_its_sounds() {
    let (state, _door, _folder) = with_a_sound("told-healthy");
    let told = std::cell::RefCell::new(Vec::new());
    let run = |request: &Request| {
        let tell = |view| told.borrow_mut().push(view);
        drop(reply_to_cli(&state, request, tell, |_| {}));
    };
    let looks = || answer(&state, &Request::Show, None).map(aoto_ipc::Numbered::into_view);
    let before = looks().expect("shown");
    for bpm in [91.0, 92.0, 93.0] {
        run(&tempo(bpm));
    }
    run(&tempo(-1.0));
    run(&Request::Show);
    let told = told.into_inner();
    let tempos: Vec<_> = told
        .iter()
        .map(|view| view.project.tempo_at_start())
        .collect();
    assert_eq!(tempos, [91.0, 92.0, 93.0]);
    assert!(told.is_sorted_by(|one, next| one.sequence < next.sequence));
    for view in &told {
        assert_eq!(view.assets, before.assets);
    }
}
