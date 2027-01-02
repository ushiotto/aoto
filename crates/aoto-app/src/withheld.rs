//! まだ言ってはいけない答え。

use std::sync::Arc;

use aoto_ipc::{Looked, Numbered, OnScreen, Protection, View};

use crate::keeping::Leaving;
use crate::later::{Later, Looking};
use crate::recovery::Gate;

/// [`crate::App::execute_apart`] の答え。通った編集が、落ちても戻ると決まるまで、取り出せない ([`Withheld::wait`])。
///
/// 待つのは、保存してから最初の編集と、その記録を書き終える前に続いた編集、それに、結果を尋ねる依頼 (`job-status` など) だけ。
/// 読むだけの依頼は待たないので、**ほかの者には、まだ答えていない編集が見えることがある**。そこで落ちれば、その編集はなくなる:
/// 頼んだ者は「通った」と聞いていないので、言ったことは破れていない。
#[must_use = "アプリの錠を放してから、wait する"]
pub struct Withheld<T> {
    value: T,
    gate: Option<Arc<Gate>>,
    /// 錠を放してからする仕上げ。
    later: Option<Later>,
    /// 前の行き先のフォルダ。閉じるのも、錠を放してから。
    leaving: Vec<Leaving>,
}

/// 錠を放してから決まるものが載っている答え: 守りの状態と、音声ファイルの状態など ([`Looked`])。
pub trait Shielded {
    /// 守りの状態を、答えるときのものにする。
    fn shield(&mut self, protection: Protection);

    /// 載っているプロジェクト。答えが断りなら `None`。
    fn project(&self) -> Option<&OnScreen>;

    /// 錠を放してから分かったものを入れる。
    fn fill(&mut self, looked: Looked);

    /// 音声ファイルを見終わるのを待たずに渡す ([`crate::Sight::after`])。画面に渡さない表示では、何も言うところがない。
    fn still_looking(&mut self, _after: u64) {}
}

impl Shielded for View {
    fn shield(&mut self, protection: Protection) {
        self.protection = protection;
    }

    fn project(&self) -> Option<&OnScreen> {
        Some(&self.project)
    }

    fn fill(&mut self, looked: Looked) {
        Self::fill(self, looked);
    }
}

impl Shielded for Numbered {
    fn shield(&mut self, protection: Protection) {
        *self.protection_mut() = protection;
    }

    fn project(&self) -> Option<&OnScreen> {
        Some(&self.project)
    }

    fn fill(&mut self, looked: Looked) {
        Self::fill(self, looked);
    }

    fn still_looking(&mut self, after: u64) {
        Self::still_looking(self, after);
    }
}

impl<T: Shielded, E> Shielded for Result<T, E> {
    fn shield(&mut self, protection: Protection) {
        if let Ok(value) = self {
            value.shield(protection);
        }
    }

    fn project(&self) -> Option<&OnScreen> {
        self.as_ref().ok()?.project()
    }

    fn fill(&mut self, looked: Looked) {
        if let Ok(value) = self {
            value.fill(looked);
        }
    }

    fn still_looking(&mut self, after: u64) {
        if let Ok(value) = self {
            value.still_looking(after);
        }
    }
}

impl<T: Shielded + Clone, E> Withheld<Result<T, E>> {
    /// 通った答えを、頼んだ者のほかにも言うためのもの。言ってよくなるのは、同じとき (落ちても戻ると決まってから)。音声ファイルを見るのは、
    /// 2 つで 1 度だけ。頼んだ者だけの絵は、載せない。
    pub fn for_others(&self) -> Option<Withheld<T>> {
        let value = self.value.as_ref().ok()?.clone();
        let look = self.later.as_ref().and_then(|later| later.look.clone());
        Some(Withheld {
            value,
            gate: self.gate.clone(),
            later: Some(Later {
                look,
                picture: None,
            }),
            leaving: Vec::new(),
        })
    }
}

impl<T: Shielded> Withheld<T> {
    pub(crate) const fn new(
        value: T,
        gate: Option<Arc<Gate>>,
        later: Option<Later>,
        leaving: Vec<Leaving>,
    ) -> Self {
        Self {
            value,
            gate,
            later,
            leaving,
        }
    }

    /// 言ってよくなるまで待って、取り出す。守りの状態は、待ったあとのもの。
    ///
    /// **アプリの錠を放してから呼ぶ。** 持ったままだと、書き終えたと伝えられず、終わらない。
    #[must_use]
    pub fn wait(mut self) -> T {
        // 見るのは、待ったあと: 答えより古いものを見せない。
        if let Some(gate) = self.gate.take() {
            self.value.shield(gate.wait());
        }
        self.finished()
    }

    /// [`Withheld::wait`] と同じだけ待って取り出す。ただし、音声ファイルは見ず、見ることを切り離して返す: 答えないドライブに、答えを
    /// 待たせない。見えたものは [`Shielded::fill`] で入れる。アプリの錠を放してから呼ぶのも、同じ。
    pub fn apart(mut self) -> (T, Looking) {
        if let Some(gate) = self.gate.take() {
            self.value.shield(gate.wait());
        }
        let look = self.later.as_mut().and_then(|later| later.look.take());
        let look = look.zip(self.value.project().map(OnScreen::shared));
        let leaving = std::mem::take(&mut self.leaving);
        // 残るのは、絵を描くことだけ。頼んだのが絵でなければ、何もない。
        let later = self.later.take_if(|later| later.picture.is_some());
        let mut value = self.value;
        let drawn = later.zip(value.project());
        if let Some(drawn) = drawn.map(|(later, project)| later.done(project)) {
            value.fill(drawn);
        }
        (value, Looking { look, leaving })
    }

    /// 音声ファイルを見ずに取り出すようにする: 答えを受け取る者が、ファイルの状態を読まないとき (画面の、波形の絵)。
    pub fn without_look(mut self) -> Self {
        if let Some(later) = &mut self.later {
            later.look = None;
        }
        self
    }

    /// 仕上げをして、取り出す。
    fn finished(self) -> T {
        let mut value = self.value;
        let looked = self.later.zip(value.project());
        let looked = looked.map(|(later, project)| later.done(project));
        if let Some(looked) = looked {
            value.fill(looked);
        }
        value
    }

    #[cfg(test)]
    pub(crate) const fn later(&self) -> Option<&Later> {
        self.later.as_ref()
    }

    /// 待たずに取り出せるか。
    #[cfg(test)]
    pub(crate) fn is_ready(&self) -> bool {
        self.gate.as_ref().is_none_or(|gate| gate.is_open())
    }

    /// 頼んだ者への答えではなく、だれも結果を待っていない変化 (割り当てたつまみ) の知らせとして取り出す。書き終えるのは
    /// 待たないが、音声ファイルは見るので、これも、アプリの錠を放してから呼ぶ。
    #[must_use]
    pub fn as_news(self) -> T {
        self.finished()
    }

    /// 錠を持っているうちに、しておくことをする (番号を付ける、始まった仕事を覚える)。中身を、だれかに言う場所ではない。
    pub fn map<U: Shielded>(self, change: impl FnOnce(T) -> U) -> Withheld<U> {
        Withheld {
            value: change(self.value),
            gate: self.gate,
            later: self.later,
            leaving: self.leaving,
        }
    }
}
