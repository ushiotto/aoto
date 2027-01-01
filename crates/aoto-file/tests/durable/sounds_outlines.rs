//! まだ取り込んでいない音の波形の絵: プロジェクトの音と同じ絵であること、見たファイルのものだけを見せること、控えが壊れても・
//! 置けなくても絵は出ること、控えを利用者のフォルダに書かないこと。

use std::cell::Cell;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use aoto_file::assets::{self, Task};
use aoto_file::sounds::{Outline, Token};
use aoto_file::{
    AssetError, AssetFolder, Disk, FileError, Files, Held, Progress, SoundError, LOCK_WAIT,
};

use crate::assets::wav;
use crate::sounds::{put, with, Midway, Shelf};
use crate::sounds_safety::{everything, midway, Before};

const FRAMES: u16 = 30_000;

/// 調べ終えた、音 1 つのフォルダ。
pub(crate) struct Listed {
    pub(crate) shelf: Shelf,
    pub(crate) root: PathBuf,
    pub(crate) path: PathBuf,
}

impl Listed {
    fn new(name: &str) -> Self {
        Self::of(name, &wav(FRAMES, 1))
    }

    pub(crate) fn of(name: &str, sound: &[u8]) -> Self {
        let shelf = Shelf::new(name);
        let root = shelf.root("Samples");
        let path = root.join("a.wav");
        put(&path, sound);
        shelf.add(&root).expect("add");
        shelf.scan();
        Self { shelf, root, path }
    }

    pub(crate) fn seen(&self) -> Token {
        let all = self.shelf.all();
        let sound = all.into_iter().find(|sound| sound.path == self.path);
        sound.expect("listed").seen
    }

    pub(crate) fn draw(&self, files: impl Files) -> Result<Outline, SoundError> {
        let seen = self.seen();
        let drawn = with(files, |task| {
            self.shelf.home.outline(&task, &self.path, &seen)
        });
        drawn.map(|(outline, _)| outline)
    }

    /// 控えてあれば、音を読まない。
    fn is_kept(&self) -> bool {
        let sounds = Cell::new(0);
        let counting = Midway(|| {
            sounds.set(sounds.get() + 1);
            Ok(())
        });
        let outline = self.draw(counting).expect("outline");
        assert_eq!(outline.points, self.expected());
        assert_eq!(outline.not_kept, None);
        sounds.get() == 0
    }

    /// プロジェクトに取り込んだときの絵。
    fn expected(&self) -> Vec<[i16; 2]> {
        let folder = AssetFolder::at(&Disk, &self.shelf.root("project").join("song.aoto.assets"));
        let folder = folder.expect("folder");
        let source = with(Disk, |task| {
            let held = Held::default();
            let made = assets::prepare_import(task, &folder, held, &self.path, None);
            let (source, ready) = made.expect("import");
            ready.commit(&folder).expect("commit");
            source
        });
        let loaded = folder.load(&Disk, &source, &Progress::default());
        loaded.expect("load").outline().to_vec()
    }

    /// この音の絵を控えるファイル。
    fn place(&self) -> PathBuf {
        let seen = self.seen();
        let first = seen.as_str().chars().next().expect("a digit");
        self.shelf.app().join(format!("outlines-{first}.index"))
    }

    /// 控えのファイル (排他のものは除く)。
    fn kept_files(&self) -> Vec<PathBuf> {
        let all = std::fs::read_dir(self.shelf.app()).expect("list");
        let all = all.map(|entry| entry.expect("entry").path());
        let is_ours = |path: &PathBuf| {
            let name = path.file_name().expect("name").to_string_lossy();
            name.starts_with("outlines-")
        };
        all.filter(is_ours).collect()
    }
}

