//! 同じ場所の、違う書き方: 大文字と小文字、Unicode の合成と分解、firmlink、リンク。どの書き方で頼んでも、誤って断らず、同じ音を 2 度並べない
//! (#202)。
//!
//! 何が違う書き方なのかは、ボリュームが決める: macOS のふつうのボリュームは、大文字と小文字も、合成と分解も分けない。Linux のものは、どちらも
//! 分ける。だから、ボリュームに尋ね (同じ i ノードに着くか)、着かないところでは、裏側を確かめる: 別の場所として扱い、混ぜない。
//! macOS の側は、CI の `desktop` が動かす (`scripts/check.sh desktop`)。

use super::*;

use std::os::unix::fs::MetadataExt as _;

use aoto_ipc::{SoundEntry, SoundFolder};

/// 大文字と小文字、合成と分解の、どちらの違いも持てる名前。
const FOLDER: &str = "Café がく";
const SOUND: &str = "Kické が.wav";

/// 書き方 1 つ。
struct Spelling {
    how: &'static str,
    path: PathBuf,
    /// このボリュームでは、同じ場所に着くか。
    same: bool,
}

/// 2 つのパスが、いま、同じものに着くか。
fn is_same(one: &Path, other: &Path) -> bool {
    let id = |path: &Path| std::fs::metadata(path).ok().map(|it| (it.dev(), it.ino()));
    id(one).is_some() && id(one) == id(other)
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().and_then(|name| name.to_str());
    name.expect("a name").to_owned()
}

/// Unicode の濁点とアクセントを、分けて書いたもの。
fn apart(name: &str) -> String {
    let apart = name.replace('é', "e\u{301}").replace('が', "か\u{3099}");
    assert_ne!(apart, name, "分けても同じ名前では、試せない");
    apart
}

/// `path` の書き方を 1 つずつ。
fn spellings(path: &Path) -> Vec<Spelling> {
    let parent = path.parent().expect("a parent");
    let grand = parent.parent().expect("a grandparent");
    let below = path.strip_prefix("/").expect("an absolute path");
    let all = [
        ("as it is", path.to_owned()),
        (
            "dots",
            parent.join("..").join(name_of(parent)).join(name_of(path)),
        ),
        ("other case", parent.join(name_of(path).to_uppercase())),
        (
            "other case of the folder",
            grand
                .join(name_of(parent).to_uppercase())
                .join(name_of(path)),
        ),
        ("apart", parent.join(apart(&name_of(path)))),
        ("firmlink", Path::new("/System/Volumes/Data").join(below)),
    ];
    let all = all.map(|(how, other)| Spelling {
        how,
        same: is_same(path, &other),
        path: other,
    });
    assert!(all[0].same && all[1].same);
    // 大文字と小文字の 2 つは、そろって同じか、そろって違う。
    assert_eq!(all[2].same, all[3].same);
    all.into()
}

/// 名前に違いの出るフォルダと、音 2 つ。返すのは、フォルダの場所。
fn spelled(workspace: &Workspace) -> PathBuf {
    let folder = workspace.dir.join(FOLDER);
    workspace.sound(SOUND, 50);
    std::fs::remove_file(workspace.samples().join("Kick.wav")).expect("remove");
    std::fs::rename(workspace.samples(), &folder).expect("rename");
    folder
}

fn remove(path: &Path) -> Request {
    Request::SoundFolderRemove {
        path: path.to_owned(),
        expected: ANY,
    }
}

fn folders(view: &View) -> Vec<SoundFolder> {
    report(view).folders.clone()
}

/// 並んだ音のうち、`SOUND`。ほかに同じ音が並んでいないことも見る。
fn listed(app: &mut App) -> SoundEntry {
    let found = run(app, &search(""));
    let sounds = &report(&found).page.as_ref().expect("a page").sounds;
    assert_eq!(sounds.len(), 2, "{sounds:?}");
    let found = run(app, &search("kick"));
    let sounds = &report(&found).page.as_ref().expect("a page").sounds;
    assert_eq!(sounds.len(), 1, "{sounds:?}");
    sounds[0].clone()
}

/// `path` の音を、しるし `sound` で、見て、測って、取り込む。
fn use_it(app: &mut App, how: &str, path: &Path, sound: &SoundEntry) {
    let (path, seen) = (path.to_owned(), sound.seen.clone());
    for request in [
        Request::SoundOutline {
            path: path.clone(),
            seen: seen.clone(),
        },
        Request::SoundTempo {
            path: path.clone(),
            seen: seen.clone(),
        },
        Request::AssetImport {
            path,
            into: None,
            seen: Some(seen),
            expected: ANY,
        },
    ] {
        if let Err(error) = app.execute(&request) {
            panic!("{how}: {request:?}: {error}");
        }
    }
}

