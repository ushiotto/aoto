//! Undo / Redo の履歴。プロジェクトの写しではなく、「何がどう変わったか」([`Change`]) を持つ。
//!
//! # 変更 ([`Change`])
//!
//! 編集コマンドは、まず [`crate::Project::plan`] で「変更の並び」になり、それを [`Change::apply`] が適用する。
//! 取り消すときは、同じ並びを逆順に、逆向き ([`Direction::Back`]) で適用する。やり直すときは、もう一度前向きに適用する。
//! 最初の適用とやり直しが同じ関数を通るので、やり直した結果は最初の結果と 1 ビットも違わない
//! (作ったものの ID も、変更の中に入っている)。
//!
//! 変更は、適用する前に「いまの状態が、この変更の前提どおりか」を確かめる。合わなければ、何も変えずに断る
//! ([`CommandError::BrokenHistory`])。コマンドが作った履歴では起きない。ファイルから読んだ履歴は、
//! 開くときに端から端まで適用して確かめる ([`History::validate`])。
//!
//! # 履歴の位置 ([`Position`])
//!
//! 履歴の中の状態 1 つ 1 つに、別々の番号が付く。編集のたびに新しい番号ができ、Undo / Redo は前後の番号へ動く。
//! 「保存したときの位置」と「いまの位置」が同じなら、保存してから何も変わっていない。
//! revision からは決まらない (revision は Undo / Redo でも増える)。
//!
//! # 何も変えない編集
//!
//! 段に残すのは、前と後が (小数はビットまで) 違う変更だけ ([`Change::changes_nothing`])。1 つも残らない編集 (いまと同じ値の設定、
//! 0 拍の移動、行って戻ったバッチ) は、通るが、履歴に触らない: 段も、位置も、Redo も、そのまま。どのコマンドかは見ない。
//! 違う合言葉か、合言葉のないものなら、続いていたジェスチャーは終わる。
//!
//! ジェスチャーでまとめて、はじめの値に戻った段は、残る: 続きが、その段にまとまる。
//!
//! # 大きさの上限 ([`HISTORY_BYTE_BUDGET`])
//!
//! 編集のたびに、履歴の大きさ ([`History::bytes`]) が上限に収まるまで、いちばん古い変更から捨てる。
//! 直前の編集 1 つは、それだけで上限を超えていても残す (いま行った編集は必ず取り消せる)。
//!
//! まとめて実行した段が同じものに 2 度触ったら、段が持つのは前と後の違いだけ ([`crate::difference`])。だから 1 段の大きさは、
//! コマンドの数ではなく、前と後にあるものの数と中身で決まる。
//!
//! # ジェスチャー
//!
//! つまみを動かしているあいだの細かい編集は、呼ぶ側が同じ合言葉 (gesture) を付けて送る。
//! 直前の段が同じ合言葉で作られていて、次の条件をすべて満たすときだけ、新しい段を作らずに 1 つにまとめる
//! (Undo 1 回で、動かす前に戻る)。
//!
//! - 直前の段も今回の編集も、変更が **ちょうど 1 つ** で、どちらも値の書き換え
//!   (テンポ、トラックの名前、デバイスのパラメータ、バイパス、ストリップとマスターの値、出力の先、センドの値、クリップの長さ、ノートの値、曲の配置の場所)。
//! - 2 つの変更の宛先 (どのトラック・デバイス・クリップ・ノートか) が同じ。
//! - 2 つの変更が書き換えた **パラメータが同じ**。デバイスのパラメータは、変更そのものが名前
//!   ([`crate::ParamId`]) を持つ: 同じデバイスでも Cutoff と Resonance は別。ノートは位置 (高さ・開始) と長さと強さが別
//!   ([`Change::touched`]。値を変えなかったノートの変更は、どれとも合う)。
//! - 直前の変更の「あとの値」と、今回の変更の「まえの値」が、ビットまで同じ。
//!
//! まとめた段は「まえの値は直前の変更のもの、あとの値は今回の変更のもの」の変更 1 つになる ([`Change::followed_by`])。
//! 変更が 1 つで宛先もパラメータも同じなので、これは「直前の段のあとに今回の編集を適用したもの」とちょうど同じ働きをする。
//!
//! 変更が 2 つ以上あるバッチがまとまるのは、1 つの場合だけ: 直前の段も今回のバッチも、**互いに違うつまみ** ([`Dial`]:
//! デバイスのパラメータ、ストリップ、センドの量、マスター) の書き換えだけで、直前の段のつまみが、今回のバッチにすべて入っているとき
//! (EQ のハンドルは、周波数とゲインを一緒に変える。MIDI のつまみを 2 つ同時に回すと、2 つを 1 つのバッチで送る。途中で 1 つ増えても
//! よい)。つまみごとに、上の決まりでまとめる。違うつまみの書き換えは順番によらないので、まとめても働きは変わらない。
//!
//! それ以外 (ほかの変更が 2 つ以上あるバッチ、足す・消す・入れ替える編集、はみ出すノートを消すクリップの長さの変更、
//! 別のパラメータ) は、まとめずに新しい段にする: まとめないのは、いつでも安全。
//! 合言葉は続いたままなので、そのあとの同じパラメータの編集は、新しい段にまとまる。
//!
//! ジェスチャーは、合言葉のない編集か、別の合言葉の編集か、Undo / Redo で終わる。再生のコマンドでは終わらない。
//! アプリの「保存」は、保存した状態の上にあとの編集をまとめないよう、自分で終える ([`crate::Session::end_gesture_with`])。
//! 続いているジェスチャーの合言葉は、ファイルにも入る: ファイルを 1 コマンドずつ編集する CLI は、
//! 起動のたびに別のプロセスになるが、同じ合言葉を付ければ、起動中のアプリと同じようにまとまる (そういう決まり)。
//!
//! # つまみの動きを書いた線 ([`Grouping::Since`])
//!
//! つまみの動きを書いた線は、触り始めた位置からあとの、**そのつまみの**書き換えと合わせて、1 段にする: 1 度触ったことは、合言葉が
//! あってもなくても、あいだにほかの手やだれかの線の書き換えがはさまっていても、Undo 1 回で、値も線も触る前に戻る。はさまっていた
//! ものは、自分の段のまま、その前に残る (値の書き換えと、ほかのつまみや線の書き換えは、どちらを先にしても同じ結果になる)。
//!
//! マクロで回したつまみなら、マクロの位置 ([`Change::MacroValue`]) も一緒に集める ([`crate::Session::draw`])。ラックの表を変えた段
//! ([`Change::Racks`]) があれば、値も位置も、そこまで: 表は、そのときの位置ごと覚えているので、位置だけを越えさせると、Undo が古い位置を戻す。

