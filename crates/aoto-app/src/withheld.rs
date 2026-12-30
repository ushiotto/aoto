//! まだ言ってはいけない答え。

use std::sync::Arc;

use aoto_ipc::{Numbered, Protection, View};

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
}

/// 守りの状態が載っている答え。
pub trait Shielded {
    /// 守りの状態を、答えるときのものにする。
    fn shield(&mut self, protection: Protection);
}

impl Shielded for View {
    fn shield(&mut self, protection: Protection) {
        self.protection = protection;
    }
}

impl Shielded for Numbered {
    fn shield(&mut self, protection: Protection) {
        *self.protection_mut() = protection;
    }
}

impl<T: Shielded, E> Shielded for Result<T, E> {
    fn shield(&mut self, protection: Protection) {
        if let Ok(value) = self {
            value.shield(protection);
        }
    }
}

impl<T: Shielded> Withheld<T> {
    pub(crate) const fn new(value: T, gate: Option<Arc<Gate>>) -> Self {
        Self { value, gate }
    }

    /// 言ってよくなるまで待って、取り出す。守りの状態は、待ったあとのもの。
    ///
    /// **アプリの錠を放してから呼ぶ。** 持ったままだと、書き終えたと伝えられず、終わらない。
    #[must_use]
    pub fn wait(self) -> T {
        let mut value = self.value;
        if let Some(gate) = self.gate {
            value.shield(gate.wait());
        }
        value
    }

    /// 待たずに取り出せるか。
    #[cfg(test)]
    pub(crate) fn is_ready(&self) -> bool {
        self.gate.as_ref().is_none_or(|gate| gate.is_open())
    }

    /// 頼んだ者への答えではなく、だれも結果を待っていない変化 (割り当てたつまみ) の知らせとして取り出す。待たない。
    #[must_use]
    pub fn as_news(self) -> T {
        self.value
    }

    /// 錠を持っているうちに、しておくことをする (番号を付ける、始まった仕事を覚える)。中身を、だれかに言う場所ではない。
    pub fn map<U: Shielded>(self, change: impl FnOnce(T) -> U) -> Withheld<U> {
        Withheld {
            value: change(self.value),
            gate: self.gate,
        }
    }
}
