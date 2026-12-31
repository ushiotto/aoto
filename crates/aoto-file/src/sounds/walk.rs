//! 音のフォルダを調べる。フォルダを深さの順にたどり、名前は 1 つずつ読む: 持つのは、見つけた音と、これから入るフォルダの名前だけ。

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::index::{encode, Encoded, Entry, Mark, Opened, Problem, Root, Shape, SHOWN_UNREADABLE};
use super::source::{Kind, Opened as Reading, Seen, Source};
use super::{SoundError, Tally, Unread, MAX_DEPTH, MAX_HEADER_BYTES, MAX_NAMES, MAX_SOUNDS};
use crate::assets::{examine, Task};
use crate::dir::is_exhausted;
use crate::{AssetError, FileError, Files};

/// aoto が取り込める音の拡張子。
const WAV: [&str; 2] = ["wav", "wave"];

/// aoto が取り込めない音の拡張子。数だけを言う。
const OTHER_AUDIO: [&str; 12] = [
    "aif", "aiff", "aifc", "caf", "flac", "m4a", "mp3", "aac", "ogg", "opus", "rx2", "rex",
];

/// 中に音があっても、利用者の音のフォルダではないもの: Finder が 1 つのファイルに見せるフォルダ。
const PACKAGES: [&str; 20] = [
    "app",
    "appex",
    "band",
    "bundle",
    "component",
    "dpdoc",
    "framework",
    "fcpbundle",
    "imovielibrary",
    "kext",
    "logicx",
    "mpkg",
    "musiclibrary",
    "photoslibrary",
    "pkg",
    "plugin",
    "tvlibrary",
    "vst",
    "vst3",
    "xpc",
];

/// 調べ終えた結果。
pub(super) struct Scanned {
    pub(super) encoded: Encoded,
    /// ヘッダーを読んだファイルの数。
    pub(super) read: u64,
}

/// `folders` をすべて調べる。`before` にある、見た目の同じファイルは、開かない。
pub(super) fn scan<F: Files>(
    task: &Task<'_, F>,
    folders: &[PathBuf],
    before: Option<&Opened>,
) -> Result<Scanned, SoundError> {
    let mut found = Vec::new();
    let mut roots = Vec::new();
    let (mut read, mut names) = (0, 0);
    for (number, path) in folders.iter().enumerate() {
        let old = before.and_then(|before| {
            let at = before.roots().iter().position(|root| root.path == *path)?;
            Some((before, at))
        });
        let known = old.into_iter().flat_map(|(before, at)| {
            let entries = before.sounds().iter();
            entries.filter(move |entry| entry.folder == at)
        });
        let known: HashMap<&str, &Entry> =
            known.map(|entry| (entry.path.as_ref(), entry)).collect();
        let first = found.len();
        let mut walk = Walk {
            task,
            number,
            root: path,
            volume: 0,
            strayed: false,
            known: &known,
            tally: Tally::default(),
            found: &mut found,
            read: &mut read,
            names: &mut names,
        };
        let missing = walk.root(path)?;
        let tally = std::mem::take(&mut walk.tally);
        roots.push(match missing {
            None => Root {
                path: path.clone(),
                missing: None,
                code: None,
                tally,
            },
            // 途中まで見えたものは捨てて、前に調べ終えたときのものを残す。
            Some(why) => {
                found.truncate(first);
                found.extend(known.into_values().map(|entry| Entry {
                    folder: number,
                    ..entry.clone()
                }));
                let before = before.and_then(|before| before.folder(path));
                Root {
                    path: path.clone(),
                    missing: Some(why.text),
                    code: why.code,
                    tally: before.map_or_else(Tally::default, |root| root.tally.clone()),
                }
            }
        });
    }
    if task.progress.is_cancelled() {
        return Err(SoundError::Cancelled);
    }
    Ok(Scanned {
        encoded: encode(roots, found)?,
        read,
    })
}

