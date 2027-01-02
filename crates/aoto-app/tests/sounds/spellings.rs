//! 同じ場所の、違う書き方。
use super::*;

/// `path` の書き方を 1 つずつ。
fn spellings(path: &Path) -> Vec<(&'static str, PathBuf)> {
    let name = path
        .file_name()
        .and_then(|own| own.to_str())
        .expect("a name");
    let parent = path.parent().expect("a parent");
    let apart = name.replace('é', "e\u{301}").replace("が", "か\u{3099}");
    vec![
        ("same", path.to_owned()),
        ("case", parent.join(name.to_uppercase())),
        (
            "parent case",
            parent
                .parent()
                .expect("grand")
                .join(
                    parent
                        .file_name()
                        .and_then(|own| own.to_str())
                        .expect("name")
                        .to_uppercase(),
                )
                .join(name),
        ),
        ("nfd", parent.join(apart)),
        (
            "firmlink",
            Path::new("/System/Volumes/Data").join(path.strip_prefix("/").expect("absolute")),
        ),
        ("slash", PathBuf::from(format!("{}/", path.display()))),
        ("dot", parent.join(".").join(name)),
    ]
}

#[test]
fn zz_explore() {
    let workspace = Workspace::new("spell");
    let folder = workspace.dir.join("Café がく");
    std::fs::rename(workspace.samples(), &folder).expect("rename");
    std::fs::rename(folder.join("Kick.wav"), folder.join("Kické.wav")).expect("rename");
    for (how, other) in spellings(&folder) {
        let mut app = App::with_recovery(
            Session::demo(),
            &workspace.dir.join(format!("r{how}")),
            |_| {},
        )
        .with_sounds(Ok(SoundHome::at(&workspace.dir.join(format!("app{how}")))));
        let say = |what: &str, out: Result<View, Error>| match out {
            Ok(view) => println!(
                "X {how} / {what}: ok {:?}",
                view.sounds.as_ref().map(|own| (
                    own.folders
                        .iter()
                        .map(|own| own.path.clone())
                        .collect::<Vec<_>>(),
                    own.page.as_ref().map(|own| own.sounds.len())
                ))
            ),
            Err(error) => println!("X {how} / {what}: ERR {error}"),
        };
        println!("X {how}: exists {}", other.exists());
        say("add", app.execute(&add(&other)));
        say("add again", app.execute(&add(&folder)));
        say(
            "remove other",
            app.execute(&Request::SoundFolderRemove {
                path: other.clone(),
                expected: ANY,
            }),
        );
        let _ = app.execute(&add(&folder));
        say("add other after", app.execute(&add(&other)));
        say("scan", app.execute(&SCAN));
        say("search", app.execute(&search("kick")));
        let found = run(&mut app, &search("kick"));
        let Some(kick) = report(&found)
            .page
            .as_ref()
            .and_then(|own| own.sounds.first())
            .cloned()
        else {
            continue;
        };
        for (way, path) in spellings(Path::new(&kick.path)) {
            if way == "slash" {
                continue;
            }
            let from = std::time::Instant::now();
            let out = app.execute(&Request::SoundOutline {
                path: path.clone(),
                seen: kick.seen.clone(),
            });
            println!(
                "X {how} / outline {way}: {} {:?}",
                out.as_ref()
                    .err()
                    .map_or("ok".to_owned(), ToString::to_string),
                from.elapsed()
            );
            let out = app.execute(&Request::AssetImport {
                path,
                into: None,
                seen: Some(kick.seen.clone()),
                expected: ANY,
            });
            println!(
                "X {how} / import {way}: {}",
                out.as_ref()
                    .err()
                    .map_or("ok".to_owned(), ToString::to_string)
            );
        }
        if how == "same" {
            let moved = workspace.dir.join("CAFÉ がく");
            std::fs::rename(&folder, &moved).expect("case only");
            say("renamed: scan", app.execute(&SCAN));
            say("renamed: search", app.execute(&search("kick")));
            println!(
                "X renamed: {:?}",
                app.execute(&SCAN)
                    .map(|own| own.sounds.map(|own| own.folders))
            );
            say("renamed: add", app.execute(&add(&moved)));
            say(
                "renamed: remove",
                app.execute(&Request::SoundFolderRemove {
                    path: moved.clone(),
                    expected: ANY,
                }),
            );
            std::fs::rename(&moved, &folder).expect("back");
        }
    }
}