/// 取り込む前の絵は、取り込んだあとの絵と同じ。2 度めは控えたもので、音は読まない。音のフォルダは何も変わらない。
#[test]
fn an_outline_is_the_one_of_the_imported_sound_and_is_made_once() {
    let listed = Listed::new("outline");
    let before = everything(&listed.root);
    let outline = listed.draw(Disk).expect("outline");
    assert_eq!(outline.shape, (1, 48_000, u64::from(FRAMES)));
    assert_eq!(outline.points, listed.expected());
    assert_eq!(outline.points.len(), 1024);
    assert_eq!(outline.not_kept, None);
    assert!(listed.is_kept());
    // 別のプロセスからも。
    let home = aoto_file::SoundHome::at(&listed.shelf.app());
    let reading = Midway(|| Err(std::io::Error::other("the sound was read")));
    let again = with(reading, |task| {
        home.outline(&task, &listed.path, &listed.seen())
    });
    assert_eq!(again.expect("kept").0, outline);
    assert_eq!(everything(&listed.root), before);
    assert_eq!(listed.kept_files(), [listed.place()]);
}

/// 右と左が違う音も、取り込んだときと同じ絵になる。
#[test]
fn a_stereo_sound_has_the_outline_of_the_imported_one() {
    let mut stereo = wav(FRAMES, 0);
    stereo[22] = 2;
    stereo[28..32].copy_from_slice(&192_000_u32.to_le_bytes());
    stereo[32] = 4;
    let frames = stereo[44..].as_chunks_mut::<4>().0;
    for (at, [a, b, c, d]) in frames.iter_mut().enumerate() {
        let left = i16::try_from(at / 2).expect("small");
        [*a, *b] = left.to_le_bytes();
        [*c, *d] = (-2 * left).to_le_bytes();
    }
    let listed = Listed::of("outline-stereo", &stereo);
    let outline = listed.draw(Disk).expect("outline");
    assert_eq!(outline.shape, (2, 48_000, u64::from(FRAMES) / 2));
    assert_eq!(outline.points, listed.expected());
    let [low, high] = outline.points[1023];
    assert!(low < -400 && high > 200, "片方だけを見た: {low} {high}");
    assert!(listed.is_kept());
}

/// 絵を返すのは、読み終えたときも、頼まれた場所に、頼まれたファイルがあるときだけ。作るときも、控えを見せるときも同じ。
#[test]
fn an_outline_is_never_shown_when_the_sound_went_away_or_changed_meanwhile() {
    for kept in [false, true] {
        for moving in [false, true] {
            // どの読み込みの前に起きても。
            for at in 0.. {
                let listed = Listed::new("outline-meanwhile");
                if kept {
                    listed.draw(Disk).expect("outline");
                }
                let reads = Cell::new(0);
                let act = Before(|what| {
                    if what.is_some() || reads.replace(reads.get() + 1) != at {
                        return;
                    }
                    if moving {
                        std::fs::rename(&listed.root, listed.root.with_extension("away"))
                            .expect("move");
                    } else {
                        std::fs::write(&listed.path, wav(48, 9)).expect("write");
                    }
                });
                let seen = listed.seen();
                let drawn = with(act, |task| {
                    listed.shelf.home.outline(&task, &listed.path, &seen)
                });
                if reads.get() <= at {
                    drawn.expect("nothing happened");
                    assert!(at > 1, "読み込みの前に、何も起きていない");
                    break;
                }
                let error = drawn.map(drop);
                let error = error.expect_err("it is not the listed one any more");
                let told = match error {
                    SoundError::File(FileError::Asset(AssetError::SoundGone { .. })) => moving,
                    SoundError::File(FileError::Asset(AssetError::SoundChanged { .. })) => !moving,
                    _ => false,
                };
                assert!(told, "{kept} {moving} {at}: {error}");
            }
        }
    }
}

