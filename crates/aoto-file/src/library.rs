//! 利用者のライブラリ: プロジェクトの外にあって、どのプロジェクトからも使うもの。いまはプリセット ([`crate::presets`])。
//!
//! ```text
//! <ライブラリ>/presets/<名前>.aotopreset   1 つに 1 ファイル。名前は、ファイルの名前だけが言う
//! <ライブラリ>/sounds/<SHA-256>.wav        プリセットが使う音。中身から決まる名前で、同じ音は 1 つ
//! <ライブラリ>/.presets.lock               書く・名前を変える・消すあいだの排他 (名前どうしのぶつかりを見るので、フォルダに 1 つ)
//! ```
//!
//! # 決まり
//!
//! - **断りなしに置き換えない。** 同じ名前があれば断る。大文字と小文字だけ、文字の合成のしかただけが違う名前も、macOS では同じ
//!   ファイルになりうるので、同じ名前と数える。
//! - **読めないものには触らない。** 新しい aoto のもの・壊れたものは、そういうものとして並べ、置き換えも、消しも、名前の変更もしない。
//! - **音のないプリセットを作らない。** 音を先に置き、届いてからプリセットを書く。途中で止まって残るのは、完全な音のファイルだけ。
//! - プリセットを消しても、音は残す。使うプリセットがなくなったことは、答えで言う ([`Deleted::unused_sound`])。
//! - 書くのは、プロジェクトの保存と同じ手順 ([`crate::save`])。フォルダは、初めて書くときに作る。

use std::ffi::{OsStr, OsString};
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};

use aoto_core::{asset_file_name, AssetSource};

use crate::assets::{prepare_copy, Ready, Task};
use crate::dir::{is_exhausted, Dir, Found, Look};
use crate::identity::{Identify as _, Stamp};
use crate::presets::{self, Preset, PresetError, FACTORY, FACTORY_PRESETS, MAX_PRESET_BYTES};
use crate::save::{lock, replace, resolve, Belief, Place, Target, WriteLock};
use crate::unique::Unique;
use crate::{
    moves, removal, AssetCheck, AssetFolder, Depth, FileError, Files, Held, Identity, Progress,
};

/// プリセットのファイルの拡張子。
pub(crate) const EXTENSION: &str = "aotopreset";

const PRESETS: &str = "presets";
const SOUNDS: &str = "sounds";

/// 名前の長さの上限 (バイト)。書きかけの名前 (前に `.`、うしろに拡張子とプロセスの番号) まで、ファイル名の上限 255 に収まる。
pub const MAX_NAME_BYTES: usize = 150;

/// 1 度に並べるプリセットの数の上限。超えたぶんは、数だけを言う。
pub const MAX_LISTED: usize = 2_000;