/// ヘッダーを読んだ結果: 開いたファイルの見た目と、音の形か、使えない理由。
type Examined = (Mark, Result<Shape, Problem>);

/// 開いて持っているフォルダ 1 つと、それが入っているはずのところ。
struct Level<'a> {
    source: &'a Source,
    id: (u64, u64),
    /// 入っているフォルダと、その中での名前。根のフォルダにはない。
    within: Option<(&'a Level<'a>, &'a OsStr)>,
}

/// 名前 1 つをどう扱うか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// 数えもしない (音ではない)。
    Ignore,
    Enter,
    Sound,
    OtherAudio,
    Link,
    Hidden,
    Package,
    NotDownloaded,
    OtherVolume,
    Own,
}

/// `volume` にあるフォルダの中の `name` を、どう扱うか。
fn verdict(name: &str, seen: &Seen, volume: u64) -> Verdict {
    let extension = extension(name);
    let is = |list: &[&str]| list.contains(&extension.as_str());
    if name.starts_with('.') || seen.hidden {
        return Verdict::Hidden;
    }
    match seen.kind {
        Kind::Link => Verdict::Link,
        Kind::Folder if is(&PACKAGES) => Verdict::Package,
        Kind::Folder if seen.stamp.file().0 != volume => Verdict::OtherVolume,
        Kind::Folder if seen.not_downloaded => Verdict::NotDownloaded,
        Kind::Folder => Verdict::Enter,
        Kind::File if is(&WAV) && is_own(name) => Verdict::Own,
        Kind::File if is(&WAV) && seen.not_downloaded => Verdict::NotDownloaded,
        Kind::File if is(&WAV) => Verdict::Sound,
        Kind::File if is(&OTHER_AUDIO) => Verdict::OtherAudio,
        Kind::File | Kind::Other => Verdict::Ignore,
    }
}

struct Walk<'a, 'k, F> {
    task: &'a Task<'a, F>,
    /// 根のフォルダの番号と場所。
    number: usize,
    root: &'a Path,
    /// 根のフォルダのあるボリューム。
    volume: u64,
    /// いま調べているフォルダが、調べているあいだに、もとの場所からなくなった。
    strayed: bool,
    known: &'a HashMap<&'k str, &'k Entry>,
    tally: Tally,
    found: &'a mut Vec<Entry>,
    read: &'a mut u64,
    names: &'a mut u64,
}

/// 調べているあいだに、フォルダが別のところへ動いた。
const REPLACED: &str = "it was moved or replaced while it was being scanned";

impl<F: Files> Walk<'_, '_, F> {
    /// 根のフォルダを調べる。返すのは、調べられなかったなら、その理由。
    fn root(&mut self, path: &Path) -> Result<Option<Unread>, SoundError> {
        let (source, id) = match open_root(path) {
            Ok(opened) => opened,
            Err(error) if is_exhausted(&error) => return Err(FileError::io(path)(error).into()),
            Err(error) => return Ok(Some(Unread::of(&error))),
        };
        self.volume = id.0;
        let root = Level {
            source: &source,
            id,
            within: None,
        };
        if let Some(why) = self.folder(&root, "", 0)? {
            return Ok(Some(why));
        }
        // 途中で外されたボリュームでは、残りがすべて「読めない・ない」に見える。なくなったのは、音ではない。
        Ok(match open_root(path) {
            Ok((_, now)) if now == id => None,
            Ok(_) => Some(Unread::of(&std::io::Error::other(REPLACED))),
            Err(error) => Some(Unread::of(&error)),
        })
    }

    /// 開いて持っている `level` が、いまも、根のフォルダの場所から名前をたどって着くところにあるか。
    ///
    /// 開いたフォルダは、よそへ動かされても開いたまま使える。だから、中のものを開く前と、索引に入れる前に、確かめる。
    fn is_in_place(&self, level: &Level<'_>) -> bool {
        let mut level = level;
        while let Some((parent, name)) = level.within {
            let seen = parent.source.look(name);
            let same = matches!(seen, Ok(Some(seen)) if seen.stamp.file() == level.id);
            if !same {
                return false;
            }
            level = parent;
        }
        matches!(open_root(self.root), Ok((_, now)) if now == level.id)
    }

