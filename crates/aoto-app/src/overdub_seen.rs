//! 重ねて録っているあいだ、弾いたノートを、鍵を離したときから画面に見せる。
//!
//! - **置くところは、置くときと同じ道で決める** ([`Noting::written_alone`](crate::noting::Noting::written_alone))。1 つの鍵の行き先は、
//!   ほかの鍵にはよらないので、離した鍵だけを見る: 弾いた数が増えても、重くならない。
//! - **見回りのたびに見るのは、離した鍵の数と、文書が替わったかだけ。** 何もなければ、何も送らない。
//! - 縮めたクリップや、入りきらなくなったところでは、前に見せたものが変わる。そのときだけ、置くもの全体を決め直して、すべてを送る。

use std::collections::BTreeSet;

use aoto_core::{Beats, NewNote, Revision};
use aoto_ipc::OverdubChange;

use crate::App;

/// 画面に知らせたもの。
#[derive(Debug, Default)]
pub(crate) struct Seen {
    /// どの録音か ([`Live::number`](crate::note_recording::Live::number))。
    of: Option<u32>,
    /// 知らせた鍵の数 (離した順)。
    keys: usize,
    /// 知らせたノートの数。
    notes: usize,
    /// 決めたときの、文書の revision と、クリップの長さ。
    revision: Option<Revision>,
    length: Beats,
    number: u32,
}

impl App {
    /// 重ねて録っているクリップに入るもののうち、前に知らせてから、鍵を離したもの。なければ `None`。`whole` なら (画面が開き直した、
    /// 知らせを取りこぼした)、すべて。
    pub fn overdub_change(&mut self, whole: bool) -> Option<OverdubChange> {
        let live = self.notes.live.as_ref()?;
        let session = self.document.session();
        let into = live.into.filter(|_| live.document == self.document.id())?;
        let seen = &mut self.notes.seen;
        if seen.of != Some(live.number) {
            *seen = Seen {
                of: Some(live.number),
                ..Seen::default()
            };
        }
        let new = live.own.let_go_since(seen.keys);
        let revision = Some(session.revision());
        if new.is_empty() && !whole && seen.revision == revision {
            return None;
        }
        let project = session.project();
        let clip = project.clip_wherever(into)?;
        let length = Beats::from_f64(clip.length_beats).unwrap_or(Beats::ZERO);
        let moved = seen.notes > 0 && seen.length != length;
        (seen.revision, seen.length) = (revision, length);
        let added = new.iter();
        let added = added.flat_map(|press| live.own.written_alone(*press, length, live.quantize));
        let added: Vec<NewNote> = added.collect();
        seen.keys += new.len();
        let full = seen.notes + added.len() > live.room(project).0;
        let whole = whole || seen.number == 0 || moved || full;
        let notes = if whole {
            let gone: BTreeSet<usize> = live.own.let_go_since(0).iter().copied().collect();
            let placing = live.noted(project);
            let notes = placing.noted.notes.into_iter().zip(placing.of);
            let notes = notes.filter(|(_, of)| gone.contains(&of.press));
            notes.map(|(note, _)| note).collect()
        } else {
            added
        };
        // 見せるものが、まだない。
        if notes.is_empty() && (seen.number == 0 || !whole) {
            return None;
        }
        seen.notes = if whole { 0 } else { seen.notes } + notes.len();
        seen.number = seen.number.saturating_add(1);
        Some(OverdubChange {
            document: live.document,
            take: live.take.clone(),
            clip: into,
            number: seen.number,
            whole,
            notes,
        })
    }
}
