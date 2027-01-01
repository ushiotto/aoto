//! 音声ファイルのあるドライブが答えなくなっても、画面への答えは待たない ([`super::seeing`])。

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use aoto_core::Command;
use aoto_ipc::{AssetStatus, OnDisk, Request, SoundsSeen, Windowed};

use super::answers::{answer, handle};
use super::jobs::From;
use super::saving_tests::{tempo, Bench, ANY, DEADLINE};
use super::tests::dispatch;

/// 音を 1 つ使う、答えなくなるドライブの上のプロジェクトと、画面に届く知らせ。
fn song(name: &str) -> (Bench, Receiver<SoundsSeen>) {
    let bench = Bench::new(name);
    bench.on_the_drive();
    let kick = bench.folder.join("kick.wav");
    let bytes = aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100]);
    std::fs::write(&kick, bytes).expect("a sound");
    import(&bench, kick);
    let (tell, told) = channel();
    bench.state.seeing.told_to(move |seen| {
        let _ = tell.send(seen);
    });
    (bench, told)
}

/// 音 `path` を取り込み、終わるまで待つ。
fn import(bench: &Bench, path: PathBuf) {
    let import = Request::AssetImport {
        path,
        seen: None,
        into: None,
        expected: ANY,
    };
    bench.ask(&import).expect("begun");
    bench.told.recv_timeout(DEADLINE).expect("imported");
}

fn shown(bench: &Bench, request: &Request) -> Windowed {
    let view = answer(&bench.state, request, None).expect("answered");
    bench.state.for_window(view)
}

/// 画面に届く JSON の、音声ファイルの状態。
fn on_disk(view: &Windowed) -> OnDisk {
    let json = serde_json::to_value(view).expect("json");
    serde_json::from_value(json["on_disk"].clone()).expect("the files")
}

fn states(view: &Windowed) -> Option<Vec<AssetStatus>> {
    match on_disk(view) {
        OnDisk::Looking { .. } => None,
        OnDisk::Seen(seen) => Some(seen.files.iter().map(|own| own.state).collect()),
    }
}

/// ふつうのディスクでは、答えに状態が入り、知らせは来ない。答えなくなったら、編集には「途中」と答え、止まるスレッドは 1 本。
/// 戻ったら、いちばん新しい状態が、1 度だけ届く。
#[test]
fn edits_are_answered_while_the_drive_of_the_sounds_hangs_and_the_files_come_later() {
    let (bench, told) = song("seeing-edits");
    assert_eq!(
        states(&shown(&bench, &tempo(90.0))),
        Some(vec![AssetStatus::Ok])
    );
    assert!(told.try_recv().is_err());

    bench.drive.hush(true);
    let asked = Instant::now();
    let mut last = 0;
    for turn in 0..100 {
        let view = shown(&bench, &tempo(91.0 + f64::from(turn)));
        let OnDisk::Looking { after } = on_disk(&view) else {
            panic!("nobody can have looked");
        };
        last = after;
    }
    assert_eq!(bench.state.seeing.threads(), 1);
    // 待つのは、はじめの 1 つだけ。編集ごとに待てば、20 秒かかる。
    assert!(asked.elapsed() < Duration::from_secs(10));
    assert!(told.try_recv().is_err());

    for sound in std::fs::read_dir(bench.folder.join("drive/mine.aoto.assets")).expect("list") {
        let sound = sound.expect("entry").path();
        if sound.extension().is_some_and(|own| own == "wav") {
            std::fs::remove_file(sound).expect("somebody removes it");
        }
    }
    bench.drive.hush(false);
    let seen = told.recv_timeout(DEADLINE).expect("the files").seen;
    assert!(seen.look > last, "{} after {last}", seen.look);
    assert_eq!(seen.files[0].state, AssetStatus::Missing);
    assert!(seen.help.is_some());
    let view = shown(&bench, &Request::Show);
    let OnDisk::Seen(now) = on_disk(&view) else {
        panic!("the drive answers again");
    };
    // 止まっていたものと、待っていた 1 つと、いまのもの。
    assert!(now.look <= seen.look + 1 && seen.look <= last + 2);
    assert!(told.try_recv().is_err());
}

/// 画面が送る、ファイルの中身に触らない依頼は、どの種類も答える。
#[test]
fn requests_of_every_class_are_answered_while_the_drive_of_the_sounds_hangs() {
    let (bench, _told) = song("seeing-classes");
    let track = Command::TrackAdd {
        name: "one".to_owned(),
    };
    bench.drive.hush(true);
    let requests = [
        Request::Show,
        tempo(99.0),
        dispatch(track),
        dispatch(Command::Undo),
        dispatch(Command::Redo),
        dispatch(Command::TransportStop),
        Request::AudioStatus,
        Request::AssetVerify,
    ];
    for request in requests {
        let given = super::answers::give(&bench.state, &request, None);
        assert!(given.is_ok(), "{request:?}");
    }
    bench.drive.hush(false);
}

/// 別のプロジェクトに移れば、そこの状態が見える。前のドライブで止まっているものには、待たされない。
#[test]
fn another_project_is_seen_while_the_old_drive_still_hangs() {
    let (bench, told) = song("seeing-elsewhere");
    bench.drive.hush(true);
    assert_eq!(states(&shown(&bench, &tempo(91.0))), None);
    let empty = shown(&bench, &Request::New { expected: ANY });
    let json = serde_json::to_value(&empty).expect("json");
    // 使っている音がなければ、言うこともない。
    assert!(json.get("on_disk").is_none());
    import(&bench, bench.folder.join("kick.wav"));
    let seen = states(&shown(&bench, &tempo(92.0))).or_else(|| {
        let seen = told.recv_timeout(Duration::from_secs(20)).ok()?.seen;
        Some(seen.files.iter().map(|own| own.state).collect())
    });
    assert_eq!(seen, Some(vec![AssetStatus::Ok]));
    assert_eq!(bench.state.seeing.threads(), 2);
    bench.drive.hush(false);
}

/// 見ることが途中で落ちても、その答えは「途中」で返り、次の答えには、また状態が入る。
#[test]
fn a_look_that_breaks_does_not_stop_the_next_one() {
    let (bench, _told) = song("seeing-breaks");
    bench.drive.break_once();
    assert_eq!(states(&shown(&bench, &tempo(91.0))), None);
    // 混んだ計算機では、0.2 秒に間に合わないことがある。落ちたままなら、何度尋ねても入らない。
    let seen = (0..50).find_map(|_| states(&shown(&bench, &Request::Show)));
    assert_eq!(seen, Some(vec![AssetStatus::Ok]));
}

/// CLI には、いままでどおり、見終えたものを返す。
#[test]
fn the_command_line_waits_for_the_files() {
    let (bench, _told) = song("seeing-cli");
    bench.drive.hush(true);
    std::thread::scope(|scope| {
        let asked = scope.spawn(|| handle(&bench.state, &Request::Show, From::Cli));
        assert_eq!(states(&shown(&bench, &Request::Show)), None);
        std::thread::sleep(Duration::from_millis(50));
        assert!(!asked.is_finished());
        bench.drive.hush(false);
        let view = asked.join().expect("no panic").expect("shown").into_view();
        assert_eq!(view.assets[0].state, AssetStatus::Ok);
    });
}