    /// `level` (根のフォルダからの場所は `at`) の中を調べる。返すのは、根のフォルダの中の名前を読めなかったなら、その理由。
    fn folder(
        &mut self,
        level: &Level<'_>,
        at: &str,
        depth: usize,
    ) -> Result<Option<Unread>, SoundError> {
        let (first, before) = (self.found.len(), self.tally.clone());
        self.strayed = false;
        let mut inner = Vec::new();
        let mut problem = self.names(level, at, &mut inner)?;
        if self.strayed || !self.is_in_place(level) {
            // よそで見たものは、1 つも入れない。
            self.found.truncate(first);
            self.tally = before;
            inner.clear();
            problem = Some(std::io::Error::other(REPLACED));
        }
        match problem {
            Some(error) if depth == 0 => {
                exhausted(at, &error)?;
                return Ok(Some(Unread::of(&error)));
            }
            Some(error) => self.unreadable(at, &error)?,
            None => {}
        }
        for name in inner {
            let path = joined(at, &name);
            if depth + 1 >= MAX_DEPTH {
                self.tally.too_deep += 1;
                continue;
            }
            let name = OsStr::new(&name);
            let entered = level.source.enter(name);
            let (source, seen) = match entered.and_then(|it| it.see().map(|seen| (it, seen))) {
                Ok(entered) => entered,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => {
                    self.unreadable(&path, &error)?;
                    continue;
                }
            };
            // 名前を見てから開くまでに、替わっているかもしれない。
            match verdict(&name.to_string_lossy(), &seen, self.volume) {
                Verdict::OtherVolume => self.tally.volumes += 1,
                Verdict::NotDownloaded => self.tally.not_downloaded += 1,
                Verdict::Hidden => self.tally.hidden += 1,
                _ => {
                    let within = Level {
                        source: &source,
                        id: seen.stamp.file(),
                        within: Some((level, name)),
                    };
                    self.folder(&within, &path, depth + 1)?;
                }
            }
        }
        Ok(None)
    }

    /// `level` の中の名前を 1 つずつ調べ、これから入るフォルダを `inner` に足す。返すのは、続きを読めなかったなら、その理由。
    fn names(
        &mut self,
        level: &Level<'_>,
        at: &str,
        inner: &mut Vec<String>,
    ) -> Result<Option<std::io::Error>, SoundError> {
        let names = match level.source.names() {
            Ok(names) => names,
            Err(error) => return Ok(Some(error)),
        };
        for name in names {
            if self.task.progress.is_cancelled() {
                return Err(SoundError::Cancelled);
            }
            let name = match name {
                Ok(name) => name,
                Err(error) => return Ok(Some(error)),
            };
            if *self.names >= MAX_NAMES {
                self.tally.cut_short = true;
                break;
            }
            *self.names += 1;
            inner.extend(self.name(level, at, &name)?);
            if self.strayed {
                break;
            }
        }
        Ok(None)
    }

    /// `at` の中の `name` を調べる。返すのは、これから入るフォルダなら、その名前。
    fn name(
        &mut self,
        level: &Level<'_>,
        at: &str,
        name: &OsString,
    ) -> Result<Option<String>, SoundError> {
        let Some(name) = name.to_str() else {
            self.tally.unnamed += 1;
            return Ok(None);
        };
        // 手元にないものを、`.<名前>.icloud` という印で置いておく、前の版の macOS の形。
        if name.starts_with('.') && extension(name) == "icloud" {
            self.tally.not_downloaded += 1;
            return Ok(None);
        }
        let seen = match level.source.look(OsStr::new(name)) {
            Ok(Some(seen)) => seen,
            Ok(None) => return Ok(None),
            Err(error) => return self.unreadable(&joined(at, name), &error).map(|()| None),
        };
        let tally = &mut self.tally;
        let counted = match verdict(name, &seen, self.volume) {
            Verdict::Ignore => return Ok(None),
            Verdict::Enter => return Ok(Some(name.to_owned())),
            Verdict::Sound => {
                self.sound(level, joined(at, name), name, &Mark::of(&seen.stamp))?;
                return Ok(None);
            }
            Verdict::OtherAudio => &mut tally.other_audio,
            Verdict::Link => &mut tally.links,
            Verdict::Hidden => &mut tally.hidden,
            Verdict::Package => &mut tally.packages,
            Verdict::NotDownloaded => &mut tally.not_downloaded,
            Verdict::OtherVolume => &mut tally.volumes,
            Verdict::Own => &mut tally.own,
        };
        *counted += 1;
        Ok(None)
    }

