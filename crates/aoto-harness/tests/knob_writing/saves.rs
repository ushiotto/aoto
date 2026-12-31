//! つまみを触っているあいだの保存。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use aoto_props::{Op, Over};

use super::rig::*;

/// フォルダの中のファイルの、場所と中身。
type Contents = BTreeMap<PathBuf, Vec<u8>>;

fn contents(folder: &Path, all: &mut Contents) {
    for own in std::fs::read_dir(folder).expect("list") {
        let own = own.expect("an entry").path();
        if own.is_dir() {
            contents(&own, all);
        } else {
            all.insert(own.clone(), std::fs::read(&own).expect("read"));
        }
    }
}

/// どの操作の前にも、そのときのフォルダを写しておくディスク。
#[derive(Clone)]
struct Watched {
    folder: PathBuf,
    seen: Arc<Mutex<Vec<Contents>>>,
}

aoto_props::files!(Watched);
impl Over for Watched {
    fn around<T>(&self, _: Op, act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        let mut now = Contents::new();
        contents(&self.folder, &mut now);
        self.seen.lock().expect("lock").push(now);
        act()
    }
}

/// 触っているつまみの線は、保存の始まりを書き留めるより先に、記録に入る: どこで落ちても、戻るのは保存の前か後のどちらかで、
/// 線のないものを「保存してある」と言わない。
#[test]
fn a_save_with_a_hand_on_a_knob_can_be_cut_off_anywhere() {
    let folder = aoto_cases::Folder::new("knob-saves");
    let song = folder.join("song.aoto");
    let recovery = folder.join("recovery");
    let seen = Arc::<Mutex<Vec<Contents>>>::default();
    let save = Request::Save {
        path: Some(song.clone()),
        overwrite: None,
        expected: Expected::NOTHING,
    };
    let mut rig = Rig::new(4.0);
    let session = rig.app.document().session().clone();
    rig.app = App::with_sound_and_recovery(session, rig.deck.clone(), Ok(&recovery)).with_files(
        Watched {
            folder: folder.to_path_buf(),
            seen: Arc::clone(&seen),
        },
    );
    rig.app.execute(&save).expect("the first save");
    rig.run(Command::TempoSet { bpm: 90.0 });
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(100);
    rig.turn_now("a", 0.5);
    rig.play(100);
    let form = |session: &Session| aoto_file::format::encode(session).expect("encode");
    let before = form(rig.app.document().session());
    seen.lock().expect("lock").clear();
    rig.app.execute(&save).expect("the save");
    let after = form(rig.app.document().session());
    assert!(before != after && rig.at(PAN, 0.25).is_some());
    drop(rig);

    let crashes = std::mem::take(&mut *seen.lock().expect("lock"));
    // 装置に届かせるのは、保存の始まりを書いたあとの 1 度だけ。電源が切れても線が残るのは、線がその前にあるときだけ。
    let mut lines = 0;
    for bytes in crashes.iter().flat_map(BTreeMap::values) {
        let text = String::from_utf8_lossy(bytes);
        let Some((until, after)) = text.split_once(r#" {"saving":"#) else {
            continue;
        };
        assert!(until.contains(r#" {"draw":"#) && !after.contains(r#" {"draw":"#));
        lines += 1;
    }
    assert!(lines > 0, "the line was never seen");
    let mut written = 0;
    for (at, left) in crashes.iter().enumerate() {
        for own in [&recovery, &folder.to_path_buf()] {
            for own in std::fs::read_dir(own).expect("list") {
                let own = own.expect("an entry").path();
                if own.is_file() {
                    std::fs::remove_file(own).expect("clear");
                }
            }
        }
        for (own, bytes) in left {
            std::fs::write(own, bytes).expect("put back");
        }
        let mut app = App::with_recovery(Session::default(), &recovery, |_| {});
        let listed = app.view().recovery;
        let recover = Request::Recover {
            journal: listed[0].journal,
            force: false,
            expected: Expected::NOTHING,
        };
        let done = app.execute(&recover);
        assert!(done.is_ok(), "{at}: {}", done.expect_err("refused"));
        let now = form(app.document().session());
        assert!(now == before || now == after, "{at}: neither");
        let file = form(&aoto_file::load(&song).expect("load"));
        assert_eq!(app.document().dirty(), file != now, "{at}");
        written += usize::from(file == after);
        let edit = Request::dispatch(Command::TempoSet { bpm: 77.0 });
        assert!(app.execute(&edit).expect("an edit").dirty, "{at}");
    }
    assert!(written > 1 && written < crashes.len(), "{written}");
}

/// 書き始める前に断られた保存は、触っているつまみも、履歴も変えない。
#[test]
fn a_save_refused_before_it_begins_leaves_the_hand_alone() {
    let folder = aoto_cases::Folder::new("knob-early");
    let assets = folder.join("other.assets");
    std::fs::create_dir(&assets).expect("the sounds of another project");
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    rig.turn_now("a", 0.5);
    rig.play(100);
    let before = rig.app.document().clone();
    for path in [None, Some(assets.join("song.aoto"))] {
        let save = Request::Save {
            path,
            overwrite: None,
            expected: Expected::NOTHING,
        };
        rig.app.execute(&save).expect_err("refused");
        assert_eq!(rig.app.document(), &before);
        assert_eq!(rig.hands(), 1);
    }
    assert_eq!(std::fs::read_dir(&assets).expect("list").count(), 0);
}
