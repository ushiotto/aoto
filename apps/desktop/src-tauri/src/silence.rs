//! 画面が止めた音を、それより前に送ってあった依頼が、また出さないようにする。画面が替えた設定を、それより前に送ってあった依頼が、
//! 元に戻さないようにする。

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use aoto_app::Error;
use aoto_ipc::{AppSetting, SendTurn, Sounding};

/// 届いたあとは、前に送られたものを断るもの。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Mark {
    Stopped(Sounding),
    Set(AppSetting),
}

/// 画面が最後に止めた番号と、最後に設定を替えた番号。覚えるのは、いまの画面のものだけ。
#[derive(Default)]
pub struct Silence(Mutex<(String, BTreeMap<Mark, u64>)>);

impl Silence {
    /// 止める依頼か、設定を替える依頼が届いた。**`app` の錠を取る前に** 呼ぶ: 錠を待っているあいだに、先に送ってあった依頼が錠を取っても、
    /// もう遅いと分かる。
    pub fn heard(&self, turn: &SendTurn) {
        let stops = turn.stops.iter().copied().map(Mark::Stopped);
        let marks: Vec<Mark> = stops.chain(turn.sets.map(Mark::Set)).collect();
        if marks.is_empty() {
            return;
        }
        let mut own = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if own.0 != turn.page {
            *own = (turn.page.clone(), BTreeMap::new());
        }
        for mark in marks {
            let last = own.1.entry(mark).or_default();
            *last = turn.number.max(*last);
        }
    }

    /// あとから送られたものに、もう追い越されているか: 止めた音を出すものか、替えた設定を前のものにするもの。**`app` の錠の中で** 確かめる:
    /// 通れば、あとから送られたほうは、このあとで実行される。
    pub fn in_time(&self, turn: &SendTurn) -> Result<(), Error> {
        let own = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let late =
            |mark| own.0 == turn.page && own.1.get(&mark).is_some_and(|last| turn.number < *last);
        if turn.starts.map(Mark::Stopped).is_some_and(late) {
            return Err(Error::Silenced);
        }
        if turn.sets.map(Mark::Set).is_some_and(late) {
            return Err(Error::SettingOvertaken);
        }
        Ok(())
    }
}