/// ライブラリへの頼みが通らなかった理由。[`LibraryError::NotFlushed`] のほかは、何も変えていない。
#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("{name:?} cannot be the name of a preset: {problem}")]
    BadName { name: String, problem: &'static str },
    #[error("{name:?} is a preset that comes with aoto: it can be loaded, but not replaced, renamed or deleted")]
    Factory { name: String },
    #[error("there is no preset named {name:?} (`aoto preset-list` lists them; upper and lower case matter)")]
    NoSuchPreset { name: String },
    #[error("there is already a preset named {found:?}. Nothing was changed. Choose another name{}", if *replaceable { ", or replace it on purpose with --overwrite" } else { "" })]
    Taken { found: String, replaceable: bool },
    /// 読めないので、使えない・置き換えない・消さない。
    #[error("the preset {name:?} cannot be used: {source}. It was left alone")]
    Unusable { name: String, source: PresetError },
    #[error("{} already has the name {to:?}", path.display())]
    SameName { path: PathBuf, to: String },
    /// **済んでいる**が、電源が切れると戻るかもしれない。
    #[error("{what} WAS done, but the folder could not be flushed to disk ({source}): it may not survive a power loss. Do not run it again")]
    NotFlushed {
        what: String,
        source: std::io::Error,
    },
    #[error("the library folder is chosen by AOTO_LIBRARY, so it cannot be set here. Nothing was changed")]
    Forced,
    #[error("{}: a library folder must be an absolute path to a folder", path.display())]
    NotAFolder { path: PathBuf },
    #[error("{}: the setting of the library folder cannot be read ({problem}). Nothing was changed. Fix or remove that file, or set AOTO_LIBRARY", path.display())]
    Setting { path: PathBuf, problem: String },
    #[error("it was cancelled")]
    Cancelled,
    #[error(transparent)]
    File(#[from] FileError),
}

impl LibraryError {
    /// 頼みは済んだが、書き出しを確かめられなかったのか。
    #[must_use]
    pub fn is_done(&self) -> bool {
        match self {
            Self::NotFlushed { .. } => true,
            Self::File(error) => error.written().is_some(),
            _ => false,
        }
    }
}

/// 利用者が付けるプリセットの名前。ファイルの名前にそのまま使える。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetName(String);

impl PresetName {
    /// # Errors
    ///
    /// ファイルの名前に使えないとき ([`LibraryError::BadName`])、aoto に入っているものの名前のとき ([`LibraryError::Factory`])。
    pub fn new(name: &str) -> Result<Self, LibraryError> {
        if is_factory(name) {
            return Err(LibraryError::Factory {
                name: name.to_owned(),
            });
        }
        match why_not_a_name(name) {
            None => Ok(Self(name.to_owned())),
            Some(problem) => Err(LibraryError::BadName {
                name: name.to_owned(),
                problem,
            }),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn file(&self) -> OsString {
        OsString::from(format!("{}.{EXTENSION}", self.0))
    }

    fn missing(&self) -> LibraryError {
        LibraryError::NoSuchPreset {
            name: self.0.clone(),
        }
    }
}

fn is_factory(name: &str) -> bool {
    name.starts_with(FACTORY)
}

fn why_not_a_name(name: &str) -> Option<&'static str> {
    // 行を分ける文字・向きを変える文字は、一覧で別の名前に見せられる。
    let unseen = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    Some(if name.is_empty() {
        "it is empty"
    } else if name.len() > MAX_NAME_BYTES {
        "it is longer than 150 bytes"
    } else if name.contains(['/', '\\', ':']) {
        "it has a /, \\ or :"
    } else if name.contains(unseen) {
        "it has a control or invisible character"
    } else if name.starts_with('.') {
        "it starts with a dot"
    } else if name.trim() != name {
        "it starts or ends with a space"
    } else {
        return None;
    })
}

/// 大文字と小文字だけが違う名前を、同じと数えるための形。
fn folded(name: &str) -> String {
    name.to_lowercase()
}

/// 並べたプリセット 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    /// 中身。使えなければ、その理由。
    pub preset: Result<Preset, PresetError>,
    /// 要る音がライブラリにない。
    pub sound_missing: bool,
}

/// [`Library::list`] の答え。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Listing {
    /// aoto に入っているものが先。そのあとは、名前の順。
    pub entries: Vec<Entry>,
    /// [`MAX_LISTED`] を超えたので、並べなかった数。
    pub omitted: usize,
}

/// 消したプリセットのあとに残ったもの。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Deleted {
    /// 使うプリセットが、読めるものの中にはもうない音 (`sounds/` の中の名前と大きさ)。残してある。
    pub unused_sound: Option<(String, u64)>,
}

/// ライブラリ 1 つ。まだフォルダがないこともある。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Library {
    root: PathBuf,
}

/// 使えるプリセットのファイル。中身と、読んだときの見た目と、指紋。
struct Stored {
    preset: Preset,
    stamp: Stamp,
    content: Identity,
}

