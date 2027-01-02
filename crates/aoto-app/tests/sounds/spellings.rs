//! 同じ場所の、違う書き方: 大文字と小文字、Unicode の合成と分解、firmlink、リンク。どの書き方で頼んでも、誤って断らず、同じ音を 2 度並べない
//! (#202)。大文字と小文字を分けないボリューム (macOS のふつうのもの) で試す。

use super::*;

use aoto_ipc::{SoundEntry, SoundFolder};

/// 大文字と小文字、合成と分解の、どちらの違いも持てる名前。
const FOLDER: &str = "Café がく";
const SOUND: &str = "Kické が.wav";

/// `path` の書き方を 1 つずつ。どれも、いま `path` にあるものに着く。
fn spellings(path: &Path) -> Vec<(&'static str, PathBuf)> {
    let name = |path: &Path| {
        let name = path.file_name().and_then(|name| name.to_str());
        name.expect("a name").to_owned()
    };
    let parent = path.parent().expect("a parent");
    let grand = parent.parent().expect("a grandparent");
    let apart = name(path)
        .replace('é', "e\u{301}")
        .replace('が', "か\u{3099}");
    assert_ne!(apart, name(path), "分けても同じ名前では、試せない");
    let below = path.strip_prefix("/").expect("an absolute path");
    let all = vec![
        ("as it is", path.to_owned()),
        ("other case", parent.join(name(path).to_uppercase())),
        (
            "other case of the folder",
            grand.join(name(parent).to_uppercase()).join(name(path)),
        ),
        ("apart", parent.join(apart)),
        ("firmlink", Path::new("/System/Volumes/Data").join(below)),
        (
            "dots",
            parent.join("..").join(name(parent)).join(name(path)),
        ),
    ];
    for (how, other) in &all {
        assert!(other.exists(), "{how}: {} に着かない", other.display());
    }
    all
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

/// どの書き方で足しても、同じフォルダは 1 つ。2 度めは、ほかのフォルダと入れ子なのではなく、もうある。
#[test]
fn a_folder_is_added_once_however_it_is_spelled() {
    let workspace = Workspace::new("spelled-add");
    let folder = spelled(&workspace);
    for (first, path) in spellings(&folder) {
        let mut app = workspace.app();
        let added = folders(&run(&mut app, &add(&path)));
        assert_eq!(added.len(), 1, "{first}");
        for (then, other) in spellings(&folder) {
            let error = app.execute(&add(&other)).expect_err("もうある");
            let Error::Sounds(SoundError::Listed { path }) = &error else {
                panic!("{first}, {then}: {error}");
            };
            assert_eq!(
                *path, added[0].path,
                "{first}, {then}: 並んでいる書き方で言う"
            );
        }
        run(&mut app, &SCAN);
        let sound = listed(&mut app);
        use_it(&mut app, first, Path::new(&sound.path), &sound);
        run(&mut app, &remove(Path::new(&added[0].path)));
    }
}

/// どの書き方でも外せる。足したときの書き方 (リンクでも) で外せないと、並んだ書き方を写すまで外せない。
#[test]
fn a_folder_is_removed_however_it_is_spelled() {
    let workspace = Workspace::new("spelled-remove");
    let folder = spelled(&workspace);
    let link = workspace.dir.join("link");
    std::os::unix::fs::symlink(&folder, &link).expect("a link");
    let mut ways = spellings(&folder);
    ways.push(("link", link));
    for (first, path) in &ways {
        for (then, other) in &ways {
            let mut app = workspace.app();
            run(&mut app, &add(path));
            let left = match app.execute(&remove(other)) {
                Ok(view) => folders(&view),
                Err(error) => panic!("{first}, {then}: {error}"),
            };
            assert!(left.is_empty(), "{first}, {then}: {left:?}");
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

/// 並んだ音は、どの書き方で指しても使える。替わったものは、どの書き方でも断る。
#[test]
fn a_sound_is_used_however_it_is_spelled_and_a_changed_one_never() {
    let workspace = Workspace::new("spelled-use");
    let folder = spelled(&workspace);
    let mut app = workspace.app();
    run(&mut app, &add(&folder));
    run(&mut app, &SCAN);
    let sound = listed(&mut app);
    for (how, path) in spellings(Path::new(&sound.path)) {
        use_it(&mut app, how, &path, &sound);
    }
    let wav = aoto_cases::wav(aoto_cases::Shape::MONO, &[9; 40]);
    std::fs::write(folder.join(SOUND), wav).expect("wav");
    for (how, path) in spellings(Path::new(&sound.path)) {
        let seen = sound.seen.clone();
        let error = app.execute(&Request::SoundOutline { path, seen });
        let error = error.expect_err("替わった");
        let kind = aoto_app::refusal(&error).kind;
        assert_eq!(kind, FailureKind::SoundChanged, "{how}: {error}");
    }
}

/// 足したあと・調べたあとに、フォルダの名前の大文字と小文字だけを替えても、同じ場所: 並んだ音はそのまま使え、調べ直しても、
/// いまの書き方で外しても、断らない。
#[test]
fn a_folder_whose_case_was_changed_is_still_the_same_folder() {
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
    use_it(&mut app, "before a scan", Path::new(&before.path), &before);
    for (how, path) in spellings(&now.join("DRUMS").join(SOUND)) {
        use_it(&mut app, how, &path, &before);
    }

    let scanned = folders(&run(&mut app, &SCAN));
    assert_eq!(scanned[0].state, SoundFolderState::Scanned, "{scanned:?}");
    let after = listed(&mut app);
    assert!(after.path.contains("DRUMS"), "{}", after.path);
    use_it(&mut app, "after a scan", Path::new(&after.path), &after);
    let left = folders(&run(&mut app, &remove(&now)));
    assert_eq!(left.len(), 0, "{left:?}");
}
