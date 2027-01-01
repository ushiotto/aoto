//! 人が選んだキーの割り当て: どこに書いてあるか ([`KeyHome`])、既定とどう重なるか ([`Overview`])。
//!
//! ```text
//! ~/Library/Application Support/dev.aoto.app/keys.json
//! {"format":"aoto-keys","version":1,"keys":{"clip_duplicate":["cmd+b"],"undo":[]}}
//! ```
//!
//! プロジェクトにも Undo にも入らない。アプリと CLI が、そのたびに同じファイルを読むので、窓が開いていなくても替えられる。
//! 書いてあるのは、既定と違うものだけ。
//!
//! - **1 つの間違いは、その操作だけのこと。** 知らない操作・使えないキーは、使わずに理由を言い ([`Overview::skipped`])、ほかを替えて
//!   書き直しても、そのまま残す。
//! - **ファイルごと読めないなら、既定のキーで動き、** その理由を言い ([`Overview::unreadable`])、替えることは断る。すべてを既定に戻す
//!   ([`KeyHome::reset_all`]) のだけは通り、読めないファイルは、別の名前で残す。
//! - **どの既定とも、人の選んだほうが勝つ。** あとの aoto が足した既定のキーと重なったら、そちらがなくす ([`Bound::lost`])。

mod key;
mod register;
mod table;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::assets::Task;
use crate::own::{Check, Own, OwnError};
use crate::setting::{self, MAX_SETTING_BYTES};
use crate::{Disk, FileError, Files};

pub use key::{Key, KeyFault};
pub use register::{built_in, Fixed, Row};
pub use table::{Bound, Holder, Lost, Skipped};

use table::Entries;

/// 設定ファイルの `format` に書く印。
const SETTING_FORMAT: &str = "aoto-keys";

/// キーの割り当てを替えられなかった理由。どれも、何も変えていない。
#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    #[error("{operation} is not an operation that has a key of its own to change (`aoto keys` lists them)")]
    UnknownOperation { operation: String },
    #[error("the keys of {operation} cannot be changed: {why}")]
    Fixed { operation: String, why: Fixed },
    #[error("{text:?} cannot be used as a key: {why}")]
    BadKey { text: String, why: KeyFault },
    #[error("the keys of {operation} are not a list of texts")]
    NotAList { operation: String },
    #[error("{key} is kept for the menu, macOS, dialogs, buttons and text fields, so only the operation that has it from the start can have it")]
    Reserved { key: Key },
    #[error(
        "{key} is already the key of {}. Nothing was changed. {}",
        shown(holders),
        way_out(holders)
    )]
    Taken { key: Key, holders: Vec<Holder> },
    #[error("{}: the keys that you chose cannot be read: {problem}. Nothing was changed, and the default keys are in use. `aoto keys-reset` starts again from the defaults and keeps this file under another name", path.display())]
    Setting { path: PathBuf, problem: String },
    #[error("{}: aoto keeps your keys here, but there is {problem}. It was left alone, and nothing was changed", path.display())]
    NotOurs { path: PathBuf, problem: String },
    #[error(transparent)]
    File(#[from] FileError),
}

impl KeyError {
    fn unknown(operation: &str) -> Self {
        Self::UnknownOperation {
            operation: operation.to_owned(),
        }
    }

    fn taken(key: &Key, holders: Vec<Holder>) -> Self {
        Self::Taken {
            key: key.clone(),
            holders,
        }
    }
}

fn shown(holders: &[Holder]) -> String {
    let holders = holders.iter();
    let each = holders.map(
        |Holder {
             operation, area, ..
         }| format!("{operation} (in {area})"),
    );
    each.collect::<Vec<_>>().join(", ")
}

fn way_out(holders: &[Holder]) -> String {
    match holders
        .iter()
        .find_map(|holder| Some((&holder.operation, holder.fixed?)))
    {
        Some((operation, why)) => format!("It cannot be taken from {operation}: {why}"),
        None => "Add --take to take it away from there and give it here".to_owned(),
    }
}

impl From<OwnError> for KeyError {
    fn from(error: OwnError) -> Self {
        match error {
            OwnError::NotOurs { path, problem } => Self::NotOurs { path, problem },
            OwnError::File(error) => Self::File(error),
            // 見るフォルダを持たず、やめる口もないので、どちらも起きない。
            OwnError::OwnPlace { path, .. } => Self::NotOurs {
                path,
                problem: "a sound folder".to_owned(),
            },
            OwnError::Cancelled => Self::File(FileError::io(Path::new(""))(
                std::io::ErrorKind::Interrupted.into(),
            )),
        }
    }
}

/// いまのキー。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overview {
    pub path: PathBuf,
    /// キーの付けられる操作すべて。表の順。
    pub bound: Vec<Bound>,
    pub skipped: Vec<Skipped>,
    /// ファイルごと読めないなら、その理由。そのとき、どの操作も既定のキー。
    pub unreadable: Option<String>,
    /// 読めなかったファイルを残した場所。[`KeyHome::reset_all`] の答えにだけ。
    pub kept: Option<PathBuf>,
}

/// 割り当てのファイルが、どこにあるか。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyHome {
    setting: Own,
}

/// ファイルの中身: 変更と、知らない項目も入った全体。
type Read = (Entries, Map<String, Value>);

impl KeyHome {
    /// ファイル `setting` に書く。入っているフォルダとファイルでは、リンクをたどらない。その上は、呼び手が選んだ場所。
    #[must_use]
    pub fn at(setting: &Path) -> Self {
        let folder = setting.parent().unwrap_or(setting);
        let (base, below) = match (folder.parent(), folder.file_name()) {
            (Some(base), Some(name)) => (base, Path::new(name)),
            _ => (folder, Path::new("")),
        };
        let name = setting.file_name().unwrap_or_default();
        Self::of(base, below, &name.to_string_lossy())
    }