impl Library {
    #[must_use]
    pub fn at(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// 開く。なければ `None`。
    fn root(&self) -> Result<Option<Dir>, FileError> {
        match Dir::open(&self.root) {
            Ok(dir) => Ok(Some(dir)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(FileError::io(&self.root)(error)),
        }
    }

    /// 開く。なければ作る (作るのは、いちばん下のフォルダだけ)。
    fn root_or_make(&self, files: &(impl Files + ?Sized)) -> Result<Dir, FileError> {
        if let Some(dir) = self.root()? {
            return Ok(dir);
        }
        AssetFolder::at(&self.root)?.open_or_make(files)
    }

    fn presets(&self) -> Result<Option<Dir>, FileError> {
        match self.root()? {
            Some(root) => AssetFolder::within(root, PRESETS).open(),
            None => Ok(None),
        }
    }

    /// 音の置き場。フォルダがなければ `None`。
    ///
    /// # Errors
    ///
    /// ライブラリのフォルダを開けないとき。
    pub fn sounds(&self) -> Result<Option<AssetFolder>, FileError> {
        Ok(self.root()?.map(|root| AssetFolder::within(root, SOUNDS)))
    }

    /// 並べる。何も変えない。
    ///
    /// # Errors
    ///
    /// フォルダを読めないとき、開けるファイルの数が尽きたとき、やめると言われたとき。1 つのファイルが読めないことでは、失敗しない。
    pub fn list(&self, progress: &Progress) -> Result<Listing, LibraryError> {
        let mut entries: Vec<Entry> = FACTORY_PRESETS
            .iter()
            .map(|(name, text)| Entry {
                name: (*name).to_owned(),
                preset: presets::decode(text),
                sound_missing: false,
            })
            .collect();
        let Some(dir) = self.presets()? else {
            return Ok(Listing {
                entries,
                omitted: 0,
            });
        };
        let sounds = self.sounds()?;
        let mut names = stems(&dir)?;
        names.sort_by_cached_key(|name| (folded(&name.to_string_lossy()), name.clone()));
        let omitted = names.len().saturating_sub(MAX_LISTED);
        names.truncate(MAX_LISTED);
        progress.expect(names.len() as u64);
        for stem in names {
            let part = progress.part(1);
            part.check().map_err(|_| LibraryError::Cancelled)?;
            let Some(read) = read_stem(&dir, &stem)? else {
                // 並べているあいだに消えた。
                continue;
            };
            let name = stem.to_string_lossy().into_owned();
            let badly_named = stem
                .to_str()
                .is_none_or(|stem| why_not_a_name(stem).is_some());
            let preset = if badly_named {
                Err(PresetError::Broken(
                    "its file name cannot be the name of a preset".to_owned(),
                ))
            } else {
                read.map(|stored| stored.preset)
            };
            let sound = preset.as_ref().ok().and_then(Preset::sound);
            let sound_missing = sound.is_some_and(|sound| !has(sounds.as_ref(), sound));
            entries.push(Entry {
                name,
                preset,
                sound_missing,
            });
        }
        Ok(Listing { entries, omitted })
    }

    /// `name` のプリセットを読む (aoto に入っているものも)。
    ///
    /// # Errors
    ///
    /// ない・読めない・使えないとき。
    pub fn read(&self, name: &str) -> Result<Preset, LibraryError> {
        if is_factory(name) {
            let found = FACTORY_PRESETS.iter().find(|(own, _)| *own == name);
            let (_, text) = found.ok_or_else(|| LibraryError::NoSuchPreset {
                name: name.to_owned(),
            })?;
            return presets::decode(text).map_err(|source| LibraryError::Unusable {
                name: name.to_owned(),
                source,
            });
        }
        let name = PresetName::new(name)?;
        let dir = self.presets()?.ok_or_else(|| name.missing())?;
        Ok(usable(&dir, &name)?.preset)
    }

    /// `preset` を `name` として書く。音があれば、`from` (プロジェクトのアセットのフォルダ) から先に写す。
    /// `overwrite` なら、同じ名前の、読めるプリセットを置き換える。
    ///
    /// # Errors
    ///
    /// 名前がぶつかるとき、音がないとき、書けないとき。[`LibraryError::is_done`] のほかは、プリセットは増えも変わりもしていない。
    pub fn save<F: Files>(
        &self,
        task: Task<'_, F>,
        name: &PresetName,
        preset: &Preset,
        overwrite: bool,
        from: Option<&AssetFolder>,
    ) -> Result<(), LibraryError> {
        // 断ると分かっているなら、フォルダも作らず、音も写さない。
        if let Some(dir) = self.presets()? {
            may_write(&dir, name, overwrite)?;
        }
        let writing = Writing::begin(self, &task)?;
        let there = may_write(&writing.presets, name, overwrite)?;
        if let Some(sound) = preset.sound() {
            let from = from.ok_or(FileError::Asset(crate::AssetError::NoFolder))?;
            let sounds = AssetFolder::within(again(writing.place.dir())?, SOUNDS);
            let copying = Task {
                files: &task.files,
                wait: task.wait,
                progress: task.progress,
            };
            let (_, ready) = prepare_copy(copying, from, &sounds, Held::default(), sound)?;
            ready.commit(&sounds)?;
        }
        if task.progress.is_cancelled() {
            return Err(LibraryError::Cancelled);
        }
        let belief = there.map_or(Belief::Absent, Belief::Holds);
        let target = Target { belief, seen: None };
        let place = Place::inside(writing.presets, &name.file());
        let text = presets::encode(preset);
        replace(&task.files, &writing.lock, &place, text.as_bytes(), target)?;
        Ok(())
    }

    /// 名前を変える。
    ///
    /// # Errors
    ///
    /// ない・読めない・新しい名前がぶつかるとき。
    pub fn retitle<F: Files>(
        &self,
        task: Task<'_, F>,
        from: &PresetName,
        to: &PresetName,
    ) -> Result<(), LibraryError> {
        self.presets()?.ok_or_else(|| from.missing())?;
        let writing = Writing::begin(self, &task)?;
        let dir = &writing.presets;
        let Stored { stamp, .. } = usable(dir, from)?;
        if from == to {
            return Err(LibraryError::SameName {
                path: dir.shown(&from.file()),
                to: to.0.clone(),
            });
        }
        // 自分の書き方だけを変えるのは、ぶつかりではない。
        if let Some(found) = clash(dir, to, Some((from, &stamp)))? {
            return Err(LibraryError::Taken {
                found,
                replaceable: false,
            });
        }
        let shown = dir.shown(&from.file());
        moves::retitle(&task.files, dir, &from.file(), &stamp, &to.file())
            .map_err(FileError::io(&shown))?;
        flushed(&task.files, dir, || {
            format!("renaming the preset {:?} to {:?}", from.0, to.0)
        })
    }

    /// 消す。音は残す。
    ///
    /// # Errors
    ///
    /// ない・読めないとき。
    pub fn delete<F: Files>(
        &self,
        task: Task<'_, F>,
        name: &PresetName,
    ) -> Result<Deleted, LibraryError> {
        self.presets()?.ok_or_else(|| name.missing())?;
        let writing = Writing::begin(self, &task)?;
        let dir = &writing.presets;
        let Stored { preset, stamp, .. } = usable(dir, name)?;
        let file = name.file();
        let removed = removal::preset(&task.files, dir, &file, &stamp);
        // 失敗と言われても、消えていれば済んでいる。
        if !matches!(dir.look(&file), Ok(Look::Missing)) {
            removed.map_err(FileError::io(&dir.shown(&file)))?;
        }
        flushed(&task.files, dir, || {
            format!("deleting the preset {:?}", name.0)
        })?;
        let Some(sound) = preset.sound() else {
            return Ok(Deleted::default());
        };
        // もう消えているので、ここからの失敗は、音のことを言えないだけ。
        let used = stems(dir).is_ok_and(|names| {
            names.iter().any(|stem| {
                let other = read_stem(dir, stem).ok().flatten().and_then(Result::ok);
                other.is_some_and(|other| {
                    other.preset.sound().map(|other| other.content) == Some(sound.content)
                })
            })
        });
        let left = has(self.sounds().ok().flatten().as_ref(), sound);
        let file = (asset_file_name(&sound.content), sound.content.bytes());
        Ok(Deleted {
            unused_sound: (left && !used).then_some(file),
        })
    }

    /// プリセットの音 `sound` を、プロジェクトのアセットのフォルダ `to` に写す準備をする。
    ///
    /// # Errors
    ///
    /// [`prepare_copy`] と同じ。
    pub fn lend<F: Files>(
        &self,
        task: Task<'_, F>,
        sound: &AssetSource,
        to: &AssetFolder,
    ) -> Result<(AssetSource, Ready<F>), LibraryError> {
        let from = match self.sounds()? {
            Some(sounds) => sounds,
            None => AssetFolder::at(&self.root)?,
        };
        Ok(prepare_copy(task, &from, to, Held::default(), sound)?)
    }
}

/// 書く権利: 排他と、開いてある `presets/`。
struct Writing {
    /// 排他を掛ける場所。フォルダは、ライブラリそのもの。
    place: Place,
    presets: Dir,
    lock: WriteLock,
}

impl Writing {
    fn begin<F: Files>(library: &Library, task: &Task<'_, F>) -> Result<Self, LibraryError> {
        let root = library.root_or_make(&task.files)?;
        let place = Place::inside(root, OsStr::new(PRESETS));
        let lock = task.patiently(|wait| lock(&place, wait))?;
        if task.progress.is_cancelled() {
            return Err(LibraryError::Cancelled);
        }
        let presets = AssetFolder::within(again(place.dir())?, PRESETS);
        let presets = presets.open_or_make(&task.files)?;
        Ok(Self {
            place,
            presets,
            lock,
        })
    }
}

/// 同じフォルダを、もう 1 つ開く (パスはたどり直さない)。
fn again(dir: &Dir) -> Result<Dir, FileError> {
    dir.enter(Path::new(".")).map_err(FileError::io(dir.path()))
}

/// フォルダの変更を届かせる。できなければ、`what` は済んでいるが、確かめられなかった。
fn flushed(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    what: impl FnOnce() -> String,
) -> Result<(), LibraryError> {
    files
        .sync_dir(dir)
        .map_err(|source| LibraryError::NotFlushed {
            what: what(),
            source,
        })
}

fn has(sounds: Option<&AssetFolder>, sound: &AssetSource) -> bool {
    let checked = sounds.map(|sounds| sounds.check([&sound.content], Depth::Quick));
    checked.is_some_and(|checked| checked == [AssetCheck::Ok])
}

/// `dir` にあるプリセットの、拡張子を除いた名前。隠しファイル (排他、書きかけ) は除く。
fn stems(dir: &Dir) -> Result<Vec<OsString>, FileError> {
    let names = dir.names().map_err(FileError::io(dir.path()))?;
    let stems = names.into_iter().filter_map(|name| {
        let path = Path::new(&name);
        let ours = path.extension() == Some(OsStr::new(EXTENSION));
        let hidden = name.as_encoded_bytes().starts_with(b".");
        path.file_stem()
            .filter(|_| ours && !hidden)
            .map(OsStr::to_owned)
    });
    Ok(stems.collect())
}

/// `stem` のファイルを読む。なければ `None`。中身が使えないことは、失敗ではない (内側の `Err`)。
fn read_stem(dir: &Dir, stem: &OsStr) -> Result<Option<Result<Stored, PresetError>>, FileError> {
    let mut name = stem.to_owned();
    name.push(".");
    name.push(EXTENSION);
    let broken = |problem: String| Ok(Some(Err(PresetError::Broken(problem))));
    let (file, found) = match dir.find(&name, None) {
        Err(error) if is_exhausted(&error) => return Err(FileError::io(&dir.shown(&name))(error)),
        Err(error) => return broken(error.to_string()),
        Ok(Found::Missing) => return Ok(None),
        Ok(Found::Other(what)) => return broken(format!("it is {what}")),
        Ok(Found::File(file, found)) => (file, found),
    };
    if found.len() > MAX_PRESET_BYTES {
        return broken(format!("it is larger than {MAX_PRESET_BYTES} bytes"));
    }
    let mut bytes = Vec::new();
    // 確かめたあとで伸びても、上限で止まる (切れた JSON として断る)。
    if let Err(error) = file.take(MAX_PRESET_BYTES).read_to_end(&mut bytes) {
        return broken(error.to_string());
    }
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => text,
        Err(error) => return broken(error.to_string()),
    };
    Ok(Some(presets::decode(text).map(|preset| Stored {
        preset,
        stamp: Stamp::of(&found),
        content: Identity::of(&bytes),
    })))
}

/// `name` の、使えるプリセット。名前は、書き方までそのままのもの (大文字と小文字を区別しないボリュームでも)。
fn usable(dir: &Dir, name: &PresetName) -> Result<Stored, LibraryError> {
    if !stems(dir)?.iter().any(|stem| stem == name.as_str()) {
        return Err(name.missing());
    }
    let read = read_stem(dir, OsStr::new(name.as_str()))?.ok_or_else(|| name.missing())?;
    read.map_err(|source| LibraryError::Unusable {
        name: name.0.clone(),
        source,
    })
}

/// `name` とぶつかる、もうある名前。`renaming` は、これから `name` に変えるもの (自分とはぶつからない)。
fn clash(
    dir: &Dir,
    name: &PresetName,
    renaming: Option<(&PresetName, &Stamp)>,
) -> Result<Option<String>, LibraryError> {
    let own = |stem: &OsString| renaming.is_some_and(|(from, _)| stem == from.as_str());
    let stems = stems(dir)?;
    let same = |stem: &&OsString| folded(&stem.to_string_lossy()) == folded(name.as_str());
    if let Some(found) = stems.iter().filter(|stem| !own(stem)).find(same) {
        return Ok(Some(found.to_string_lossy().into_owned()));
    }
    // 一覧では違う名前でも、ファイルシステムが同じと見る (文字の合成のしかた、など)。
    let file = name.file();
    Ok(
        match dir.look(&file).map_err(FileError::io(&dir.shown(&file)))? {
            Look::Missing => None,
            Look::File(now) if renaming.is_some_and(|(_, own)| own.file() == now.file()) => None,
            _ => Some(name.0.clone()),
        },
    )
}

/// `name` に書いてよいか。置き換えるなら、いまそこにある中身の指紋。
fn may_write(
    dir: &Dir,
    name: &PresetName,
    overwrite: bool,
) -> Result<Option<Identity>, LibraryError> {
    let Some(found) = clash(dir, name, None)? else {
        return Ok(None);
    };
    let exact = found == name.0;
    if !(overwrite && exact) {
        return Err(LibraryError::Taken {
            found,
            replaceable: exact,
        });
    }
    Ok(Some(usable(dir, name)?.content))
}

/// 利用者のライブラリがどこにあるか。環境変数、設定ファイル、既定の順に決まる。
///
/// アプリと CLI のファイルモードが、同じ設定を読む。読むのは [`LibraryHome::library`] を呼んだとき (仕事の準備の中)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryHome {
    folder: PathBuf,
    /// フォルダを書いておく設定ファイル。環境変数で決めてあれば `None`。
    setting: Option<PathBuf>,
}

