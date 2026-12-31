//! 開いたフォルダの中の、アセットの見え方 (あるか・長さが合うか)。

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use aoto_core::{asset_file_name, Identity};

use super::{check_one, once_each, AssetCheck, AssetFolder, Depth};
use crate::dir::{Dir, Look};
use crate::progress::Progress;
use crate::{quarantine, FileError, Files};

/// 開いたままの、アセットのフォルダ。あとからでも、開いたときのフォルダの中を見る: そのあいだに、プロジェクトの保存先が
/// 替わっても、フォルダの名前が変わっても、別のところを見て「ない」とは言わない。
#[derive(Debug)]
pub struct Looking(pub(super) Result<Option<Arc<Dir>>, FileError>);

impl AssetFolder {
    /// 中を見るために開く。見るのは、[`Looking`] に頼んだとき。
    #[must_use]
    pub fn look_inside(&self, files: &(impl Files + ?Sized)) -> Looking {
        Looking(self.open(files).map(|dir| dir.map(Arc::new)))
    }
}

impl Looking {
    /// 開けたか。
    #[must_use]
    pub const fn is_open(&self) -> bool {
        matches!(self.0, Ok(Some(_)))
    }

    /// 開いたフォルダ。
    pub(super) const fn dir(&self) -> Option<&Arc<Dir>> {
        match &self.0 {
            Ok(Some(dir)) => Some(dir),
            _ => None,
        }
    }

    /// `contents` の状態 ([`Depth::Quick`]: あるかと長さだけ) を、同じ順で返す。同じ中身は 1 度だけ見る。フォルダが
    /// 開けなかったら、1 つも見ない。
    #[must_use]
    pub fn check<'a>(
        &self,
        files: &(impl Files + ?Sized),
        contents: impl IntoIterator<Item = &'a Identity>,
    ) -> Vec<AssetCheck> {
        let progress = Progress::default();
        once_each(contents, |content| match &self.0 {
            Ok(Some(dir)) => {
                let part = progress.part(content.bytes());
                let check = check_one(files, dir, content, Depth::Quick, &part);
                check.unwrap_or(AssetCheck::Unreadable)
            }
            Ok(None) => AssetCheck::Missing,
            Err(_) => AssetCheck::Unreadable,
        })
    }

    /// `content` が、隔離に移してあるか。
    #[must_use]
    pub fn is_quarantined(&self, content: &Identity) -> bool {
        let Ok(Some(dir)) = &self.0 else {
            return false;
        };
        let name = OsString::from(asset_file_name(content));
        let batches = quarantine::batch_names(dir).unwrap_or_default();
        batches.iter().any(|batch| {
            let within = Path::new(batch).join(&name);
            matches!(dir.look(within.as_os_str()), Ok(Look::File(now)) if now.bytes() == content.bytes())
        })
    }
}
