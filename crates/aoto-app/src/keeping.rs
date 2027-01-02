//! いまの文書の、音声ファイルのフォルダを開いたまま持つもの ([`Keeping`])。開き直して比べるのは、アプリの錠の外 ([`crate::later`])。

use std::sync::{Arc, Weak};

use aoto_file::assets::{Kept, Seen};
use aoto_file::{AssetFolder, Files};

use crate::jobs::{AssetsOf, Disk, Prepared};
use crate::placing::Settled;

/// 文書の行き先と、そのフォルダ。
#[derive(Clone)]
pub(crate) struct Shared {
    of: Arc<AssetsOf>,
    kept: Arc<Kept>,
}

impl Shared {
    /// 開き直して、いま持っているものと比べる ([`Kept::look`])。
    pub(crate) fn look(&self, files: &(impl Files + ?Sized)) -> Arc<Seen> {
        self.kept.look(files, || self.of.find(files))
    }

    /// [`Shared::look`] の、アプリの錠の中から待たないもの ([`Kept::look_now`])。
    pub(crate) fn look_now(&self, files: &(impl Files + ?Sized)) {
        self.kept.look_now(files, || self.of.find(files));
    }

    pub(crate) fn kept(&self) -> &Kept {
        &self.kept
    }

    pub(crate) fn to_kept(&self) -> Weak<Kept> {
        Arc::downgrade(&self.kept)
    }

    pub(crate) fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.kept, &other.kept)
    }
}

/// いまの文書のもの。
pub(crate) struct Keeping(Shared);

impl Keeping {
    pub(crate) fn new(of: AssetsOf) -> Self {
        Self(Shared {
            of: Arc::new(of),
            kept: Arc::default(),
        })
    }

    pub(crate) fn of(&self) -> &AssetsOf {
        &self.0.of
    }

    pub(crate) fn shared(&self) -> Shared {
        self.0.clone()
    }

    /// 文書が、別の行き先に移った。返したものは、アプリの錠を放してから手放す。
    pub(crate) fn part(self) -> Leaving {
        self.0.kept.leave();
        Leaving::Folder(Parting(self.0))
    }
}

/// これから押さえるフォルダ。手放すときに、開いて押さえる。
pub(crate) struct Holding(Shared, Disk);

impl Holding {
    pub(crate) const fn new(shared: Shared, files: Disk) -> Self {
        Self(shared, files)
    }
}

impl Drop for Holding {
    fn drop(&mut self) {
        self.0.look(&*self.1);
    }
}

/// アプリの錠を放してから手放すもの: 手放すときに、利用者のドライブに触る。[`crate::Withheld`] が運ぶ。
#[expect(dead_code, reason = "中身は、手放すためだけに持つ")]
pub(crate) enum Leaving {
    Folder(Parting),
    /// 別の場所への保存のために、錠を取る前に開いたフォルダ。断った保存でも、ここで閉じる。
    Opened(Arc<AssetFolder>),
    /// 新しい行き先のフォルダ。まだ開いていない。
    Hold(Holding),
    /// 確定しなかった仕事の、準備したもの。書きかけが消える。
    Prepared(Box<Prepared>),
    /// 仕事が置いた音。残さないものが消える。
    Sounds(Box<Settled>),
}

/// 移ったあとの、前の行き先のもの。手放すと、押さえを外して、フォルダを閉じる: 答えないドライブでは返らないことがあるので、
/// アプリの錠の外で ([`Leaving`])。
pub(crate) struct Parting(Shared);

impl Drop for Parting {
    fn drop(&mut self) {
        self.0.kept.let_go();
    }
}