/// 設定ファイルの `format` に書く印。
const SETTING_FORMAT: &str = "aoto-library";

impl LibraryHome {
    /// いつも `folder` (環境変数で選んだとき、テスト)。
    #[must_use]
    pub fn at(folder: PathBuf) -> Self {
        Self {
            folder,
            setting: None,
        }
    }

    /// 設定ファイル `setting` に書いてあるフォルダ。なければ `default`。
    #[must_use]
    pub fn chosen_in(setting: PathBuf, default: PathBuf) -> Self {
        Self {
            folder: default,
            setting: Some(setting),
        }
    }

    /// 環境変数 `AOTO_LIBRARY` (`forced`) と `HOME` (`home`) の値から決める。既定は `~/Music/aoto`。
    ///
    /// # Errors
    ///
    /// 決められないとき、その理由。
    pub fn from_env(forced: Option<OsString>, home: Option<OsString>) -> Result<Self, String> {
        let absolute = |name: &str, value: OsString| {
            let path = PathBuf::from(value);
            let shown = format!(
                "{name} is {}, which is not an absolute path",
                path.display()
            );
            path.is_absolute().then_some(path).ok_or(shown)
        };
        match (forced, home) {
            (Some(forced), _) => Ok(Self::at(absolute("AOTO_LIBRARY", forced)?)),
            (None, Some(home)) => {
                let home = absolute("HOME", home)?;
                Ok(Self::chosen_in(
                    home.join("Library/Application Support/dev.aoto.app/library.json"),
                    home.join("Music/aoto"),
                ))
            }
            (None, None) => Err(
                "HOME is not set, so there is no place for the library (set AOTO_LIBRARY to choose one)"
                    .to_owned(),
            ),
        }
    }