mod dials;
mod ids;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::assets::AssetSource;
use crate::change::{apply_all, Change, Direction, Places, Reshaped};
use crate::command::{CommandError, Supply};
use crate::ids::{ClipId, NoteId, MAX_COUNTER};
use crate::project::{Clip, Project, Track};
pub(crate) use dials::Dial;
use dials::{condensed, dial_of, dials, earliest, in_note_order};
use ids::Ids;

/// 履歴 (Undo と Redo を合わせたもの) の大きさの上限 (バイト)。[`History::bytes`] で数える。
///
/// 16 MiB。ノート 1 つの編集は 100 バイトほどなので、ふつうの編集なら 10 万回ぶんを超える。
/// 4096 ノートのクリップを丸ごと消す編集 (130 KiB ほど) でも、100 回ぶんは残る。
pub const HISTORY_BYTE_BUDGET: usize = 16 * 1024 * 1024;

/// ジェスチャーの合言葉の長さの上限 (バイト)。
pub const MAX_GESTURE_BYTES: usize = 64;

/// 履歴の中の、状態 1 つの番号。同じ番号なら、同じ状態 (同じプロジェクトの中身)。
///
/// 編集のたびに新しい番号ができる。Undo / Redo は、前後の番号へ動く。保存される。
/// 外からは、大小に意味はない (比べられるのは、同じかどうかだけ)。履歴の中では、あとの段ほど大きい。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Position(u64);

