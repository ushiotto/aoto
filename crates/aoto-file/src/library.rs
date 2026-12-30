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
//! - **見たものにだけ、消す・置き換える・名前を変える。** 名前だけでは、別のライブラリの同じ名前のものや、見たあとで替わったものにも
//!   届く。だから、並べたときのしるし ([`Seen`]) を添えてもらい、排他を取ってから比べる。違えば断る ([`LibraryError::NotAsSeen`])。
//! - **読めないものには触らない。** 新しい aoto のもの・壊れたものは、そういうものとして並べ、置き換えも、消しも、名前の変更もしない。
//! - **音のないプリセットを作らない。** 音を先に置き、届いてからプリセットを書く。途中で止まって残るのは、完全な音のファイルだけ。
//! - プリセットを消しても、音は残す。使うプリセットがなくなったことは、答えで言う ([`Deleted::left_sounds`])。
//! - **フォルダは、操作ごとに 1 度だけ開く** ([`Library`])。設定が読めない・リンクに替わっているときは、既定に戻さず断る。
//! - 書くのは、プロジェクトの保存と同じ手順 ([`crate::save`])。フォルダは、初めて書くときに作る。

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use aoto_core::{asset_file_name, AssetSource};

use crate::assets::{copy_all_and_judge, prepare_copy, Judged, Ready, Task, Verdict};
use crate::dir::{is_exhausted, Dir, Found, Look};
use crate::identity::{Identify as _, Stamp};
use crate::own::{Check, Own, OwnError};
use crate::presets::{
    self, brief, Preset, PresetError, FACTORY, FACTORY_PRESETS, MAX_PRESET_BYTES,
};
use crate::save::{lock, replace, Belief, Place, Target, WriteLock};
use crate::setting::{self, read_short, MAX_SETTING_BYTES};
use crate::{
    moves, removal, AssetCheck, AssetError, AssetFolder, Depth, FileError, Files, Held, Identity,
    Progress,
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
    #[error("there is already a preset named {found:?}. Nothing was changed. Choose another name{}", if *replaceable { ", or replace it on purpose with --overwrite and the \"seen\" that `aoto preset-list` gives for it" } else { "" })]
    Taken { found: String, replaceable: bool },
    /// 名前の指すものが、並べたときのもの ([`Seen`]) ではない。
    #[error("the preset {name:?} is not the one that was listed: another program changed or replaced it, or the library is now another folder. Nothing was changed. List the presets again (`aoto preset-list`) and look at it before you run this again")]
    NotAsSeen { name: String },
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
    #[error("{}: a library folder must be an absolute path to a folder, not to a link to one", path.display())]
    NotAFolder { path: PathBuf },
    #[error("{}: the setting of the library folder cannot be used: {problem}. Nothing was changed. AOTO_LIBRARY chooses a folder without this setting", path.display())]
    Setting { path: PathBuf, problem: String },
    #[error("it was cancelled")]
    Cancelled,
    /// 保存するキットの音がない。画面に並ぶのは、音ではなくパッドなので、使うパッドを言う。
    #[error("{pads}: {source}")]
    PadSound {
        pads: String,
        source: Box<AssetError>,
    },
    #[error(transparent)]
    File(#[from] FileError),
}

/// 置き場所にあるのは設定だけなので、使えなければ、設定が使えない。
impl From<OwnError> for LibraryError {
    fn from(error: OwnError) -> Self {
        match error {
            OwnError::NotOurs { path, problem } => Self::Setting { path, problem },
            OwnError::OwnPlace { path, folder } => Self::Setting {
                path,
                problem: format!("it is inside {}", folder.display()),
            },
            OwnError::Cancelled => Self::Cancelled,
            OwnError::File(error) => Self::File(error),
        }
    }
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
            return Err(LibraryError::Factory { name: brief(name) });
        }
        match why_not_a_name(name) {
            None => Ok(Self(name.to_owned())),
            Some(problem) => Err(LibraryError::BadName {
                name: brief(name),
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

    fn not_as_seen(&self) -> LibraryError {
        LibraryError::NotAsSeen {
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

/// 並べたプリセットのしるし: どのライブラリのフォルダの、どのファイルの、どの中身か。中を読み解くものではなく、同じかを比べるだけのもの。
///
/// フォルダが別なら、同じ名前・同じ中身でも違う。同じ中身で作り直されたファイルも、違う (見たものではない)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen(String);

impl Seen {
    fn of(root: &Dir, stamp: &Stamp, content: &Identity) -> Result<Self, FileError> {
        let found = root.metadata().map_err(FileError::io(root.path()))?;
        let folder = (found.dev(), found.ino());
        let all = format!("{folder:?} {:?} {}", stamp.file(), content.token());
        let mut token = Identity::of(all.as_bytes()).sha256();
        token.truncate(SEEN_DIGITS);
        Ok(Self(token))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Seen {
    fn from(token: &str) -> Self {
        Self(token.to_owned())
    }
}

/// [`Seen`] の長さ (16 進の桁)。
const SEEN_DIGITS: usize = 32;

/// 並べたプリセット 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    /// 消す・置き換える・名前を変えるときに添えるしるし。それができないもの (aoto に入っているもの、読めないもの) には、ない。
    pub seen: Option<Seen>,
    /// 中身。使えなければ、その理由。
    pub preset: Result<Preset, PresetError>,
    /// 要る音 ([`Preset::sounds`] の順) について、見たこと。音が要らなければ空。
    pub sounds: Vec<Sighting>,
}

/// ライブラリの音について、見たこと。見たところより多くは言わない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sighting {
    Missing,
    /// 調べられない: 開けない・そこにあるのがファイルではない。長さも中身も見ていない。
    Unreadable,
    /// 並べるときに見るのは、あるかと長さだけ。
    Length {
        right: bool,
    },
    /// 当てるときに読んで分かったこと。ファイルがそのときのままのあいだだけ ([`Checks`])。
    Read(Verdict),
}

/// 当てるときに読んだ音の結果。ファイルの見た目 ([`Stamp`]) が変われば、なかったことになる。
///
/// 写しても分け合う。プロセスのあいだだけのもので、ファイルには書かない: 新しく始めれば、また「長さだけ」から。
#[derive(Debug, Clone, Default)]
struct Checks(Arc<Mutex<BTreeMap<Identity, Judged>>>);

/// 覚えていることは、どのライブラリかには関わらない。
impl PartialEq for Checks {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Checks {}

impl Checks {
    fn remember(&self, sound: Identity, judged: Judged) {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // 並べる数より多くは要らない。忘れても、また「長さだけ」になるだけ。
        if known.len() >= MAX_LISTED {
            known.clear();
        }
        known.insert(sound, judged);
    }

    /// `sounds` にある `sound` の状態。中身は読まない。
    fn state(&self, sounds: &AssetFolder, sound: &Identity) -> Sighting {
        let stamp = match look(sounds, sound) {
            Err(_) | Ok(Look::Other) => return Sighting::Unreadable,
            Ok(Look::Missing) => return Sighting::Missing,
            Ok(Look::File(stamp)) => stamp,
        };
        if stamp.bytes() != sound.bytes() {
            return Sighting::Length { right: false };
        }
        let known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let judged = known.get(sound).and_then(|judged| judged.of(&stamp));
        judged.map_or(Sighting::Length { right: true }, Sighting::Read)
    }
}

/// `sounds` の、`sound` の名前にあるもの。
fn look(sounds: &AssetFolder, sound: &Identity) -> Result<Look, FileError> {
    let Some(dir) = sounds.open()? else {
        return Ok(Look::Missing);
    };
    let name = OsString::from(asset_file_name(sound));
    dir.look(&name).map_err(FileError::io(&dir.shown(&name)))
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
    /// 使っていた音のファイル。ほかに使うプリセットがあると分かっているものは、入らない。
    pub left_sounds: Vec<LeftSound>,
}

/// 残してある音。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftSound {
    /// `sounds/` の中の名前。
    pub file: String,
    pub bytes: u64,
    pub state: SoundUse,
}

/// 残した音が、まだ使われているか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundUse {
    /// どのプリセットも読めて、使うものがなかった。
    Unused,
    /// 読めないプリセットがあるので、分からない。
    Unknown,
}

/// ライブラリ 1 つ。まだフォルダがないこともある。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Library {
    root: PathBuf,
    checks: Checks,
}

/// 開いてあるライブラリのフォルダ。
struct Shelves {
    root: Dir,
}

impl Shelves {
    /// 同じフォルダを、もう 1 つ開く (パスはたどり直さない)。
    fn again(&self) -> Result<Dir, FileError> {
        let root = &self.root;
        root.enter(Path::new("."))
            .map_err(FileError::io(root.path()))
    }

    /// プリセットの置き場。フォルダがなければ `None`。
    fn presets(&self) -> Result<Option<Dir>, FileError> {
        AssetFolder::within(self.again()?, PRESETS).open()
    }

    /// 音の置き場。まだフォルダがないこともある。
    fn sounds(&self) -> Result<AssetFolder, FileError> {
        Ok(AssetFolder::within(self.again()?, SOUNDS))
    }
}

/// 使えるプリセットのファイル。中身と、読んだときの見た目と、指紋。
struct Stored {
    preset: Preset,
    stamp: Stamp,
    content: Identity,
}

impl Stored {
    fn seen(&self, root: &Dir) -> Result<Seen, FileError> {
        Seen::of(root, &self.stamp, &self.content)
    }
}

impl Library {
    #[must_use]
    pub fn at(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            checks: Checks::default(),
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// 開く。まだなければ `None`。
    ///
    /// どの操作も、フォルダをここで 1 度だけ開き、そのあとは開いたもの ([`Shelves`]) だけを使う: パスをたどり直さないので、
    /// 途中で差し替わっても、別のフォルダに届かない。フォルダそのものがリンクなら、断る (リンクの先は、選んだ場所ではない)。
    /// 入れ物のフォルダがないのは、まだ作っていないのとは違う (外付けのディスクが外れた、など) ので、断る。
    fn open(&self) -> Result<Option<Shelves>, FileError> {
        let root = AssetFolder::at(&self.root)?.open()?;
        Ok(root.map(|root| Shelves { root }))
    }

    /// 開く。なければ作る (作るのは、いちばん下のフォルダだけ)。
    fn open_or_make(&self, files: &(impl Files + ?Sized)) -> Result<Shelves, FileError> {
        let root = AssetFolder::at(&self.root)?.open_or_make(files)?;
        Ok(Shelves { root })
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
                seen: None,
                preset: presets::decode(text),
                sounds: Vec::new(),
            })
            .collect();
        let none = |entries| Listing {
            entries,
            omitted: 0,
        };
        let Some(shelves) = self.open()? else {
            return Ok(none(entries));
        };
        let Some(dir) = shelves.presets()? else {
            return Ok(none(entries));
        };
        let sounds = shelves.sounds()?;
        // 同じ音を使うプリセットがいくつあっても、見るのは 1 度。
        let mut looked = BTreeMap::new();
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
            let read = if badly_named {
                Err(PresetError::Broken(
                    "its file name cannot be the name of a preset".to_owned(),
                ))
            } else {
                read
            };
            let seen = read
                .as_ref()
                .ok()
                .map(|stored| stored.seen(&shelves.root))
                .transpose()?;
            let preset = read.map(|stored| stored.preset);
            let wanted = preset.as_ref().map_or_default(Preset::sounds);
            let wanted = wanted.into_iter().map(|sound| {
                let state = looked.entry(sound.content);
                *state.or_insert_with(|| self.checks.state(&sounds, &sound.content))
            });
            let found = wanted.collect();
            entries.push(Entry {
                name,
                seen,
                preset,
                sounds: found,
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
            let (_, text) =
                found.ok_or_else(|| LibraryError::NoSuchPreset { name: brief(name) })?;
            return presets::decode(text).map_err(|source| LibraryError::Unusable {
                name: name.to_owned(),
                source,
            });
        }
        let name = PresetName::new(name)?;
        let (_, dir) = self.holding(&name)?;
        Ok(usable(&dir, &name)?.preset)
    }

    /// `preset` を `name` として書く。音があれば、`from` (プロジェクトのアセットのフォルダ) から、すべて先に写す。
    /// 同じ名前のものは、`overwrite` のしるしのものだけを置き換える。
    ///
    /// # Errors
    ///
    /// 名前がぶつかるとき、しるしのものではないとき、音がないとき、書けないとき。[`LibraryError::is_done`] のほかは、プリセットは増えも変わりもしていない。
    pub fn save<F: Files>(
        &self,
        task: Task<'_, F>,
        name: &PresetName,
        preset: &Preset,
        overwrite: Option<&Seen>,
        from: Option<&AssetFolder>,
    ) -> Result<(), LibraryError> {
        // 置き換えるはずのものがないなら、断るだけ: フォルダも作らない。
        let shelves = match (overwrite, self.holding(name)) {
            (None, _) => self.open_or_make(&task.files)?,
            (Some(_), Err(LibraryError::NoSuchPreset { .. })) => return Err(name.not_as_seen()),
            (Some(_), held) => held?.0,
        };
        let writing = Writing::begin(shelves, &task)?;
        let there = may_write(&writing, name, overwrite)?;
        for sound in preset.sounds() {
            let from = from.ok_or(FileError::Asset(AssetError::NoFolder))?;
            let sounds = &writing.sounds;
            let copying = Task {
                files: &task.files,
                wait: task.wait,
                progress: task.progress,
            };
            let (_, ready) = prepare_copy(copying, from, sounds, Held::default(), sound)
                .map_err(|error| on_the_pads(preset, sound, error))?;
            ready.commit(sounds)?;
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

    /// しるし `seen` のプリセットの、名前を変える。
    ///
    /// # Errors
    ///
    /// ない・読めない・しるしのものではない・新しい名前がぶつかるとき。
    pub fn retitle<F: Files>(
        &self,
        task: Task<'_, F>,
        from: &PresetName,
        seen: &Seen,
        to: &PresetName,
    ) -> Result<(), LibraryError> {
        let (shelves, _) = self.holding(from)?;
        let writing = Writing::begin(shelves, &task)?;
        let dir = &writing.presets;
        let Stored { stamp, .. } = writing.as_seen(from, seen)?;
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

    /// しるし `seen` のプリセットを消す。音は残す。
    ///
    /// 比べてから名前を外すまでのわずかなあいだに、aoto の排他を見ないプログラムが同じ名前を替えたことだけは、分からない
    /// ([`crate::removal`])。
    ///
    /// # Errors
    ///
    /// ない・読めない・しるしのものではないとき。
    pub fn delete<F: Files>(
        &self,
        task: Task<'_, F>,
        name: &PresetName,
        seen: &Seen,
    ) -> Result<Deleted, LibraryError> {
        let (shelves, _) = self.holding(name)?;
        let writing = Writing::begin(shelves, &task)?;
        let dir = &writing.presets;
        let Stored { preset, stamp, .. } = writing.as_seen(name, seen)?;
        let file = name.file();
        let removed = removal::preset(&task.files, dir, &file, &stamp);
        // 失敗と言われても、消えていれば済んでいる。
        if !matches!(dir.look(&file), Ok(Look::Missing)) {
            removed.map_err(FileError::io(&dir.shown(&file)))?;
        }
        flushed(&task.files, dir, || {
            format!("deleting the preset {:?}", name.0)
        })?;
        let mut left = preset.sounds();
        left.retain(|sound| has(&task.files, &writing.sounds, sound));
        let left = left.into_iter().map(|sound| sound.content).collect();
        let (left, state) = unused(dir, left);
        let left = left.into_iter().map(|content| LeftSound {
            file: asset_file_name(&content),
            bytes: content.bytes(),
            state,
        });
        Ok(Deleted {
            left_sounds: left.collect(),
        })
    }

    /// 開いてあるライブラリと、その `presets/`。どちらかがなければ、`name` もない。
    fn holding(&self, name: &PresetName) -> Result<(Shelves, Dir), LibraryError> {
        let shelves = self.open()?.ok_or_else(|| name.missing())?;
        let presets = shelves.presets()?.ok_or_else(|| name.missing())?;
        Ok((shelves, presets))
    }

    /// プリセットの音 `sounds` を、プロジェクトのアセットのフォルダ `to` に写す準備をする。中身まで読むので、合っていたか・
    /// 違ったかを覚える ([`Entry::sounds`])。返す中身は、`sounds` の順。
    ///
    /// # Errors
    ///
    /// [`crate::assets::prepare_copy`] と同じ。1 つでも写せなければ、どれも増えていない。
    pub fn lend<F: Files>(
        &self,
        task: Task<'_, F>,
        sounds: &[&AssetSource],
        to: &AssetFolder,
    ) -> Result<(Vec<AssetSource>, Ready<F>), LibraryError> {
        let from = match self.open()? {
            Some(shelves) => shelves.sounds()?,
            // プリセットを読んだあとで、ライブラリごとなくなった。
            None => AssetFolder::at(&self.root)?,
        };
        let mut judged = Vec::new();
        let lent = copy_all_and_judge(task, &from, to, Held::default(), sounds, &mut judged);
        for (sound, judged) in judged {
            self.checks.remember(sound, judged);
        }
        Ok(lent?)
    }
}

/// 書く権利: ライブラリのフォルダの排他と、開いてある置き場。
struct Writing {
    /// ライブラリのフォルダ。
    root: Dir,
    presets: Dir,
    sounds: AssetFolder,
    lock: WriteLock,
}

impl Writing {
    fn begin<F: Files>(shelves: Shelves, task: &Task<'_, F>) -> Result<Self, LibraryError> {
        let presets = AssetFolder::within(shelves.again()?, PRESETS);
        let sounds = shelves.sounds()?;
        let root = shelves.again()?;
        let place = Place::inside(shelves.root, OsStr::new(PRESETS));
        let lock = task.patiently(|wait| lock(&place, wait))?;
        if task.progress.is_cancelled() {
            return Err(LibraryError::Cancelled);
        }
        Ok(Self {
            root,
            presets: presets.open_or_make(&task.files)?,
            sounds,
            lock,
        })
    }

    /// `name` の、使えるプリセット。並べたとき `seen` だったものに限る。排他を持っているので、aoto どうしでは、このあと替わらない。
    fn as_seen(&self, name: &PresetName, seen: &Seen) -> Result<Stored, LibraryError> {
        let stored = usable(&self.presets, name)?;
        if stored.seen(&self.root)? == *seen {
            Ok(stored)
        } else {
            Err(name.not_as_seen())
        }
    }
}

/// `sounds` のうち、`dir` のプリセットのどれも使っていないと見えるもの。どのプリセットも、読むのは 1 度だけ。
///
/// 読めないもの (新しい aoto のもの、壊れたもの) は、使っているかもしれない: 使われていないとは言わない。
fn unused(dir: &Dir, mut sounds: BTreeSet<Identity>) -> (BTreeSet<Identity>, SoundUse) {
    if sounds.is_empty() {
        return (sounds, SoundUse::Unused);
    }
    let Ok(names) = stems(dir) else {
        return (sounds, SoundUse::Unknown);
    };
    let mut state = SoundUse::Unused;
    for stem in &names {
        match read_stem(dir, stem) {
            // 調べているあいだに消えた。
            Ok(None) => {}
            Ok(Some(Ok(other))) => {
                for sound in other.preset.sounds() {
                    sounds.remove(&sound.content);
                }
            }
            Ok(Some(Err(_))) | Err(_) => state = SoundUse::Unknown,
        }
    }
    (sounds, state)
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

fn has(files: &(impl Files + ?Sized), sounds: &AssetFolder, sound: &AssetSource) -> bool {
    sounds.check(files, [&sound.content], Depth::Quick) == [AssetCheck::Ok]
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
    let text = match read_short(&crate::Disk, file, MAX_PRESET_BYTES) {
        Ok(text) => text,
        Err(error) => return broken(error.to_string()),
    };
    Ok(Some(presets::decode(&text).map(|preset| Stored {
        preset,
        stamp: Stamp::of(&found),
        content: Identity::of(text.as_bytes()),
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
    writing: &Writing,
    name: &PresetName,
    overwrite: Option<&Seen>,
) -> Result<Option<Identity>, LibraryError> {
    let found = clash(&writing.presets, name, None)?;
    match (found, overwrite) {
        (None, None) => Ok(None),
        // 置き換えるはずのものが、もうない。
        (None, Some(_)) => Err(name.not_as_seen()),
        (Some(found), Some(seen)) if found == name.0 => writing
            .as_seen(name, seen)
            .map(|stored| Some(stored.content)),
        (Some(found), _) => Err(LibraryError::Taken {
            replaceable: found == name.0,
            found,
        }),
    }
}

/// 利用者のライブラリがどこにあるか。環境変数、設定ファイル、既定の順に決まる。
///
/// アプリと CLI のファイルモードが、同じ設定を読む。読むのは [`LibraryHome::library`] を呼んだとき (仕事の準備の中)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryHome {
    folder: PathBuf,
    /// フォルダを書いておく設定ファイル。環境変数で決めてあれば `None`。
    setting: Option<Own>,
    checks: Checks,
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
            checks: Checks::default(),
        }
    }

    /// 設定ファイル `setting` に書いてあるフォルダ。なければ `default`。`setting` の入っているフォルダとファイルでは、
    /// リンクをたどらない。その上は、呼び手が選んだ場所。
    #[must_use]
    pub fn chosen_in(setting: &Path, default: PathBuf) -> Self {
        let folder = setting.parent().unwrap_or(setting);
        let (base, below) = match (folder.parent(), folder.file_name()) {
            (Some(base), Some(name)) => (base, Path::new(name)),
            _ => (folder, Path::new("")),
        };
        let name = setting.file_name().unwrap_or_default();
        Self::of(base, below, &name.to_string_lossy(), default)
    }

    /// `base` までは、利用者が選んだ場所。設定は、その中の `below` の `name`。
    fn of(base: &Path, below: &Path, name: &str, default: PathBuf) -> Self {
        let is_setting = |head: &[u8]| {
            let text = std::str::from_utf8(head);
            text.is_ok_and(|text| setting::parse(text, SETTING_FORMAT).is_ok())
        };
        let setting = Own::new(base, below, name, is_setting, MAX_SETTING_BYTES);
        Self {
            folder: default,
            setting: Some(setting),
            checks: Checks::default(),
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
                let below = Path::new("Library/Application Support/dev.aoto.app");
                Ok(Self::of(&home, below, "library.json", home.join("Music/aoto")))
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
            checks: self.checks.clone(),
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
        // うしろの `/` を除く: 付いていると、リンクの先を見てしまう。
        let folder: Option<PathBuf> = folder.map(|folder| folder.components().collect());
        if let Some(folder) = &folder {
            let fits = match std::fs::symlink_metadata(folder) {
                Ok(found) => found.is_dir(),
                // まだなければ、書くときに作れる場所か。
                Err(_) => folder.parent().is_some_and(Path::is_dir),
            };
            let named = folder.file_name().is_some();
            if !folder.is_absolute() || folder.to_str().is_none() || !named || !fits {
                return Err(LibraryError::NotAFolder {
                    path: folder.clone(),
                });
            }
        }
        // 読めない設定は、置き換えない。排他する前にも確かめるのは、断るなら、排他のファイルも作らないように。
        read_setting(setting)?;
        let claim = setting.claim(task, &[], Check::Known(&[]))?;
        read_setting(setting)?;
        let mut value = serde_json::Map::new();
        if let Some(folder) = &folder {
            let folder = folder.to_string_lossy().into_owned();
            value.insert("folder".to_owned(), folder.into());
        }
        claim.replace(task, setting::text(value, SETTING_FORMAT).as_bytes())?;
        self.library()
    }
}

/// 設定ファイルに書いてあるフォルダ。ファイルがない・既定のままなら `None`。
fn read_setting(own: &Own) -> Result<Option<PathBuf>, LibraryError> {
    let unusable = |problem: String| LibraryError::Setting {
        path: own.path(),
        problem,
    };
    let wrong = |problem: &str| unusable(setting::to_mend(problem));
    let Some((file, _)) = own.find().map_err(unusable)? else {
        return Ok(None);
    };
    let text = read_short(&crate::Disk, file, MAX_SETTING_BYTES);
    let text = text.map_err(|error| wrong(&error.to_string()))?;
    let value = setting::parse(&text, SETTING_FORMAT).map_err(|problem| wrong(&problem))?;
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

/// 音 `sound` がなくて `preset` を保存できない理由に、その音を使うパッド (番号は 1 始まり) を添える。
fn on_the_pads(preset: &Preset, sound: &AssetSource, error: FileError) -> LibraryError {
    let FileError::Asset(source @ AssetError::NoSound { .. }) = error else {
        return error.into();
    };
    let pads = (1_usize..).zip(preset.pads());
    let mut users = pads.filter(|(_, pad)| {
        let own = pad.sound.as_ref();
        own.is_some_and(|own| own.content == sound.content)
    });
    let Some((number, pad)) = users.next() else {
        return FileError::from(source).into();
    };
    let first = format!("pad {number} ({:?})", pad.plan.name());
    let pads = match users.count() {
        0 => first,
        more => format!("{first} and {more} more"),
    };
    let source = Box::new(source);
    LibraryError::PadSound { pads, source }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LOCK_WAIT;

    /// 覚えるのは 2,000 個まで。次の 1 つで、前のものを忘れる。
    #[test]
    fn what_is_remembered_about_sounds_is_bounded() {
        let dir = std::env::temp_dir().join(format!("aoto-checks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let from = AssetFolder::at(&dir.join("from")).expect("from");
        let to = AssetFolder::at(&dir.join("to")).expect("to");
        std::fs::create_dir_all(from.path()).expect("dir");
        let content = Identity::from_digest(4, [0; 32]);
        std::fs::write(from.path().join(asset_file_name(&content)), b"junk").expect("write");
        let wanted = AssetSource {
            name: "junk.wav".to_owned(),
            content,
            channels: 1,
            sample_rate: 48_000,
            frames: 1,
        };
        let task = Task {
            files: crate::Disk,
            wait: LOCK_WAIT,
            progress: &Progress::default(),
        };
        let mut judged = Vec::new();
        let copied = copy_all_and_judge(task, &from, &to, Held::default(), &[&wanted], &mut judged);
        let refused = copied.map(drop).is_err();
        let (_, judged) = judged.pop().expect("it was read");
        let checks = Checks::default();
        let sound = |n: u64| Identity::from_digest(n, [0; 32]);
        for n in 0..2_000 {
            checks.remember(sound(n), judged);
        }
        let known = || checks.0.lock().expect("lock").len();
        let full = known();
        checks.remember(sound(2_000), judged);
        let after = known();
        checks.remember(content, judged);
        let state = checks.state(&from, &content);
        std::fs::remove_dir_all(&dir).expect("remove");
        assert!(refused);
        assert_eq!((full, after), (2_000, 1));
        assert_eq!(state, Sighting::Read(Verdict::BadHeader));
    }
}