    /// 音 `path` を足す。
    fn sound(
        &mut self,
        level: &Level<'_>,
        path: String,
        name: &str,
        mark: &Mark,
    ) -> Result<(), SoundError> {
        // 索引に入る数だけ持つ。ほかのフォルダのぶんは、もう数えてある。
        if self.found.len() >= MAX_SOUNDS {
            self.tally.omitted += 1;
            return Ok(());
        }
        let known = self.known.get(path.as_str());
        // 読めなかったものは、見た目が同じでも、読めるようになったかもしれない。
        let known = known.filter(|it| it.mark == *mark && it.sound != Err(Problem::Unreadable));
        let entry = if let Some(known) = known {
            self.task.progress.find(0);
            Entry {
                folder: self.number,
                ..(*known).clone()
            }
        } else {
            let Some((mark, sound)) = self.header(level, name, &path, *mark)? else {
                return Ok(());
            };
            Entry {
                folder: self.number,
                path: path.into_boxed_str(),
                mark,
                sound,
            }
        };
        self.tally.files += 1;
        if let Err(problem) = entry.sound {
            self.tally.unusable += 1;
            self.tally.gave_up += u64::from(problem == Problem::GaveUp);
        }
        self.found.push(entry);
        Ok(())
    }

    /// 音 `name` のヘッダーを読む。書くのは、開いたファイルの見た目 (`looked` は、開く前に見たもの)。なくなっていれば `None`。
    fn header(
        &mut self,
        level: &Level<'_>,
        name: &str,
        path: &str,
        looked: Mark,
    ) -> Result<Option<Examined>, SoundError> {
        if !self.is_in_place(level) {
            self.strayed = true;
            return Ok(None);
        }
        let opened = level
            .source
            .read(OsStr::new(name), &self.task.files, MAX_HEADER_BYTES);
        let (mut header, stamp) = match opened {
            Ok(Reading::File(header, stamp)) => (header, stamp),
            Ok(Reading::Gone) => return Ok(None),
            Ok(Reading::NotDownloaded) => {
                self.tally.not_downloaded += 1;
                return Ok(None);
            }
            Err(error) => {
                exhausted(path, &error)?;
                self.task.progress.find(0);
                return Ok(Some((looked, Err(Problem::Unreadable))));
            }
        };
        let examined = examine(&mut header, Path::new(path), stamp.bytes());
        *self.read += 1;
        self.task.progress.find(MAX_HEADER_BYTES - header.left());
        let sound = match examined {
            Ok(facts) => Ok(facts.into()),
            Err(_) if header.is_exhausted() => Err(Problem::GaveUp),
            Err(FileError::Io { source, .. }) => {
                exhausted(path, &source)?;
                Err(Problem::Unreadable)
            }
            Err(FileError::Asset(AssetError::Unsupported { .. })) => Err(Problem::Unsupported),
            Err(FileError::Asset(AssetError::OutOfRange { .. } | AssetError::TooLarge { .. })) => {
                Err(Problem::OutOfRange)
            }
            Err(_) => Err(Problem::Broken),
        };
        Ok(Some((Mark::of(&stamp), sound)))
    }