/// 上限より長くなった控えを置き換えるときも、やめると言われたなら、前のものを残す。
#[test]
fn a_cancelled_outline_never_takes_the_cache_away() {
    let listed = Listed::new("outline-cancelled");
    listed.draw(Disk).expect("outline");
    let mut long = std::fs::read(listed.place()).expect("read");
    long.resize(2 * 1024 * 1024, 0);
    let (mut accepted, mut refused) = (0, 0);
    for at in 0.. {
        std::fs::write(listed.place(), &long).expect("write");
        let progress = Progress::default();
        let (count, answer) = (Cell::new(0), Cell::new(None));
        let task = Task {
            files: Before(|_| {
                if count.replace(count.get() + 1) == at {
                    answer.set(Some(progress.cancel()));
                }
            }),
            wait: LOCK_WAIT,
            progress: &progress,
        };
        let done = listed
            .shelf
            .home
            .outline(&task, &listed.path, &listed.seen());
        let now = std::fs::read(listed.place()).expect("the cache is there");
        if answer.get() == Some(true) {
            assert!(matches!(done, Err(SoundError::Cancelled)), "{at}: {done:?}");
            assert_eq!(now, long, "{at}");
            accepted += 1;
        } else {
            done.unwrap_or_else(|error| panic!("{at}: {error}"));
            assert_ne!(now, long, "{at}");
            if answer.get().is_none() {
                break;
            }
            refused += 1;
        }
    }
    assert!(accepted > 3 && refused > 0, "{accepted} / {refused}");
}

/// 控えのファイルは 16 個なので、17 個の音のどれか 2 つは、同じファイルに入る。それでも、どの音にも自分の絵が出る。
#[test]
fn sounds_that_share_a_cache_file_keep_their_own_outlines() {
    let listed = Listed::new("outline-shared");
    for seed in 2..=17 {
        put(
            &listed.root.join(format!("{seed}.wav")),
            &wav(u16::from(seed), seed),
        );
    }
    listed.shelf.scan();
    let draw = |files: &dyn Fn() -> std::io::Result<()>| -> Vec<Outline> {
        let all = listed.shelf.all().into_iter();
        all.map(|sound| {
            let home = &listed.shelf.home;
            let drawn = with(Midway(files), |task| {
                home.outline(&task, &sound.path, &sound.seen)
            });
            drawn.expect("outline").0
        })
        .collect()
    };
    let made = draw(&|| Ok(()));
    assert_eq!(made.len(), 17);
    assert!(listed.kept_files().len() <= 16);
    let mut lengths: Vec<usize> = made.iter().map(|it| it.points.len()).collect();
    lengths.sort_unstable();
    assert_eq!(lengths, (2..=17).chain([1024]).collect::<Vec<_>>());
    let kept = draw(&|| Err(std::io::Error::other("the sound was read")));
    assert_eq!(kept, made);
}

/// しるしのファイルでなければ、控えがあっても見せない。
#[test]
fn an_outline_is_shown_only_for_the_file_that_was_listed() {
    let listed = Listed::new("outline-seen");
    let first = listed.draw(Disk).expect("outline");
    let seen = listed.seen();
    let ask = |path: &Path| {
        with(&Disk, |task| listed.shelf.home.outline(&task, path, &seen)).map(|(it, _)| it)
    };
    let changed = |outcome: Result<Outline, SoundError>| {
        let changed = matches!(
            outcome,
            Err(SoundError::File(FileError::Asset(
                AssetError::SoundChanged { .. }
            )))
        );
        assert!(changed, "{outcome:?}");
    };
    // 同じ長さの、違う中身。
    let beside = listed.root.join("b.wav");
    put(&beside, &wav(FRAMES, 99));
    changed(ask(&beside));
    std::fs::rename(&beside, &listed.path).expect("replace");
    changed(ask(&listed.path));
    listed.shelf.scan();
    let second = listed.draw(Disk).expect("the new one");
    assert_eq!(second.points, listed.expected());
    assert_eq!(second.shape, first.shape);
    // フォルダがリンクに替わったら、その先の同じファイルでも、並べたものではない。
    let seen = listed.seen();
    let ask = || {
        with(&Disk, |task| {
            listed.shelf.home.outline(&task, &listed.path, &seen)
        })
    };
    let moved = listed.shelf.root("elsewhere").join("Samples");
    std::fs::rename(&listed.root, &moved).expect("move");
    symlink(&moved, &listed.root).expect("link");
    changed(ask().map(|(it, _)| it));
    std::fs::remove_file(&listed.root).expect("unlink");
    let gone = ask().expect_err("gone");
    assert!(
        matches!(
            gone,
            SoundError::File(FileError::Asset(AssetError::SoundGone { .. }))
        ),
        "{gone}"
    );
}

