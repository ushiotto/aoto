//! 守りの状態の見張り。

use crate::App;
use aoto_ipc::{Protection, ProtectionChange};

#[cfg(doc)]
use aoto_ipc::View;

/// 守りの状態の見張り。前に知らせたものから変わったときだけ、知らせるものを返す (同じ状態を、時間ごとに知らせない)。
#[derive(Debug)]
pub struct ProtectionWatch {
    told: Protection,
}

impl ProtectionWatch {
    /// 画面も CLI も、書き留めていると思っているところから始まる。
    pub const START: Self = Self {
        told: Protection::Protected,
    };

    /// 書き留めた編集をディスクへ書き出し ([`App::flush`])、守りの状態が変わっていれば、それを返す。
    /// アプリ本体が時間を決めて呼び、返ったものを画面に知らせる。
    ///
    /// この書き出しで変わったのなら、前に知らせたものと同じでも知らせる: そのあいだの依頼の答え ([`View::protection`]) が、
    /// 画面に別の状態を見せている。
    pub fn flush(&mut self, app: &mut App) -> Option<ProtectionChange> {
        let shown = app.protection();
        app.flush();
        let protection = app.protection();
        if protection == shown && protection == self.told {
            return None;
        }
        self.told = protection.clone();
        Some(ProtectionChange {
            document: app.document.id(),
            sequence: app.sequence,
            protection,
        })
    }
}