/// 履歴の 1 段。Undo 1 回で取り消される変更のまとまり (コマンド 1 つ、バッチ 1 つ、ジェスチャー 1 つ)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    /// この変更を適用したあとの状態の位置。
    position: Position,
    changes: Vec<Change>,
}

impl Entry {
    fn bytes(&self) -> usize {
        size_of::<Self>() + self.changes.iter().map(Change::bytes).sum::<usize>()
    }

    /// この段のすぐあとに `changes` を適用したのと同じ働きをする、変更の並び。まとめられるときだけ `Some`:
    ///
    /// - どちらも変更がちょうど 1 つで、それが 1 つにできる ([`Change::followed_by`])。
    /// - どちらも、互いに違うつまみ ([`Dial`]) の書き換えだけの並びで、この段のつまみが `changes` にすべて入っていて、
    ///   つまみごとに 1 つにできる。`changes` にだけあるつまみは、そのまま足す。
    /// - どちらも、同じノートの書き換えが、同じ並び (クリップの並びの順) で続き、1 つずつ 1 つにできる (選んだノートを矢印で動かす)。
    ///
    /// `changes` にだけある、何も変えない変更は、数えない: この段に残さなかったものかもしれない。
    fn followed_by(&self, changes: &[Change]) -> Option<Vec<Change>> {
        if let ([mine], [next]) = (self.changes.as_slice(), changes) {
            return Some(vec![mine.followed_by(next)?]);
        }
        if in_note_order(&self.changes) && in_note_order(changes) {
            let mut mine = self.changes.iter().peekable();
            let mut merged = Vec::with_capacity(changes.len());
            for next in changes {
                match mine.next_if(|own| own.note_number() == next.note_number()) {
                    Some(own) => merged.push(own.followed_by(next)?),
                    None if next.changes_nothing() => {}
                    None => return None,
                }
            }
            return mine.next().is_none().then_some(merged);
        }
        let mut mine: HashMap<_, _> = dials(&self.changes)?.into_iter().collect();
        let merged =
            dials(changes)?
                .into_iter()
                .filter_map(|(dial, next)| match mine.remove(&dial) {
                    Some(before) => Some(before.followed_by(next)),
                    None => (!next.changes_nothing()).then(|| Some(next.clone())),
                });
        let merged: Option<Vec<Change>> = merged.collect();
        merged.filter(|_| mine.is_empty())
    }

    /// つまみの値と、線の書き換えだけか。
    fn is_of_dials(&self) -> bool {
        let mut changes = self.changes.iter();
        changes.all(|own| {
            matches!(own, Change::Envelope { .. } | Change::SongLine { .. })
                || dial_of(own).is_some()
        })
    }
}

