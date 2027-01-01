//! キーの割り当ての依頼 (`keys_*`)。決まりとファイルは [`aoto_file::keys`]。
//!
//! 仕事にせず、依頼の中で終える: 小さいファイルを 1 つ読んで書くだけで、ほかの仕事が進んでいるときも替えられる。排他を待つのも
//! [`PATIENCE`] まで (ほかの書き手も、同じだけのことしかしない)。

use std::path::Path;
use std::time::Duration;

use aoto_file::assets::Task;
use aoto_file::keys::{Fixed, Holder, KeyError, KeyHome, Overview};
use aoto_file::Progress;
use aoto_ipc::{AppReason, KeyFault, KeyFixed, KeyHolder, KeyLost, KeyReport, KeyRow, KeySkipped};

use crate::{App, AssetWork, Begun, Error};

/// ほかの aoto が書き終えるのを待つ時間。依頼の中なので、短い。
const PATIENCE: Duration = Duration::from_secs(1);

impl App {
    /// キーの割り当てのファイルの場所を教える (決められなかったのなら、その理由)。教えていないアプリは、キーの依頼を断る。
    #[must_use]
    pub fn with_keys(mut self, home: Result<KeyHome, String>) -> Self {
        self.keys = home;
        self
    }

    /// いまのキー。
    pub(crate) fn keys_shown(&self) -> Result<Begun, Error> {
        let home = self.keys.as_ref();
        let home = home.map_err(|why| Error::NoKeys(why.clone()))?;
        Ok(told(&home.overview()))
    }

    /// `operation` のキーを `keys` にする。
    pub(crate) fn keys_set(
        &self,
        operation: &str,
        keys: &[String],
        take: bool,
    ) -> Result<Begun, Error> {
        self.change_keys(|home, task| home.set(task, operation, keys, take))
    }

    /// 既定に戻す。`operation` がなければ、すべて。
    pub(crate) fn keys_reset(&self, operation: Option<&str>, take: bool) -> Result<Begun, Error> {
        self.change_keys(|home, task| match operation {
            Some(operation) => home.reset(task, operation, take),
            None => home.reset_all(task),
        })
    }

    fn change_keys(
        &self,
        act: impl FnOnce(&KeyHome, &Task<'_, crate::jobs::Disk>) -> Result<Overview, KeyError>,
    ) -> Result<Begun, Error> {
        let home = self.keys.as_ref();
        let home = home.map_err(|why| Error::NoKeys(why.clone()))?;
        let progress = Progress::default();
        let task = Task {
            files: self.files.clone(),
            wait: PATIENCE,
            progress: &progress,
        };
        Ok(told(&act(home, &task).map_err(Error::Keys)?))
    }
}

fn shown(path: &Path) -> String {
    path.display().to_string()
}

fn written<'a, T: ToString + 'a>(keys: impl IntoIterator<Item = &'a T>) -> Vec<String> {
    keys.into_iter().map(ToString::to_string).collect()
}

fn told(overview: &Overview) -> Begun {
    let operations = overview.bound.iter().map(|bound| KeyRow {
        operation: bound.row.id.clone(),
        label: bound.row.label.clone(),
        keys: written(&bound.keys),
        default: written(&bound.row.keys),
        areas: bound.row.areas.clone(),
        fixed: bound.row.fixed.map(fixed),
        lost: bound
            .lost
            .iter()
            .map(|lost| KeyLost {
                key: lost.key.to_string(),
                to: lost.to.clone(),
            })
            .collect(),
    });
    let skipped = overview.skipped.iter().map(|own| KeySkipped {
        operation: own.operation.clone(),
        why: own.why.clone(),
    });
    let report = KeyReport {
        path: shown(&overview.path),
        operations: operations.collect(),
        skipped: skipped.collect(),
        unreadable: overview.unreadable.clone(),
        kept: overview.kept.as_deref().map(shown),
    };
    Begun::Done(Box::new(AssetWork {
        keys: Some(Box::new(report)),
        ..AssetWork::default()
    }))
}

const fn fixed(why: Fixed) -> KeyFixed {
    match why {
        Fixed::Direction => KeyFixed::Direction,
        Fixed::Menu => KeyFixed::Menu,
        Fixed::Dialog => KeyFixed::Dialog,
    }
}

const fn fault(why: aoto_file::keys::KeyFault) -> KeyFault {
    use aoto_file::keys::KeyFault as Own;
    match why {
        Own::Unknown => KeyFault::Unknown,
        Own::Control => KeyFault::Control,
        Own::OptionWithCharacter => KeyFault::OptionWithCharacter,
        Own::ShiftWithSign => KeyFault::ShiftWithSign,
    }
}

/// 画面が言う理由。ファイルの失敗は、`file` が選ぶ。
pub(crate) fn reason(
    error: &KeyError,
    file: impl FnOnce(&aoto_file::FileError) -> Option<AppReason>,
) -> Option<AppReason> {
    Some(match error {
        KeyError::Taken { key, holders } => AppReason::KeyTaken {
            key: key.to_string(),
            holders: holders.iter().map(holder).collect(),
        },
        KeyError::Reserved { key } => AppReason::KeyReserved {
            key: key.to_string(),
        },
        KeyError::Fixed { operation, why } => AppReason::KeyIsFixed {
            operation: operation.clone(),
            why: fixed(*why),
        },
        KeyError::BadKey { text, why } => AppReason::BadKey {
            text: text.clone(),
            why: fault(*why),
        },
        KeyError::Setting { path, .. } => AppReason::KeysUnreadable { path: shown(path) },
        KeyError::NotOurs { path, .. } => AppReason::ForeignFile { path: shown(path) },
        KeyError::File(error) => return file(error),
        // 画面からは起こせない。
        KeyError::UnknownOperation { .. } | KeyError::NotAList { .. } => return None,
    })
}

fn holder(own: &Holder) -> KeyHolder {
    KeyHolder {
        operation: own.operation.clone(),
        label: own.label.clone(),
        area: own.area.clone(),
        fixed: own.fixed.map(fixed),
    }
}
