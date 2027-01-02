//! アプリの持つディスク。アプリは錠の中にいるので、そのままでは何も開けない。
//!
//! 利用者のドライブは、答えないことがある。錠の中で触れば、演奏も編集も、そこで一緒に止まる (#523)。だから、渡せるのは 2 とおりだけ:
//!
//! - [`Drive::lent`] は、仕事や、答えの仕上げに持たせる。触るのは、錠の外。
//! - [`Drive::here`] は、答えを待たせてよい依頼 ([`crate::App::execute`]) のあいだだけ。ファイルモードの CLI と、進める先のないアプリのもの:
//!   止まって困る者が、ほかにいない。アプリ本体 ([`crate::App::execute_apart`]) では、いつも `None`。

use std::sync::Arc;

use crate::jobs::Disk;

pub(crate) struct Drive {
    files: Disk,
    /// いまの依頼が、ここで触ってよいか。
    here: bool,
}

impl Drive {
    /// 依頼を受ける前 (作っているあいだ) は、まだ誰も錠を待っていない。
    pub(crate) const fn new(files: Disk) -> Self {
        Self { files, here: true }
    }

    /// 依頼を 1 つ始める。`at_once` なら、答えを待たせてよい。次の依頼まで変わらない。
    pub(crate) const fn asked(&mut self, at_once: bool) {
        self.here = at_once;
    }

    /// 錠の外で使うもの。
    pub(crate) fn lent(&self) -> Disk {
        Arc::clone(&self.files)
    }

    pub(crate) const fn here(&self) -> Option<&Disk> {
        if self.here {
            Some(&self.files)
        } else {
            None
        }
    }
}