/// 新しい編集を、前の段にまとめる決まり。
#[derive(Debug, Clone, Copy)]
pub(crate) enum Grouping<'a> {
    /// 合言葉 ([`crate::history`] の「ジェスチャー」)。
    Gesture(Option<&'a str>),
    /// どのつまみも、その位置よりあとの書き換えと、合わせて 1 段にする。
    Since(&'a [(Dial, Position)]),
}

/// Undo / Redo の履歴。[`crate::Session`] が 1 つ持つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "Stored")]
pub(crate) struct History {
    /// いちばん古い変更 (`undo` の先頭) を取り消したあとの状態の位置。
    base: Position,
    /// 取り消せる変更 (古い順)。
    undo: VecDeque<Entry>,
    /// やり直せる変更 (最後に取り消したものが末尾)。
    redo: Vec<Entry>,
    /// 次に付ける位置の番号。
    next_position: u64,
    /// 続いているジェスチャーの合言葉。`undo` の末尾の段が、このジェスチャーで作られた。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gesture: Option<String>,
    /// `undo` と `redo` の大きさの合計。保存しない (読んだときに数え直す)。
    #[serde(skip)]
    bytes: usize,
}

/// ファイルの中の [`History`] (大きさの合計を持たない)。
#[derive(Deserialize)]
struct Stored {
    base: Position,
    undo: VecDeque<Entry>,
    redo: Vec<Entry>,
    next_position: u64,
    #[serde(default)]
    gesture: Option<String>,
}

impl From<Stored> for History {
    fn from(stored: Stored) -> Self {
        let bytes = stored
            .undo
            .iter()
            .chain(&stored.redo)
            .map(Entry::bytes)
            .sum();
        Self {
            base: stored.base,
            undo: stored.undo,
            redo: stored.redo,
            next_position: stored.next_position,
            gesture: stored.gesture,
            bytes,
        }
    }
}

impl Default for History {
    fn default() -> Self {
        Self {
            base: Position(0),
            undo: VecDeque::new(),
            redo: Vec::new(),
            next_position: 1,
            gesture: None,
            bytes: 0,
        }
    }
}

/// 読み込んだ履歴の、どこがおかしいか。番号は 1 始まりで、ファイルに並んでいる順。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryPlace {
    /// 履歴全体 (位置の番号)。
    Whole,
    /// Undo をすべて行ったあとの、いちばん古い状態。
    Oldest,
    Undo(usize),
    Redo(usize),
}

impl std::fmt::Display for HistoryPlace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Whole => write!(f, "history"),
            Self::Oldest => write!(f, "the state before the whole undo history"),
            Self::Undo(n) => write!(f, "undo history entry {n}"),
            Self::Redo(n) => write!(f, "redo history entry {n}"),
        }
    }
}

/// 読み込んだ履歴が、コマンドでは作れないものだった理由。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{place}: {problem}")]
pub struct InvalidHistory {
    pub place: HistoryPlace,
    pub problem: String,
}

impl History {
    /// 段を 1 つも持たない、いまの状態からの履歴。
    pub(crate) fn emptied(&self) -> Self {
        Self {
            base: self.position(),
            next_position: self.next_position,
            ..Self::default()
        }
    }

    /// いまの状態の位置。
    pub(crate) fn position(&self) -> Position {
        self.undo.back().map_or(self.base, |entry| entry.position)
    }

    /// Undo / Redo で戻ってきうるアセットの中身すべて。
    pub(crate) fn assets(&self) -> impl Iterator<Item = &AssetSource> {
        let entries = self.undo.iter().chain(&self.redo);
        let changes = entries.flat_map(|entry| &entry.changes);
        changes.flat_map(Change::assets).flatten()
    }

    pub(crate) fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub(crate) fn redo_depth(&self) -> usize {
        self.redo.len()
    }