    /// いま選んであるライブラリ。
    ///
    /// # Errors
    ///
    /// 設定ファイルが読めないとき: 既定のフォルダを使うと、別のライブラリに書いてしまうので、断る。
    pub fn library(&self) -> Result<Library, LibraryError> {
        let chosen = match &self.setting {
            Some(setting) => read_setting(setting)?,
            None => None,
        };
        Ok(Library {
            root: chosen.unwrap_or_else(|| self.folder.clone()),
        })
    }

    /// フォルダを選び直す (`None` なら既定に戻す)。前のフォルダの中身には触らない。返すのは、選んだライブラリ。
    ///
    /// # Errors
    ///
    /// 環境変数で決めてあるとき、フォルダにできない場所のとき、設定ファイルを読めない・書けないとき。
    pub fn choose<F: Files>(
        &self,
        task: &Task<'_, F>,
        folder: Option<&Path>,
    ) -> Result<Library, LibraryError> {
        let setting = self.setting.as_ref().ok_or(LibraryError::Forced)?;
        if let Some(folder) = folder {
            let fits = match std::fs::metadata(folder) {
                Ok(found) => found.is_dir(),
                // まだなければ、書くときに作れる場所か。
                Err(_) => folder.parent().is_some_and(Path::is_dir) && folder.file_name().is_some(),
            };
            if !folder.is_absolute() || folder.to_str().is_none() || !fits {
                return Err(LibraryError::NotAFolder {
                    path: folder.to_owned(),
                });
            }
        }
        AssetFolder::at(crate::save::folder(setting))?.open_or_make(&task.files)?;
        let place = resolve(setting)?;
        let lock = task.patiently(|wait| lock(&place, wait))?;
        read_setting(setting)?;
        let text = match folder {
            Some(folder) => {
                serde_json::json!({ "format": SETTING_FORMAT, "version": 1, "folder": folder.to_string_lossy() })
            }
            None => serde_json::json!({ "format": SETTING_FORMAT, "version": 1 }),
        };
        let target = Target {
            belief: Belief::Unchecked,
            seen: None,
        };
        replace(
            &task.files,
            &lock,
            &place,
            text.to_string().as_bytes(),
            target,
        )?;
        self.library()
    }
}