    /// `at` を読めなかった。数えて、続ける。
    fn unreadable(&mut self, at: &str, error: &std::io::Error) -> Result<(), SoundError> {
        exhausted(at, error)?;
        self.tally.unreadable += 1;
        if self.tally.unreadable_first.len() < SHOWN_UNREADABLE {
            let shown = if at.is_empty() { "." } else { at };
            self.tally.unreadable_first.push(shown.to_owned());
        }
        Ok(())
    }
}

/// 開けるファイルの数・メモリが尽きたのなら、調べるのをやめる: 相手が読めないのではない。
fn exhausted(at: &str, error: &std::io::Error) -> Result<(), SoundError> {
    if is_exhausted(error) {
        let error = std::io::Error::from_raw_os_error(error.raw_os_error().unwrap_or(0));
        return Err(FileError::io(Path::new(at))(error).into());
    }
    Ok(())
}

/// 根のフォルダと、それがどのフォルダか。
fn open_root(path: &Path) -> std::io::Result<(Source, (u64, u64))> {
    let source = Source::open(path)?;
    let seen = source.see()?;
    if seen.not_downloaded {
        return Err(std::io::Error::other("it is not downloaded to this Mac"));
    }
    Ok((source, seen.stamp.file()))
}

fn joined(at: &str, name: &str) -> String {
    if at.is_empty() {
        name.to_owned()
    } else {
        format!("{at}/{name}")
    }
}

/// 小文字にした拡張子。なければ空。
fn extension(name: &str) -> String {
    let (_, extension) = name.rsplit_once('.').unwrap_or_default();
    extension.to_ascii_lowercase()
}

/// aoto が中身から名前を付けた音 (`<SHA-256>.wav`) か。
fn is_own(name: &str) -> bool {
    let stem = name.strip_suffix(".wav").unwrap_or_default();
    stem.len() == 64
        && stem
            .bytes()
            .all(|it| matches!(it, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::Stamp;

    /// ほかのボリュームも、手元にないものも、テストの一時フォルダには作れないので、見たものから決めるところを確かめる。
    #[test]
    fn what_is_done_with_a_name_follows_from_what_was_seen() {
        let folder = std::fs::metadata(env!("CARGO_MANIFEST_DIR")).expect("a folder");
        let stamp = Stamp::of(&folder);
        let here = stamp.file().0;
        let seen = |kind, hidden, not_downloaded| Seen {
            kind,
            stamp,
            hidden,
            not_downloaded,
        };
        let plain = |kind| seen(kind, false, false);
        let of = |name: &str, seen: &Seen| verdict(name, seen, here);
        assert_eq!(of("Kicks", &plain(Kind::Folder)), Verdict::Enter);
        assert_eq!(
            verdict("Disk", &plain(Kind::Folder), here + 1),
            Verdict::OtherVolume
        );
        let away = |kind| seen(kind, false, true);
        assert_eq!(of("Kicks", &away(Kind::Folder)), Verdict::NotDownloaded);
        assert_eq!(of("a.wav", &away(Kind::File)), Verdict::NotDownloaded);
        assert_eq!(of("a.mp3", &away(Kind::File)), Verdict::OtherAudio);
        for name in ["a.wav", "a.WAV", "a.wave", "a.Wave"] {
            assert_eq!(of(name, &plain(Kind::File)), Verdict::Sound, "{name}");
        }
        assert_eq!(of("a.txt", &plain(Kind::File)), Verdict::Ignore);
        assert_eq!(of("a.wav", &plain(Kind::Other)), Verdict::Ignore);
        assert_eq!(of("a.wav", &plain(Kind::Link)), Verdict::Link);
        assert_eq!(of("a.wav", &seen(Kind::File, true, false)), Verdict::Hidden);
        assert_eq!(of("Song.logicx", &plain(Kind::Folder)), Verdict::Package);
        let own = format!("{}.wav", "0a".repeat(32));
        assert_eq!(of(&own, &plain(Kind::File)), Verdict::Own);
    }
}
