//! 音のフォルダを調べる。フォルダを深さの順にたどり、名前は 1 つずつ読む: 持つのは、見つけた音と、これから入るフォルダの名前だけ。

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::index::{encode, Entry, Mark, Opened, Problem, Root, Shape};
use super::source::{Kind, Source};
use super::{SoundError, Tally, MAX_DEPTH, MAX_HEADER_BYTES, MAX_NAMES, MAX_SOUNDS};
use crate::assets::{examine, Task};
use crate::dir::is_exhausted;
use crate::{AssetError, FileError, Files};

/// 読めなかった場所を、いくつまで名前で言うか。
const SHOWN_UNREADABLE: usize = 5;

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
    pub(super) bytes: Vec<u8>,
    pub(super) digest: String,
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
            volume: 0,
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
                    missing: Some(why),
                    tally: before.map_or_else(Tally::default, |root| root.tally.clone()),
                }
            }
        });
    }
    if task.progress.is_cancelled() {
        return Err(SoundError::Cancelled);
    }
    let encoded = encode(roots, found)?;
    Ok(Scanned {
        bytes: encoded.bytes,
        digest: encoded.digest,
        read,
    })
}

/// ヘッダーを読んだ結果: 開いたファイルの見た目と、音の形か、使えない理由。
type Examined = (Mark, Result<Shape, Problem>);

struct Walk<'a, 'k, F> {
    task: &'a Task<'a, F>,
    /// 根のフォルダの番号。
    number: usize,
    /// 根のフォルダのあるボリューム。
    volume: u64,
    known: &'a HashMap<&'k str, &'k Entry>,
    tally: Tally,
    found: &'a mut Vec<Entry>,
    read: &'a mut u64,
    names: &'a mut u64,
}

impl<F: Files> Walk<'_, '_, F> {
    /// 根のフォルダを調べる。返すのは、調べられなかったなら、その理由。
    fn root(&mut self, path: &Path) -> Result<Option<String>, SoundError> {
        let opened = match open_root(path) {
            Ok(opened) => opened,
            Err(error) if is_exhausted(&error) => return Err(FileError::io(path)(error).into()),
            Err(error) => return Ok(Some(error.to_string())),
        };
        let (source, file) = opened;
        self.volume = file.0;
        self.folder(&source, "", 0)?;
        // 途中で外されたボリュームでは、残りがすべて「読めない・ない」に見える。なくなったのは、音ではない。
        Ok(match open_root(path) {
            Ok((_, now)) if now == file => None,
            Ok(_) => Some("it was replaced while it was being scanned".to_owned()),
            Err(error) => Some(error.to_string()),
        })
    }

    /// `source` (根のフォルダからの場所は `at`) の中を調べる。
    fn folder(&mut self, source: &Source, at: &str, depth: usize) -> Result<(), SoundError> {
        let names = match source.names() {
            Ok(names) => names,
            Err(error) => return self.unreadable(at, error),
        };
        let mut inner = Vec::new();
        for name in names {
            if self.task.progress.is_cancelled() {
                return Err(SoundError::Cancelled);
            }
            let name = match name {
                Ok(name) => name,
                // 続きは読めない。
                Err(error) => {
                    self.unreadable(at, error)?;
                    break;
                }
            };
            if *self.names >= MAX_NAMES {
                self.tally.cut_short = true;
                break;
            }
            *self.names += 1;
            if let Some(folder) = self.name(source, at, &name)? {
                inner.push(folder);
            }
        }
        for name in inner {
            let path = joined(at, &name);
            if depth + 1 >= MAX_DEPTH {
                self.tally.too_deep += 1;
                continue;
            }
            match source.enter(OsStr::new(&name)) {
                Ok(folder) => self.folder(&folder, &path, depth + 1)?,
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => self.unreadable(&path, error)?,
            }
        }
        Ok(())
    }

    /// `at` の中の `name` を調べる。返すのは、これから入るフォルダなら、その名前。
    fn name(
        &mut self,
        source: &Source,
        at: &str,
        name: &OsString,
    ) -> Result<Option<String>, SoundError> {
        let Some(name) = name.to_str() else {
            self.tally.unnamed += 1;
            return Ok(None);
        };
        let extension = extension(name);
        // 手元にないものを、`.<名前>.icloud` という印で置いておく、前の版の macOS の形。
        if name.starts_with('.') && extension == "icloud" {
            self.tally.not_downloaded += 1;
            return Ok(None);
        }
        let seen = match source.look(OsStr::new(name)) {
            Ok(Some(seen)) => seen,
            Ok(None) => return Ok(None),
            Err(error) => return self.unreadable(&joined(at, name), error).map(|()| None),
        };
        let sound = WAV.contains(&extension.as_str());
        if name.starts_with('.') || seen.hidden {
            self.tally.hidden += 1;
        } else if seen.kind == Kind::Link {
            self.tally.links += 1;
        } else if seen.kind == Kind::Folder {
            if PACKAGES.contains(&extension.as_str()) {
                self.tally.packages += 1;
            } else if seen.volume() != self.volume {
                self.tally.volumes += 1;
            } else if seen.not_downloaded {
                self.tally.not_downloaded += 1;
            } else {
                return Ok(Some(name.to_owned()));
            }
        } else if seen.kind == Kind::File && sound {
            if is_own(name) {
                self.tally.own += 1;
            } else if seen.not_downloaded {
                self.tally.not_downloaded += 1;
            } else {
                self.sound(source, joined(at, name), name, &Mark::of(&seen.stamp))?;
            }
        } else if seen.kind == Kind::File && OTHER_AUDIO.contains(&extension.as_str()) {
            self.tally.other_audio += 1;
        }
        Ok(None)
    }

    /// 音 `path` を足す。
    fn sound(
        &mut self,
        source: &Source,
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
            let Some((mark, sound)) = self.header(source, name, &path, *mark)? else {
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
        source: &Source,
        name: &str,
        path: &str,
        looked: Mark,
    ) -> Result<Option<Examined>, SoundError> {
        let opened = source.read(OsStr::new(name), &self.task.files, MAX_HEADER_BYTES);
        let (mut header, stamp) = match opened {
            Ok(Some(opened)) => opened,
            Ok(None) => return Ok(None),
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
    fn unreadable(&mut self, at: &str, error: std::io::Error) -> Result<(), SoundError> {
        exhausted(at, &error)?;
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
    let seen = Source::look_at(path)?;
    if seen.kind != Kind::Folder {
        return Err(std::io::Error::other("it is no longer a folder"));
    }
    if seen.not_downloaded {
        return Err(std::io::Error::other("it is not downloaded to this Mac"));
    }
    Ok((Source::open(path)?, seen.stamp.file()))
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