    /// 履歴が占める大きさの見積もり (バイト)。
    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }

    /// 次の編集に付ける位置。番号が尽きていれば断る。
    ///
    /// # Errors
    ///
    /// 位置の番号が上限 ([`MAX_COUNTER`]) に達しているとき。
    pub(crate) fn fresh_position(&self) -> Result<Position, CommandError> {
        if !(1..=MAX_COUNTER).contains(&self.next_position) {
            return Err(CommandError::Exhausted(Supply::HistoryPositions));
        }
        Ok(Position(self.next_position))
    }

    /// 適用し終えた編集を、履歴に 1 段として残す。Redo は消える。`position` は [`History::fresh_position`] で取ったもの。
    ///
    /// 前の段にまとめられるなら ([`Grouping`])、新しい段を作らずにまとめる。できなければ、何かを変える変更だけで、新しい段にする。
    /// 何も変えない編集なら、Redo も段も、そのまま (モジュールの説明の「何も変えない編集」)。
    /// そのあと、大きさが `budget` に収まるまで古い段を捨てる (いま残した段は捨てない)。
    pub(crate) fn record(
        &mut self,
        position: Position,
        mut changes: Vec<Change>,
        grouping: Grouping<'_>,
        budget: usize,
    ) {
        let (gesture, since, gathered) = match grouping {
            Grouping::Gesture(gesture) => (gesture, None, Vec::new()),
            Grouping::Since(turned) => (None, earliest(turned), self.gathered(turned)),
        };
        let continues = gesture.is_some() && self.gesture.as_deref() == gesture;
        if gathered.is_empty() && changes.iter().all(Change::changes_nothing) {
            // 違う合言葉を、続いていることにはしない: 直前の段は、その合言葉で作られていない。
            self.gesture = self.gesture.take().filter(|_| continues);
            return;
        }
        self.next_position = position.0 + 1;
        self.bytes -= self
            .redo
            .drain(..)
            .map(|entry| entry.bytes())
            .sum::<usize>();
        if !gathered.is_empty() {
            changes.splice(0..0, gathered);
        }
        self.gesture = gesture.map(str::to_owned);
        let merged = self.undo.back_mut().filter(|_| continues);
        let merged = merged.and_then(|last| Some((last.followed_by(&changes)?, last)));
        if let Some((merged, last)) = merged {
            // まとめると、段の大きさが変わることがある (名前の長さなど)。数え直す。
            let before = last.bytes();
            last.changes = merged;
            last.position = position;
            let after = last.bytes();
            self.bytes = self.bytes - before + after;
        } else {
            changes.retain(|own| !own.changes_nothing());
            let entry = Entry { position, changes };
            if !entry.changes.is_empty() {
                self.bytes += entry.bytes();
                self.undo.push_back(entry);
            } else if let Some(last) = self
                .undo
                .back_mut()
                .filter(|own| Some(own.position.0) > since)
            {
                // 集めたつまみが、触る前の値に戻っていた。あいだの段は、集めたぶんを抜いた状態になったので、番号も新しくする。
                last.position = position;
            }
        }
        while self.bytes > budget && self.undo.len() > 1 {
            if let Some(oldest) = self.undo.pop_front() {
                self.bytes -= oldest.bytes();
                self.base = oldest.position;
            }
        }
    }

    /// つまみ `turned` の、それぞれの位置よりあとの書き換えだけを、段から取り出して、まとめたもの。ほかの書き換えは、その段に残る。
    /// つまみと線の書き換えではない段があれば、そこまで: その前のものは、順を替えられない。
    fn gathered(&mut self, turned: &[(Dial, Position)]) -> Vec<Change> {
        let since = earliest(turned).unwrap_or(u64::MAX);
        let own = self.undo.iter().rev();
        let own = own.take_while(|own| own.position.0 > since && own.is_of_dials());
        let from = self.undo.len() - own.count();
        // 同じつまみが 2 度あれば、早いほうから。
        let mut starts: HashMap<Dial, u64> = HashMap::with_capacity(turned.len());
        for (dial, since) in turned {
            let own = starts.entry(*dial).or_insert(since.0);
            *own = since.0.min(*own);
        }
        let mut found = Vec::new();
        for mut entry in self.undo.split_off(from) {
            self.bytes -= entry.bytes();
            let at = entry.position.0;
            let mut rest = Vec::new();
            for change in entry.changes {
                let dial = dial_of(&change);
                let dial = dial.filter(|own| starts.get(own).is_some_and(|since| at > *since));
                match dial {
                    Some(dial) => found.push((dial, change)),
                    None => rest.push(change),
                }
            }
            entry.changes = rest;
            if !entry.changes.is_empty() {
                self.bytes += entry.bytes();
                self.undo.push_back(entry);
            }
        }
        condensed(found)
    }

    /// 続いているジェスチャーを終える。終えたジェスチャーの合言葉を返す ([`History::resume_gesture`] で元に戻せる)。
    pub(crate) fn take_gesture(&mut self) -> Option<String> {
        self.gesture.take()
    }

    /// [`History::take_gesture`] で終えたジェスチャーを、続いていたことにする。
    pub(crate) fn resume_gesture(&mut self, gesture: Option<String>) {
        self.gesture = gesture;
    }

    /// 直前の変更を取り消す。
    ///
    /// # Errors
    ///
    /// 取り消すものがないとき、変更がいまの状態に合わないとき。その場合、何も変わらない。
    pub(crate) fn undo(&mut self, project: &mut Project) -> Result<(), CommandError> {
        let last = self.undo.back().ok_or(CommandError::NothingToUndo)?;
        apply_all(&last.changes, project, Direction::Back)?;
        if let Some(entry) = self.undo.pop_back() {
            self.redo.push(entry);
        }
        self.gesture = None;
        Ok(())
    }

    /// 取り消した変更をやり直す。
    ///
    /// # Errors
    ///
    /// やり直すものがないとき、変更がいまの状態に合わないとき。その場合、何も変わらない。
    pub(crate) fn redo(&mut self, project: &mut Project) -> Result<(), CommandError> {
        let next = self.redo.last().ok_or(CommandError::NothingToRedo)?;
        apply_all(&next.changes, project, Direction::Forward)?;
        if let Some(entry) = self.redo.pop() {
            self.undo.push_back(entry);
        }
        self.gesture = None;
        Ok(())
    }

    /// ファイルから読んだ履歴を、端から端まで適用して確かめる。`project` はいまのプロジェクト (検査済みのもの)、
    /// `next_id` は次に配る ID。
    ///
    /// 確かめること: どの変更も、その時点の状態に合っていて、適用したあとの値がコマンドの範囲に収まること。
    /// 履歴を古い順にたどったとき、ID の指すものが途中で替わらないこと (消えた ID が、あとの段でまた現れない。
    /// 種類 (デバイスなら、どのデバイスか) や入っている先が変わらない。挿したデバイスの ID は、同じ段で抜いたものでもない。
    /// 同じ状態に同じ ID が 2 つない。まだ配っていない ID がない)。
    /// 位置の番号が、どれも別々で、次に付ける番号より小さいこと。続いているジェスチャーに、その編集があること。
    /// いまの状態から端まで戻って、進んで、また戻ったとき、いまの状態とビットまで同じものに帰ってくること。
    ///
    /// # Errors
    ///
    /// 上のどれかが崩れているとき。最初に見つけた 1 つを、場所つきで返す。
    pub(crate) fn validate(&self, project: &Project, next_id: u64) -> Result<(), InvalidHistory> {
        self.validate_positions()?;
        if let Some(key) = &self.gesture {
            // 続いているジェスチャーは、直前の段を作ったもの。合言葉の長さは、コマンドが受け付ける範囲。
            let problem = if self.undo.is_empty() {
                Some("a gesture is open, but there is no edit it could belong to".to_owned())
            } else if key.is_empty() || key.len() > MAX_GESTURE_BYTES {
                Some(format!(
                    "a gesture key must be 1 to {MAX_GESTURE_BYTES} bytes long"
                ))
            } else {
                None
            };
            if let Some(problem) = problem {
                return Err(InvalidHistory {
                    place: HistoryPlace::Whole,
                    problem,
                });
            }
        }
        let invalid = |place| move |problem: String| InvalidHistory { place, problem };
        let undo_place = |index: usize| HistoryPlace::Undo(index + 1);
        let redo_place = |index: usize| HistoryPlace::Redo(index + 1);

        // いちばん古い状態まで戻る。
        let mut state = project.clone();
        for (index, entry) in self.undo.iter().enumerate().rev() {
            apply_all(&entry.changes, &mut state, Direction::Back)
                .map_err(|error| invalid(undo_place(index))(error.to_string()))?;
        }
        state
            .validate()
            .map_err(|error| invalid(HistoryPlace::Oldest)(error.to_string()))?;
        let mut ids = Ids::of(&state, next_id).map_err(invalid(HistoryPlace::Oldest))?;
        let songs = state.tracks.iter().flat_map(|track| &track.song);
        let mut stems: BTreeMap<ClipId, HistoryPlace> = songs
            .filter_map(|own| Some((own.stem?, HistoryPlace::Oldest)))
            .collect();
        let clips = state.tracks.iter().flat_map(Track::every_clip);
        let mut note_stems: BTreeMap<NoteId, HistoryPlace> = clips
            .flat_map(Clip::notes)
            .filter_map(|own| Some((own.stem?, HistoryPlace::Oldest)))
            .collect();

        // そこから、いちばん新しい状態まで進む。途中でいまの状態を通るとき、ファイルにあるものと
        // ビットまで同じでなければならない (Undo → Redo で、保存したものと違う状態になる履歴を断る)。
        let stored = |state: &Project, place| {
            if state == project {
                return Ok(());
            }
            Err(invalid(place)(
                "undoing and redoing from here does not lead back to the current project"
                    .to_owned(),
            ))
        };
        let undo = self
            .undo
            .iter()
            .enumerate()
            .map(|(i, e)| (undo_place(i), e));
        let redo = self.redo.iter().enumerate().rev();
        for (place, entry) in undo.chain(redo.map(|(i, e)| (redo_place(i), e))) {
            if matches!(place, HistoryPlace::Redo(n) if n == self.redo.len()) {
                stored(&state, HistoryPlace::Whole)?;
            }
            ids.begin_entry();
            let mut places = Places::default();
            let mut reshaped = Reshaped::default();
            for change in &entry.changes {
                change
                    .apply(&mut state, &mut places, Direction::Forward)
                    .map_err(|error| invalid(place)(error.to_string()))?;
                reshaped.note(change, &state);
                ids.follow(change, &state).map_err(invalid(place))?;
            }
            reshaped
                .check(&state)
                .map_err(|error| invalid(place)(error.to_string()))?;
            for own in entry.changes.iter().flat_map(Change::placements) {
                stems.extend(own.stem.map(|stem| (stem, place)));
            }
            for own in entry.changes.iter().flat_map(Change::notes) {
                note_stems.extend(own.stem.map(|stem| (stem, place)));
            }
        }
        // 分けたもとの ID が何だったかは、履歴を最後までたどってから決まる: 後で配られた ID を、前の状態が指していることもある。
        for (stem, place) in stems {
            ids.check_stem(stem).map_err(invalid(place))?;
        }
        for (stem, place) in note_stems {
            ids.check_note_stem(stem).map_err(invalid(place))?;
        }
        // いちばん新しい状態から、いまの状態まで戻る。
        for (index, entry) in self.redo.iter().enumerate() {
            apply_all(&entry.changes, &mut state, Direction::Back)
                .map_err(|error| invalid(redo_place(index))(error.to_string()))?;
        }
        stored(&state, HistoryPlace::Whole)
    }

    fn validate_positions(&self) -> Result<(), InvalidHistory> {
        let whole = |problem: String| InvalidHistory {
            place: HistoryPlace::Whole,
            problem,
        };
        if !(1..=MAX_COUNTER + 1).contains(&self.next_position) {
            return Err(whole(format!(
                "the next position is {}, but it must be between 1 and {}",
                self.next_position,
                MAX_COUNTER + 1
            )));
        }
        let entries = self.undo.iter().chain(&self.redo);
        let mut seen = BTreeSet::new();
        for position in std::iter::once(self.base).chain(entries.map(|entry| entry.position)) {
            if position.0 >= self.next_position {
                return Err(whole(format!(
                    "it uses position {}, but the next position to hand out is {}",
                    position.0, self.next_position
                )));
            }
            if !seen.insert(position.0) {
                return Err(whole(format!(
                    "position {} names two different states",
                    position.0
                )));
            }
        }
        Ok(())
    }
}