/// 読んでいるあいだに変わった・やめると言われたなら、途中までの絵は、見せも控えもしない。
#[test]
fn a_sound_that_changes_while_it_is_read_and_a_cancelled_outline_keep_nothing() {
    let listed = Listed::new("outline-midway");
    let grow = midway(|| {
        let file = std::fs::File::options().append(true).open(&listed.path);
        std::io::Write::write_all(&mut file.expect("open"), b"more").expect("write");
    });
    let error = listed.draw(grow).expect_err("it changed");
    assert!(
        matches!(
            error,
            SoundError::File(FileError::Asset(AssetError::SoundChanged { .. }))
        ),
        "{error}"
    );
    // 開いたファイルはそのままでも、もとの場所からなくなった。
    put(&listed.path, &wav(FRAMES, 1));
    listed.shelf.scan();
    let away = listed.root.with_extension("away");
    let error = listed
        .draw(midway(|| {
            std::fs::rename(&listed.root, &away).expect("move");
        }))
        .expect_err("it went away");
    let gone = matches!(
        error,
        SoundError::File(FileError::Asset(AssetError::SoundGone { .. }))
    );
    assert!(gone, "{error}");
    assert_eq!(listed.kept_files(), [] as [PathBuf; 0]);
    std::fs::rename(&away, &listed.root).expect("back");
    // 1 度には読みきれない長さ: 読んでいる途中で、やめると言われる。
    put(&listed.path, &wav(60_000, 1));
    listed.shelf.scan();
    let progress = Progress::default();
    let reads = Cell::new(0);
    let task = Task {
        files: Midway(|| {
            reads.set(reads.get() + 1);
            assert!(progress.cancel());
            Ok(())
        }),
        wait: LOCK_WAIT,
        progress: &progress,
    };
    let stopped = listed
        .shelf
        .home
        .outline(&task, &listed.path, &listed.seen());
    assert!(matches!(stopped, Err(SoundError::Cancelled)), "{stopped:?}");
    assert_eq!(reads.get(), 1, "やめると言われたあとも読んだ");
    assert_eq!(listed.kept_files(), [] as [PathBuf; 0]);
    assert!(!listed.is_kept());
    assert!(listed.is_kept());
}

/// ヘッダーを読むあいだも、読み終えたことが 1 つずつ伝わり (遅いだけのディスクを、答えないとみなさないように)、やめれば止まる。
#[test]
fn reading_the_header_is_heard_and_can_be_cancelled() {
    const CHUNKS: u16 = 50;
    let sound = wav(48, 1);
    let mut long = sound[..36].to_vec();
    for _ in 0..CHUNKS {
        long.extend(b"LIST\xc8\0\0\0");
        long.resize(long.len() + 200, 0);
    }
    long.extend(&sound[36..]);
    let bytes = u32::try_from(long.len() - 8).expect("short");
    long[4..8].copy_from_slice(&bytes.to_le_bytes());
    let listed = Listed::of("outline-header", &long);
    let seen = listed.seen();
    let ask = |progress: &Progress| {
        let task = Task {
            files: Disk,
            wait: LOCK_WAIT,
            progress,
        };
        listed.shelf.home.outline(&task, &listed.path, &seen)
    };
    // `Disk` は伝えないので、伝わったのは、どれもヘッダー。
    let whole = Progress::default();
    ask(&whole).expect("outline");
    assert!(whole.answers() > u64::from(CHUNKS), "{}", whole.answers());
    let cancelled = Progress::default();
    assert!(cancelled.cancel());
    let stopped = ask(&cancelled);
    assert!(matches!(stopped, Err(SoundError::Cancelled)), "{stopped:?}");
    assert_eq!(cancelled.answers(), 0);
}

