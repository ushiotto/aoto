//! 準備したものの確定 ([`Ready`]) と、確定したものの取り消し ([`Placed`])。

use std::collections::BTreeSet;
use std::ffi::OsString;

use aoto_core::{asset_file_name, Identity};

use super::held::Held;
use super::writing::{Act, Piece, Writing};
use super::{AssetError, AssetFolder, LeftFile};
use crate::dir::Dir;
use crate::temporary::Sealed;
use crate::{removal, FileError, Files};

/// 写し終えて、中身の名前を付けるばかりになったファイル。フォルダの排他と、押さえも持っている。
///
/// 名前を付けるのは [`Ready::commit`] だけで、これを使い切る (2 度は確定できない)。確定せずに手放すと、
/// 書きかけは消える。
#[must_use]
pub struct Ready<F: Files> {
    // 手放す順: 書きかけ、排他、押さえ。
    pub(super) writing: Option<Writing<F>>,
    pub(super) pieces: Vec<Piece>,
    pub(super) left: Vec<LeftFile>,
    pub(super) asked: BTreeSet<Identity>,
    pub(super) held: Held,
}

impl<F: Files> Ready<F> {
    /// `contents` が、どれも準備したものに入っているか (写せなかったと分かっているものも含む)。
    #[must_use]
    pub fn covers(&self, contents: &BTreeSet<Identity>) -> bool {
        contents.is_subset(&self.asked)
    }

    /// 写せなかったもの。
    #[must_use]
    pub fn left(&self) -> &[LeftFile] {
        &self.left
    }

    /// 書きかけに、中身の名前を付ける。返すのは、写せなかったもの。
    ///
    /// 短い: 中身は読まない・書かない。ファイル 1 つにつき、確かめる 1 回と rename 1 回、最後にフォルダの書き出しが 1 回。
    ///
    /// `folder` は、**いま**参照を足す文書のフォルダ。写した先と違えば (別の場所に保存した、フォルダが動かされた)、断る。
    ///
    /// # Errors
    ///
    /// 写した先が `folder` でないとき ([`AssetError::FolderChanged`])、行き先にあったものが準備のときから変わったとき
    /// ([`AssetError::DestinationChanged`])。どちらも、何も名前を付けていない。名前を付けられない・書き出せないとき
    /// (付けた名前は取り下げる。それもできなければ、どこからも使われていない完全なファイルとして残りうる)。
    pub fn commit(self, folder: &AssetFolder) -> Result<Vec<LeftFile>, FileError> {
        self.place(folder).map(|mut placed| placed.keep())
    }

    /// [`Ready::commit`] と同じく名前を付けるが、参照を足すまでは、仮のもの: [`Placed::keep`] せずに手放すと、取り下げる。
    ///
    /// # Errors
    ///
    /// [`Ready::commit`] と同じ。
    pub fn place(self, folder: &AssetFolder) -> Result<Placed<F>, FileError> {
        let (placed, done) = self.lay(folder);
        done.map(|()| placed)
    }

    /// [`Ready::place`] と同じ。ただし、途中で失敗しても、そこまでに名前を付けたものを返す: 取り下げてよいかを、呼び手が決める。
    pub fn lay(self, folder: &AssetFolder) -> (Placed<F>, Result<(), FileError>) {
        let Self {
            writing,
            pieces,
            left,
            asked: _,
            held,
        } = self;
        let mut placed = Placed {
            put: Vec::new(),
            writing,
            left,
            held,
        };
        let done = placed.fill(&pieces, folder);
        (placed, done)
    }
}

/// 中身の名前を付けたが、まだどこからも使われていないファイル。フォルダの排他も、押さえも、持ったまま。
///
/// [`Placed::keep`] すれば残る。手放せば、**この手が付けた名前だけ**を取り下げる: もとからあったファイル (ほかの文書と
/// 分け合っているもの) は、そのまま使うので、ここには入らない。
#[must_use]
pub struct Placed<F: Files> {
    /// 名前を付けたもの。
    put: Vec<(Identity, Sealed)>,
    // 手放す順: 名前 (`Drop`)、書きかけと排他、押さえ。
    writing: Option<Writing<F>>,
    left: Vec<LeftFile>,
    held: Held,
}

impl<F: Files> Placed<F> {
    /// 仕事の押さえ。文書が引き継ぐ ([`super::Kept::take_over`])。
    pub fn take_held(&mut self) -> Held {
        std::mem::take(&mut self.held)
    }

    /// 書きかけ `pieces` に、中身の名前を付ける。
    fn fill(&mut self, pieces: &[Piece], folder: &AssetFolder) -> Result<(), FileError> {
        let Some(writing) = &mut self.writing else {
            return Ok(());
        };
        belongs(&writing.files, folder, writing.dir())?;
        let acts = pieces.iter().map(|piece| writing.recheck(piece));
        let acts = acts.collect::<Result<Vec<Act>, FileError>>()?;
        for (piece, act) in pieces.iter().zip(acts) {
            // 失敗したら、ここまでに付けた名前は、これを手放すときに取り下げる。
            writing.place(piece, act)?;
            if let Some(sealed) = piece.sealed.clone().filter(|_| act != Act::Use) {
                self.put.push((piece.content, sealed));
            }
        }
        if pieces.iter().any(|piece| piece.sealed.is_some()) {
            let synced = writing.files.sync_dir(writing.place.dir());
            synced.map_err(FileError::io(writing.place.dir().path()))?;
        }
        Ok(())
    }

    /// 取り下げずに残すものを決める: `named` は、もう誰かが指しているので、手放しても消さない。返すのは、手放すと消すもの。
    pub fn spare(&mut self, named: &BTreeSet<Identity>) -> BTreeSet<Identity> {
        self.put.retain(|(content, _)| !named.contains(content));
        self.put.iter().map(|(content, _)| *content).collect()
    }

    /// 残す。参照を足したあとに呼ぶ。返すのは、写せなかったもの。フォルダの排他と押さえは、手放すまで持っている。
    pub fn keep(&mut self) -> Vec<LeftFile> {
        self.put.clear();
        self.take_left()
    }

    /// 写せなかったものを、取り出す。
    pub fn take_left(&mut self) -> Vec<LeftFile> {
        std::mem::take(&mut self.left)
    }

    /// 残すと決めていないものを、いま取り下げる。フォルダの排他は、手放すまで持っている。
    pub fn take_back(&mut self) {
        let Some(writing) = &self.writing else { return };
        for (content, sealed) in std::mem::take(&mut self.put) {
            let name = OsString::from(asset_file_name(&content));
            // 消せなければ、どこからも使われていない、完全なファイルとして残る (`asset-unused` に出る)。
            let _ = removal::taken_back(&writing.files, writing.dir(), &name, &sealed);
        }
    }
}

impl<F: Files> Drop for Placed<F> {
    fn drop(&mut self) {
        self.take_back();
    }
}

/// `dir` が、いまの `folder` か。
pub(super) fn belongs(
    files: &(impl Files + ?Sized),
    folder: &AssetFolder,
    dir: &Dir,
) -> Result<(), FileError> {
    if folder.is_at(files, dir) {
        return Ok(());
    }
    Err(AssetError::FolderChanged {
        path: folder.path(),
    }
    .into())
}