/// どの書き方で足しても、同じフォルダは 1 つ。2 度めは、ほかのフォルダと入れ子なのではなく、もうある。着かない書き方では、足せない。
#[test]
fn a_folder_is_added_once_however_it_is_spelled() {
    let workspace = Workspace::new("spelled-add");
    let folder = spelled(&workspace);
    for first in spellings(&folder) {
        let mut app = workspace.app();
        if !first.same {
            let error = app.execute(&add(&first.path)).expect_err("ない");
            let is_right = matches!(error, Error::Sounds(SoundError::NotAFolder { .. }));
            assert!(is_right, "{}: {error}", first.how);
            continue;
        }
        let added = folders(&run(&mut app, &add(&first.path)));
        assert_eq!(added.len(), 1, "{}", first.how);
        for then in spellings(&folder).into_iter().filter(|own| own.same) {
            let error = app.execute(&add(&then.path)).expect_err("もうある");
            let Error::Sounds(SoundError::Listed { path }) = &error else {
                panic!("{}, {}: {error}", first.how, then.how);
            };
            // 並んでいる書き方で言う。
            assert_eq!(*path, added[0].path, "{}, {}", first.how, then.how);
        }
        run(&mut app, &SCAN);
        let sound = listed(&mut app);
        use_it(&mut app, first.how, Path::new(&sound.path), &sound);
        run(&mut app, &remove(Path::new(&added[0].path)));
    }
}

/// どの書き方でも外せる。足したときの書き方 (リンクでも) で外せないと、並んだ書き方を写すまで外せない。着かない書き方では、外さない。
#[test]
fn a_folder_is_removed_however_it_is_spelled() {
    let workspace = Workspace::new("spelled-remove");
    let folder = spelled(&workspace);
    let link = workspace.dir.join("link");
    std::os::unix::fs::symlink(&folder, &link).expect("a link");
    let mut ways = spellings(&folder);
    ways.push(Spelling {
        how: "link",
        same: is_same(&folder, &link),
        path: link,
    });
    for first in ways.iter().filter(|own| own.same) {
        for then in &ways {
            let how = format!("{}, {}", first.how, then.how);
            let mut app = workspace.app();
            run(&mut app, &add(&first.path));
            match app.execute(&remove(&then.path)) {
                Ok(view) => assert!(then.same && folders(&view).is_empty(), "{how}"),
                Err(Error::Sounds(SoundError::NotListed { .. })) if !then.same => {
                    run(&mut app, &remove(&folder));
                }
                Err(error) => panic!("{how}: {error}"),
            }
        }
    }
}

/// 名前が似ているだけのフォルダや、中のフォルダは、外さない。
#[test]
fn only_the_same_folder_is_removed() {
    let workspace = Workspace::new("spelled-other");
    let folder = spelled(&workspace);
    std::fs::create_dir(folder.join("In")).expect("dir");
    std::fs::create_dir(workspace.dir.join("Cafe がく")).expect("dir");
    let mut app = workspace.app();
    run(&mut app, &add(&folder));
    for other in ["Cafe がく", "Café がく/In", "Café かく", ""] {
        let path = workspace.dir.join(other);
        let error = app.execute(&remove(&path)).expect_err("別のもの");
        assert!(
            matches!(error, Error::Sounds(SoundError::NotListed { .. })),
            "{other}: {error}"
        );
    }
    assert_eq!(folders(&app.execute(&SCAN).expect("scan")).len(), 1);
}

/// 並んだ音は、どの書き方で指しても使える。着かない書き方なら、ないと言う。替わったものは、どの書き方でも断る。
#[test]
fn a_sound_is_used_however_it_is_spelled_and_a_changed_one_never() {
    let workspace = Workspace::new("spelled-use");
    let folder = spelled(&workspace);
    let mut app = workspace.app();
    run(&mut app, &add(&folder));
    run(&mut app, &SCAN);
    let sound = listed(&mut app);
    let refusal = |app: &mut App, path: &Path| {
        let (path, seen) = (path.to_owned(), sound.seen.clone());
        let error = app.execute(&Request::SoundOutline { path, seen });
        aoto_app::refusal(&error.expect_err("使えない")).kind
    };
    for own in spellings(Path::new(&sound.path)) {
        if own.same {
            use_it(&mut app, own.how, &own.path, &sound);
        } else {
            let kind = refusal(&mut app, &own.path);
            assert_eq!(kind, FailureKind::SoundGone, "{}", own.how);
        }
    }
    let wav = aoto_cases::wav(aoto_cases::Shape::MONO, &[9; 40]);
    std::fs::write(folder.join(SOUND), wav).expect("wav");
    for own in spellings(Path::new(&sound.path))
        .iter()
        .filter(|own| own.same)
    {
        let kind = refusal(&mut app, &own.path);
        assert_eq!(kind, FailureKind::SoundChanged, "{}", own.how);
    }
}

