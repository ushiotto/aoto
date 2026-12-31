//! 画面が止めた音を、それより前に送ってあった依頼が、また出さないようにする。

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use aoto_ipc::{SendTurn, Sounding};

/// 画面が、最後に止めた番号。覚えるのは、いまの画面のものだけ。
#[derive(Default)]
pub struct Silence(Mutex<(String, BTreeMap<Sounding, u64>)>);

impl Silence {
    /// 止める依頼が届いた。**`app` の錠を取る前に** 呼ぶ: 錠を待っているあいだに、先に送ってあった起動が錠を取っても、
    /// もう止めたと分かる。
    pub fn heard(&self, turn: &SendTurn) {
        if turn.stops.is_empty() {
            return;
        }
        let mut own = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if own.0 != turn.page {
            *own = (turn.page.clone(), BTreeMap::new());
        }
        for sound in &turn.stops {
            let last = own.1.entry(*sound).or_default();
            *last = turn.number.max(*last);
        }
    }

    /// 音を出す依頼が、もう止めた音のものか。**`app` の錠の中で** 確かめる: 通れば、止める依頼は、このあとで実行される。
    pub fn covers(&self, turn: &SendTurn) -> bool {
        let Some(sound) = turn.starts else {
            return false;
        };
        let own = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        own.0 == turn.page && own.1.get(&sound).is_some_and(|last| turn.number < *last)
    }
}