/// 設定ファイルに書いてあるフォルダ。ファイルがない・既定のままなら `None`。
fn read_setting(path: &Path) -> Result<Option<PathBuf>, LibraryError> {
    let wrong = |problem: &str| LibraryError::Setting {
        path: path.to_owned(),
        problem: problem.to_owned(),
    };
    let file = match crate::dir::open_to_read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        file => file.map_err(|error| wrong(&error.to_string()))?,
    };
    let mut text = String::new();
    file.take(MAX_PRESET_BYTES)
        .read_to_string(&mut text)
        .map_err(|error| wrong(&error.to_string()))?;
    let Unique(value) = serde_json::from_str(&text).map_err(|error| wrong(&error.to_string()))?;
    if value.get("format").and_then(|it| it.as_str()) != Some(SETTING_FORMAT) {
        return Err(wrong("it is not a setting of aoto"));
    }
    if value.get("version").and_then(serde_json::Value::as_u64) != Some(1) {
        return Err(wrong("it was written by a newer aoto"));
    }
    match value.get("folder") {
        None => Ok(None),
        Some(folder) => {
            let folder = folder.as_str().map(PathBuf::from);
            let folder = folder.filter(|folder| folder.is_absolute());
            folder
                .map(Some)
                .ok_or_else(|| wrong("the folder is not an absolute path"))
        }
    }
}