/// 足したあと・調べたあとに、フォルダの名前の大文字と小文字だけを替えたとき。
///
/// 分けないボリュームでは、同じ場所: 並んだ音はそのまま使え、調べ直しても、いまの書き方で外しても、断らない。分けるボリュームでは、
/// 動いたことになる: 音はなくなり、いまの名前は、別のフォルダとして足す。
#[test]
fn a_folder_whose_case_was_changed_is_the_same_folder_where_the_volume_says_so() {
    let workspace = Workspace::new("spelled-case");
    let folder = spelled(&workspace);
    std::fs::create_dir(folder.join("Drums")).expect("dir");
    std::fs::rename(folder.join(SOUND), folder.join("Drums").join(SOUND)).expect("rename");
    let mut app = workspace.app();
    run(&mut app, &add(&folder));
    run(&mut app, &SCAN);
    let before = listed(&mut app);

    let now = workspace.dir.join(FOLDER.to_uppercase());
    std::fs::rename(&folder, &now).expect("rename");
    std::fs::rename(now.join("Drums"), now.join("DRUMS")).expect("rename");
    if !is_same(&folder, &now) {
        let path = PathBuf::from(&before.path);
        let seen = before.seen.clone();
        let gone = app.execute(&Request::SoundOutline { path, seen });
        let kind = aoto_app::refusal(&gone.expect_err("動いた")).kind;
        assert_eq!(kind, FailureKind::SoundGone);
        let scanned = folders(&run(&mut app, &SCAN));
        assert_eq!(scanned[0].state, SoundFolderState::Missing, "{scanned:?}");
        let error = app.execute(&remove(&now)).expect_err("並んでいない");
        assert!(matches!(error, Error::Sounds(SoundError::NotListed { .. })));
        assert_eq!(folders(&run(&mut app, &add(&now))).len(), 2);
        return;
    }
    use_it(&mut app, "before a scan", Path::new(&before.path), &before);
    for own in spellings(&now.join("DRUMS").join(SOUND)) {
        assert!(own.same || own.how == "firmlink", "{}", own.how);
        if own.same {
            use_it(&mut app, own.how, &own.path, &before);
        }
    }

    let scanned = folders(&run(&mut app, &SCAN));
    assert_eq!(scanned[0].state, SoundFolderState::Scanned, "{scanned:?}");
    let after = listed(&mut app);
    assert!(after.path.contains("DRUMS"), "{}", after.path);
    use_it(&mut app, "after a scan", Path::new(&after.path), &after);
    let left = folders(&run(&mut app, &remove(&now)));
    assert_eq!(left.len(), 0, "{left:?}");
}

/// 大文字と小文字だけ、合成と分解だけが違う隣は、分けるボリュームでは、別のフォルダで、別の音: どちらも足せて、片方のしるしで、もう片方は
/// 使えず、片方を外しても、もう片方は残る。分けないボリュームでは、隣は作れない。
#[test]
fn neighbours_that_differ_only_in_spelling_are_never_taken_for_one_another() {
    let workspace = Workspace::new("spelled-apart");
    let folder = spelled(&workspace);
    for twin in [FOLDER.to_uppercase(), apart(FOLDER)] {
        let other = workspace.dir.join(&twin);
        if is_same(&folder, &other) {
            std::fs::create_dir(&other).expect_err("もうある");
            continue;
        }
        std::fs::create_dir(&other).expect("dir");
        let twins = [
            folder.join(SOUND.to_uppercase().replace("WAV", "wav")),
            folder.join(apart(SOUND)),
            other.join(SOUND),
        ];
        // 大文字と小文字は分けても、合成と分解は分けないボリュームもある。
        let own = folder.join(SOUND);
        let twins = twins.iter().filter(|twin| !is_same(&own, twin));
        let copied = twins.map(|twin| std::fs::copy(&own, twin).expect("copy"));
        let all = copied.count() + 1;
        let mut app = workspace.app();
        run(&mut app, &add(&folder));
        assert_eq!(folders(&run(&mut app, &add(&other))).len(), 2, "{twin}");
        run(&mut app, &SCAN);
        let found = run(&mut app, &search("kick"));
        let sounds = &report(&found).page.as_ref().expect("a page").sounds;
        assert_eq!(sounds.len(), all, "{twin}: {sounds:?}");
        for sound in sounds {
            for to in sounds {
                let (path, seen) = (PathBuf::from(&to.path), sound.seen.clone());
                let drawn = app.execute(&Request::SoundOutline { path, seen });
                let is_own = to.path == sound.path;
                assert_eq!(drawn.is_ok(), is_own, "{}: {}", sound.path, to.path);
            }
        }
        let left = folders(&run(&mut app, &remove(&other)));
        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(Path::new(&left[0].path), folder);
        run(&mut app, &remove(&folder));
    }
}