/// 壊れた控えは、作り直して置き換える。頼みは断らない。
#[test]
fn a_damaged_cache_is_made_again_and_never_in_the_way() {
    let listed = Listed::new("outline-damaged");
    listed.draw(Disk).expect("outline");
    let whole = std::fs::read(listed.place()).expect("read");
    let head = whole
        .iter()
        .position(|byte| *byte == b'\n')
        .expect("a line")
        + 1;
    let mut damaged: Vec<Vec<u8>> = [head, head + 10, head + 40, head + 41, whole.len() - 1]
        .map(|at| {
            let mut one = whole.clone();
            one[at] ^= 1;
            one
        })
        .to_vec();
    damaged.extend([head, head + 20, whole.len() - 1].map(|cut| whole[..cut].to_vec()));
    // 別の版と、上限より長いもの。
    damaged.push([b"aoto-sound-outlines 9\n", &whole[head..]].concat());
    let mut long = whole.clone();
    long.resize(2 * 1024 * 1024, 0);
    damaged.push(long);
    for (at, damaged) in damaged.iter().enumerate() {
        std::fs::write(listed.place(), damaged).expect("write");
        assert!(!listed.is_kept(), "{at}");
        assert!(listed.is_kept(), "{at}: 直っていない");
        assert_eq!(std::fs::read(listed.place()).expect("read"), whole, "{at}");
    }
}

/// 控える場所を使えなくても、絵は出る。控えられなかったことを言い、そこにあるものは変えない。
#[test]
fn an_outline_that_cannot_be_kept_is_still_shown_and_says_so() {
    let listed = Listed::new("outline-place");
    let keep = listed.root.join("keep.wav");
    put(&keep, &wav(48, 7));
    let before = everything(&listed.root);
    let refused = |what: &str| {
        let outline = listed.draw(Disk).expect(what);
        assert_eq!(outline.points, listed.expected(), "{what}");
        let why = outline.not_kept.expect(what);
        assert!(why.contains("outlines-"), "{what}: {why}");
        assert_eq!(everything(&listed.root), before, "{what}");
        assert_eq!(listed.kept_files(), [listed.place()], "{what}");
    };
    symlink(&keep, listed.place()).expect("link");
    refused("利用者の音を指すリンク");
    std::fs::remove_file(listed.place()).expect("unlink");
    symlink(listed.root.join("new"), listed.place()).expect("link");
    refused("利用者のフォルダの、まだない名前を指すリンク");
    std::fs::remove_file(listed.place()).expect("unlink");
    put(&listed.place(), b"notes of mine");
    refused("aoto のものでないファイル");
    assert_eq!(
        std::fs::read(listed.place()).expect("read"),
        b"notes of mine"
    );
    std::fs::remove_file(listed.place()).expect("remove");
    assert!(!listed.is_kept());
    assert!(listed.is_kept());
}

/// aoto の場所が、あとから見るフォルダの中に入っていたら、控えない。
#[test]
fn no_outline_is_kept_inside_a_sound_folder() {
    let listed = Listed::new("outline-inside");
    let seen = listed.seen();
    let app = listed.shelf.app();
    // 設定を手で書き換えて、aoto の場所を含むフォルダを見ることにする。
    let setting = app.join("sounds.json");
    let text = std::fs::read_to_string(&setting).expect("read");
    let outer = app.parent().expect("parent").to_string_lossy().into_owned();
    let inner = listed.root.to_string_lossy().into_owned();
    std::fs::write(&setting, text.replace(&inner, &outer)).expect("write");
    let before = std::fs::read_dir(&app).expect("list").count();
    let drawn = with(&Disk, |task| {
        listed.shelf.home.outline(&task, &listed.path, &seen)
    });
    let why = drawn.expect("outline").0.not_kept.expect("not kept");
    assert!(why.contains(&outer), "{why}");
    assert_eq!(std::fs::read_dir(&app).expect("list").count(), before);
}