    fn of(base: &Path, below: &Path, name: &str) -> Self {
        let is_ours = |head: &[u8]| std::str::from_utf8(head).is_ok_and(|text| parse(text).is_ok());
        Self {
            setting: Own::new(base, below, name, is_ours, MAX_SETTING_BYTES),
        }
    }

    /// 環境変数 `AOTO_KEYS` (`forced`。ファイル) と `HOME` (`home`) の値から決める。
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
        if let Some(forced) = forced {
            return Ok(Self::at(&absolute("AOTO_KEYS", forced)?));
        }
        let home = home.ok_or(
            "HOME is not set, so there is no place for your keys (set AOTO_KEYS to choose a file)",
        )?;
        let below = Path::new("Library/Application Support/dev.aoto.app");
        Ok(Self::of(&absolute("HOME", home)?, below, "keys.json"))
    }

    /// いまのキー。ファイルを読めなくても、既定のキーで答える。
    #[must_use]
    pub fn overview(&self) -> Overview {
        let (entries, unreadable) = match self.read(&Disk) {
            Ok((entries, _)) => (entries, None),
            Err(problem) => (Entries::new(), Some(problem)),
        };
        self.shown(&entries, unreadable)
    }

    fn shown(&self, entries: &Entries, unreadable: Option<String>) -> Overview {
        let (bound, skipped) = table::lay(built_in(), entries);
        Overview {
            path: self.setting.path(),
            bound,
            skipped,
            unreadable,
            kept: None,
        }
    }

    /// 読む。なければ、何も変えていない。読めなければ、その理由。
    fn read<F: Files>(&self, files: &F) -> Result<Read, String> {
        let Some((file, _)) = self.setting.find()? else {
            return Ok(Read::default());
        };
        let text = setting::read_short(files, file, MAX_SETTING_BYTES);
        parse(&text.map_err(|error| error.to_string())?)
    }

    /// `operation` のキーを `keys` にする (空なら、キーなし)。`take` なら、ほかの操作が持っているキーは、そこから外して付ける。
    /// どちらも、ファイルを 1 度書くだけ。
    ///
    /// # Errors
    ///
    /// キーを替えられない操作のとき、使えないキーのとき、ほかの操作が持っているとき、ファイルを読めない・書けないとき。
    pub fn set<F: Files>(
        &self,
        task: &Task<'_, F>,
        operation: &str,
        keys: &[String],
        take: bool,
    ) -> Result<Overview, KeyError> {
        self.change(task, |entries| {
            table::set(built_in(), entries, operation, keys, take)
        })
    }

    /// `operation` のキーを、既定に戻す。`take` は [`KeyHome::set`] と同じ。
    ///
    /// # Errors
    ///
    /// 既定のキーを、いまはほかの操作が持っているとき。そのほかは [`KeyHome::set`] と同じ。
    pub fn reset<F: Files>(
        &self,
        task: &Task<'_, F>,
        operation: &str,
        take: bool,
    ) -> Result<Overview, KeyError> {
        self.change(task, |entries| {
            table::reset(built_in(), entries, operation, take)
        })
    }

    /// 断るなら、何も (排他のファイルも) 作らないうちに断る。決めるのは、排他してから読み直したもの: 同時に替えた 2 つは、どちらも残る。
    fn change<F: Files>(
        &self,
        task: &Task<'_, F>,
        edit: impl Fn(&mut Entries) -> Result<(), KeyError>,
    ) -> Result<Overview, KeyError> {
        let read = || {
            self.read(&task.files).map_err(|problem| KeyError::Setting {
                path: self.setting.path(),
                problem,
            })
        };
        edit(&mut read()?.0)?;
        let claim = self.setting.claim(task, &[], Check::Known(&[]))?;
        let (before, whole) = read()?;
        let mut entries = before.clone();
        edit(&mut entries)?;
        if entries != before {
            claim.replace(task, written(whole, &entries).as_bytes())?;
        }
        Ok(self.shown(&entries, None))
    }

    /// すべてのキーを、既定に戻す。読めないファイルは、隣の別の名前 ([`Overview::kept`]) で残す。
    ///
    /// # Errors
    ///
    /// ファイルを書けないとき。
    pub fn reset_all<F: Files>(&self, task: &Task<'_, F>) -> Result<Overview, KeyError> {
        let kept = match self.read(&task.files) {
            Ok((entries, _)) if entries.is_empty() => None,
            Ok(_) => {
                let claim = self.setting.claim(task, &[], Check::Known(&[]))?;
                let (_, whole) = self.read(&task.files).unwrap_or_default();
                claim.replace(task, written(whole, &Entries::new()).as_bytes())?;
                None
            }
            // 置いたままにせず、よけるだけで済む: ファイルがないのは、既定のまま。
            Err(_) => self.setting.make_room(task)?,
        };
        Ok(Overview {
            kept,
            ..self.shown(&Entries::new(), None)
        })
    }
}

/// ファイルの中身を読む。
fn parse(text: &str) -> Result<Read, String> {
    match setting::parse(text, SETTING_FORMAT)? {
        Value::Object(whole) => match whole.get("keys") {
            None => Ok((Entries::new(), whole)),
            Some(Value::Object(entries)) => Ok((entries.clone(), whole)),
            Some(_) => Err("its keys are not a list of operations".to_owned()),
        },
        _ => Err("it is not a setting of aoto".to_owned()),
    }
}

/// `entries` を入れた、ファイルの中身。知らない項目は、そのまま。
fn written(mut whole: Map<String, Value>, entries: &Entries) -> String {
    whole.insert("keys".to_owned(), Value::Object(entries.clone()));
    setting::text(whole, SETTING_FORMAT)
}
