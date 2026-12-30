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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::assets::AssetSource;
use crate::change::{apply_all, Change, Direction, Places, Reshaped};
use crate::command::CommandError;
use crate::devices::{Device, DeviceKind};
use crate::envelope::Automated;
use crate::ids::{ClipId, DeviceId, Host, MacroId, PadId, Raw, TrackId, MAX_COUNTER};
use crate::lfo::Lfo;
use crate::mixer::MixParam;
use crate::pads::Pad;
use crate::parameters::ParamId;
use crate::project::{Clip, Project, Track};
use crate::racks::Rack;
use crate::routing::TrackRole;
use crate::song::ClipAt;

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

/// 続けて動かすつまみ 1 つ。違うつまみの書き換えは、どちらを先にしても同じ結果になる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Dial {
    Param(DeviceId, ParamId),
    Pad(PadId, ParamId),
    Strip(TrackId, MixParam),
    Send(TrackId, TrackId),
    Envelope(ClipId, Automated),
    Line(Host<TrackId>, Automated),
    Macro(MacroId),
    Master,
}

impl Dial {
    /// `target` の、つまみの値。
    pub(crate) const fn value_of(host: Host<TrackId>, target: Automated) -> Self {
        match (host, target) {
            (_, Automated::DeviceParam { device, param }) => Self::Param(device, param),
            (Host::Track(track), Automated::TrackMix { param }) => Self::Strip(track, param),
            (Host::Track(track), Automated::SendLevel { to }) => Self::Send(track, to),
            // マスターのつまみは、音量だけ。
            (Host::Master, _) => Self::Master,
        }
    }
}

/// `change` が、つまみ 1 つの書き換えなら、そのつまみ。
fn dial_of(change: &Change) -> Option<Dial> {
    match change {
        Change::Param {
            device_id, param, ..
        } => Some(Dial::Param(*device_id, *param)),
        Change::PadParam { pad_id, param, .. } => Some(Dial::Pad(*pad_id, *param)),
        Change::StripValue {
            track_id, param, ..
        } => Some(Dial::Strip(*track_id, *param)),
        // 足す・消すのは、量の書き換えではない。
        Change::Send {
            track_id,
            to,
            before: Some(before),
            after: Some(after),
        } if before.pre == after.pre => Some(Dial::Send(*track_id, *to)),
        Change::Envelope {
            clip_id,
            target,
            before: Some(_),
            after: Some(_),
        } => Some(Dial::Envelope(*clip_id, *target)),
        Change::SongLine {
            track_id,
            target,
            edit,
        } if edit.keeps_the_line() => Some(Dial::Line(*track_id, *target)),
        Change::MacroValue { macro_id, .. } => Some(Dial::Macro(*macro_id)),
        Change::MasterVolume { .. } => Some(Dial::Master),
        _ => None,
    }
}

/// `changes` が、互いに違うつまみの書き換えだけなら、つまみと、その変更。
fn dials(changes: &[Change]) -> Option<Vec<(Dial, &Change)>> {
    let mut found = HashSet::with_capacity(changes.len());
    let own = changes.iter().map(|change| {
        let dial = dial_of(change)?;
        found.insert(dial).then_some((dial, change))
    });
    own.collect()
}

/// `changes` が、ノートの書き換えだけで、番号が増えていくか (だから、どれも違うノート)。いくつものノートをまとめて直すコマンドは、
/// 名指しの順によらず、この順に並べる ([`crate::NotesRef`])。違う順のもの (`batch`) は、まとめない。
fn in_note_order(changes: &[Change]) -> bool {
    changes.iter().all(|own| own.note_number().is_some())
        && changes.is_sorted_by(|a, b| a.note_number() < b.note_number())
}

/// 続けて行ったつまみの書き換え `changes` を、同じつまみなら 1 つにまとめたもの。
///
/// つなげるのは同じつまみだけなので、前のものは、つまみで引く: 演奏 1 回で、つまみ 2,000 個を 14 万回動かすことがある。
fn condensed(changes: impl IntoIterator<Item = (Dial, Change)>) -> Vec<Change> {
    let mut kept: Vec<Change> = Vec::new();
    let mut places: HashMap<Dial, Vec<usize>> = HashMap::new();
    for (dial, change) in changes {
        let own = places.entry(dial).or_default();
        let joined = own.iter().rev().find_map(|index| {
            let joined = kept.get(*index)?.followed_by(&change)?;
            Some((*index, joined))
        });
        if let Some((index, joined)) = joined {
            if let Some(own) = kept.get_mut(index) {
                *own = joined;
            }
        } else {
            own.push(kept.len());
            kept.push(change);
        }
    }
    kept
}

/// つまみ `turned` のうち、いちばん早く触り始めた位置。
fn earliest(turned: &[(Dial, Position)]) -> Option<u64> {
    turned.iter().map(|own| own.1 .0).min()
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
            return Err(CommandError::Exhausted("history positions"));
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
        }
        // 分けたもとの ID が何だったかは、履歴を最後までたどってから決まる: 後で配られた ID を、前の状態が指していることもある。
        for (stem, place) in stems {
            ids.check_stem(stem).map_err(invalid(place))?;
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

/// ID を持つものの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Asset,
    Mapping,
    Scene,
    /// トラックは、その役割まで (役割は、作ったあとは変わらない)。
    Track(TrackRole),
    /// デバイスは、その種類まで。同じ ID のデバイスが別の種類になることは、ない
    /// (エンジンは、デバイスの状態を ID に結びつけて持つ)。
    Device(DeviceKind),
    Clip,
    /// 曲の上のクリップ。スロットのものとは、行き来しない (置くときは、新しい ID の写しになる)。
    Placed,
    Note,
    Lfo,
    Rack,
    RackChain,
    Macro,
    Pad,
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Asset => f.write_str("asset"),
            Self::Mapping => f.write_str("MIDI mapping"),
            Self::Scene => f.write_str("scene"),
            Self::Track(role) => write!(f, "{role}"),
            Self::Device(kind) => write!(f, "{kind} device"),
            Self::Clip => f.write_str("clip"),
            Self::Placed => f.write_str("clip in the song"),
            Self::Note => f.write_str("note"),
            Self::Lfo => f.write_str("LFO"),
            Self::Rack => f.write_str("rack"),
            Self::RackChain => f.write_str("rack chain"),
            Self::Macro => f.write_str("macro"),
            Self::Pad => f.write_str("pad"),
        }
    }
}

/// ID 1 つが指すもの: 種類と、それが入っているもの (クリップならトラック、ノートならクリップ) の ID。
type Named = (Kind, Option<u64>);

impl Kind {
    /// 同じ段の中で消えて現れるときに、入っているものが変わってよいか。別のトラックへ移せるのは、クリップだけ
    /// (中のノートは、クリップごと移るので、入っているクリップは変わらない)。
    const fn can_change_parent(self) -> bool {
        matches!(self, Self::Clip | Self::Placed)
    }
}

/// 履歴を古い順にたどりながら、ID の指すものを追う ([`History::validate`])。
struct Ids {
    next_id: u64,
    /// これまでに現れた ID すべて。
    known: BTreeMap<u64, Named>,
    /// いまの状態にある ID。
    alive: BTreeMap<u64, Named>,
    /// いまの段の中で消えた ID。同じ段の中でなら、同じものとして戻ってよい (スロットの入れ替え、クリップの移動)。
    removed_here: BTreeMap<u64, Named>,
}

fn clip_ids(clip: &Clip, kind: Kind, track: u64, out: &mut Vec<(u64, Named)>) {
    out.push((clip.id.raw(), (kind, Some(track))));
    let notes = clip.notes().iter();
    out.extend(notes.map(|note| (note.id.raw(), (Kind::Note, Some(clip.id.raw())))));
}

fn device_named(device: &Device, track: Option<u64>) -> Named {
    (Kind::Device(device.kind()), track)
}

fn rack_ids(racks: &[Rack], track: Option<u64>, out: &mut Vec<(u64, Named)>) {
    for rack in racks {
        out.push((rack.id.raw(), (Kind::Rack, track)));
        let chains = rack.chains.iter();
        let named = (Kind::RackChain, Some(rack.id.raw()));
        out.extend(chains.map(|own| (own.id.raw(), named)));
        let named = (Kind::Macro, Some(rack.id.raw()));
        out.extend(rack.macros.iter().map(|own| (own.id.raw(), named)));
    }
}

fn track_ids(track: &Track, out: &mut Vec<(u64, Named)>) {
    out.push((track.id.raw(), (Kind::Track(track.role), None)));
    let devices = track.devices.iter();
    out.extend(devices.map(|device| (device.id.raw(), device_named(device, Some(track.id.raw())))));
    rack_ids(&track.racks, Some(track.id.raw()), out);
    let pads = track.pads.iter();
    out.extend(pads.map(|pad| (pad.id.raw(), (Kind::Pad, Some(track.id.raw())))));
    let lfos = track.lfos.iter();
    out.extend(lfos.map(|lfo| (lfo.id.raw(), (Kind::Lfo, Some(track.id.raw())))));
    for clip in track.clips.iter().flatten() {
        clip_ids(clip, Kind::Clip, track.id.raw(), out);
    }
    for own in &track.song {
        clip_ids(&own.clip, Kind::Placed, track.id.raw(), out);
    }
}

impl Ids {
    fn of(project: &Project, next_id: u64) -> Result<Self, String> {
        let mut all = Vec::new();
        all.extend(
            project
                .scenes
                .iter()
                .map(|scene| (scene.id.raw(), (Kind::Scene, None))),
        );
        let assets = project.assets.iter();
        all.extend(assets.map(|asset| (asset.id.raw(), (Kind::Asset, None))));
        let mappings = project.mappings.iter();
        all.extend(mappings.map(|mapping| (mapping.id.raw(), (Kind::Mapping, None))));
        for track in &project.tracks {
            track_ids(track, &mut all);
        }
        let master = project.master.devices.iter();
        all.extend(master.map(|device| (device.id.raw(), device_named(device, None))));
        rack_ids(&project.master.racks, None, &mut all);
        let mut ids = Self {
            next_id,
            known: BTreeMap::new(),
            alive: BTreeMap::new(),
            removed_here: BTreeMap::new(),
        };
        ids.add(&all)?;
        Ok(ids)
    }

    fn begin_entry(&mut self) {
        self.removed_here.clear();
    }

    fn add(&mut self, added: &[(u64, Named)]) -> Result<(), String> {
        for &(id, named) in added {
            if id >= self.next_id {
                return Err(format!(
                    "it uses id {id}, but the next id to hand out is {}: ids at or above it are not in use yet",
                    self.next_id
                ));
            }
            if self.alive.contains_key(&id) {
                return Err(format!(
                    "id {id} is used more than once, but every track, device, rack, pad, scene, clip, note and asset needs its own id"
                ));
            }
            if let Some(&(was_kind, was_parent)) = self.known.get(&id) {
                let (kind, parent) = named;
                if !self.removed_here.contains_key(&id) {
                    return Err(format!(
                        "id {id} was removed earlier in the history, but it is back here: an id is never used again"
                    ));
                }
                if was_kind != kind {
                    return Err(format!(
                        "id {id} was a {was_kind} earlier in the history, but here it is a {kind}"
                    ));
                }
                if was_parent != parent && !kind.can_change_parent() {
                    let name = |parent: Option<u64>| {
                        parent.map_or_else(|| "nothing".to_owned(), |p| format!("id {p}"))
                    };
                    return Err(format!(
                        "id {id} belonged to {} earlier in the history, but here it belongs to {}",
                        name(was_parent),
                        name(parent)
                    ));
                }
            }
            self.known.insert(id, named);
            self.alive.insert(id, named);
        }
        Ok(())
    }

    /// 株が、曲の上のクリップに配ったことのある ID か。もう消えていてもよい。一度も現れなかったもの (履歴から落ちた配置のもの) は、番号の範囲だけを
    /// 見る。履歴をたどり終えてから呼ぶ。
    fn check_stem(&self, stem: ClipId) -> Result<(), String> {
        if !(1..self.next_id).contains(&stem.raw()) {
            return Err(format!(
                "a placement was split from {stem}, which is not in use yet"
            ));
        }
        match self.known.get(&stem.raw()) {
            Some((kind, _)) if *kind != Kind::Placed => Err(format!(
                "a placement was split from {stem}, but that is a {kind}"
            )),
            _ => Ok(()),
        }
    }

    fn remove(&mut self, removed: &[(u64, Named)]) {
        for (id, _) in removed {
            if let Some(named) = self.alive.remove(id) {
                self.removed_here.insert(*id, named);
            }
        }
    }

    /// 前向きに適用し終えた `change` で、消えた ID と現れた ID を追う。`project` は適用したあとの状態。
    fn follow(&mut self, change: &Change, project: &Project) -> Result<(), String> {
        let track_id = |track: usize| {
            let found = track.checked_sub(1).and_then(|i| project.tracks.get(i));
            found.map(|track| track.id.raw())
        };
        let host_id = |host: Host<usize>| host.track().and_then(track_id);
        let clip_id = |track: usize, at: ClipAt| {
            let track = track.checked_sub(1).and_then(|i| project.tracks.get(i))?;
            match at {
                ClipAt::Scene(scene) => {
                    let slot = scene.checked_sub(1).and_then(|i| track.clips.get(i))?;
                    slot.as_ref().map(|clip| clip.id.raw())
                }
                ClipAt::Clip(clip) => Some(clip.raw()),
            }
        };
        let (mut removed, mut added) = (Vec::new(), Vec::new());
        match change {
            Change::Tempo { .. }
            | Change::Transport { .. }
            | Change::Launch { .. }
            | Change::ClipLaunch { .. }
            | Change::TrackName { .. }
            | Change::TrackMoved { .. }
            | Change::SceneName { .. }
            | Change::SceneFollow { .. }
            | Change::SceneMoved { .. }
            // 曲のクリップは、入っているトラックが変わってよい ([`Kind::can_change_parent`])。
            | Change::SongMoved { .. }
            | Change::DeviceMoved { .. }
            | Change::DeviceBypass { .. }
            | Change::Param { .. }
            | Change::Sample { .. }
            | Change::PadParam { .. }
            | Change::Key { .. }
            | Change::MacroValue { .. }
            | Change::StripValue { .. }
            | Change::StripSwitch { .. }
            | Change::StripMonitor { .. }
            | Change::Output { .. }
            | Change::Send { .. }
            | Change::MasterVolume { .. }
            | Change::ClipLength { .. }
            | Change::ClipAudio { .. }
            | Change::Envelope { .. }
            | Change::SongLine { .. }
            | Change::Note { .. }
            | Change::MappingChanged { .. }
            | Change::AssetReplaced { .. } => {}
            Change::Lfo {
                track_id,
                before,
                after,
                ..
            } => {
                let named = |own: &Lfo| (own.id.raw(), (Kind::Lfo, Some(track_id.raw())));
                match (before, after) {
                    (Some(own), None) => removed.push(named(own)),
                    (None, Some(own)) => added.push(named(own)),
                    (Some(_), Some(_)) | (None, None) => {}
                }
            }
            Change::Pad {
                track_id,
                before,
                after,
            } => {
                let named = |own: &Pad| (own.id.raw(), (Kind::Pad, Some(track_id.raw())));
                removed.extend(before.as_deref().map(named));
                added.extend(after.as_deref().map(named));
            }
            // 前の表のものがすべて消え、後の表のものがすべて現れる: 残ったものも、別のラックへ移っていないかを見る。
            Change::Racks {
                track_id,
                before,
                after,
            } => {
                let host = track_id.track().map(Raw::raw);
                rack_ids(before, host, &mut removed);
                rack_ids(after, host, &mut added);
            }
            Change::MappingAdded { value, .. } => {
                added.push((value.id.raw(), (Kind::Mapping, None)));
            }
            Change::MappingRemoved { value, .. } => {
                removed.push((value.id.raw(), (Kind::Mapping, None)));
            }
            Change::AssetAdded { value, .. } => added.push((value.id.raw(), (Kind::Asset, None))),
            Change::AssetRemoved { value, .. } => {
                removed.push((value.id.raw(), (Kind::Asset, None)));
            }
            Change::DeviceAdded { track, value, .. } => {
                // 挿すデバイスは、いつも新しい ID を持つ (`device-insert`)。同じ段で抜いた ID でも、挿し直せない。
                // 戻ってよいのは、トラックごと戻るとき (`TrackAdded`) だけで、そのときも種類は同じ。
                let id = value.id.raw();
                if self.removed_here.contains_key(&id) {
                    return Err(format!(
                        "device id {id} was removed in this step and is inserted again: \
                         an inserted device always gets an id that was never used"
                    ));
                }
                added.push((id, device_named(value, host_id(*track))));
            }
            Change::DeviceRemoved { track, value, .. } => {
                removed.push((value.id.raw(), device_named(value, host_id(*track))));
            }
            Change::TrackAdded { value, .. } => track_ids(value, &mut added),
            Change::TrackRemoved { value, .. } => track_ids(value, &mut removed),
            Change::SceneAdded { value, .. } => added.push((value.id.raw(), (Kind::Scene, None))),
            Change::SceneRemoved { value, .. } => {
                removed.push((value.id.raw(), (Kind::Scene, None)));
            }
            Change::Slot {
                track,
                before,
                after,
                ..
            } => {
                if let Some(track) = track_id(*track) {
                    if let Some(clip) = before {
                        clip_ids(clip, Kind::Clip, track, &mut removed);
                    }
                    if let Some(clip) = after {
                        clip_ids(clip, Kind::Clip, track, &mut added);
                    }
                }
            }
            Change::Song {
                track_id,
                removed: gone,
                added: new,
            } => {
                let track = track_id.raw();
                for own in gone {
                    clip_ids(&own.clip, Kind::Placed, track, &mut removed);
                }
                for own in new {
                    clip_ids(&own.clip, Kind::Placed, track, &mut added);
                }
            }
            Change::NoteAdded {
                track, at, value, ..
            } => added.push((value.id.raw(), (Kind::Note, clip_id(*track, *at)))),
            Change::NoteRemoved {
                track, at, value, ..
            } => removed.push((value.id.raw(), (Kind::Note, clip_id(*track, *at)))),
        }
        self.remove(&removed);
        self.add(&added)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::difference::tests::{commands, stage};
    use crate::ids::IdAllocator;
    use crate::{Command, Session};

    fn tempo(before: f64, after: f64) -> Vec<Change> {
        vec![Change::Tempo { before, after }]
    }

    /// 前のものを、うしろから 1 つずつ見る [`condensed`]。つまみで引いても、これと同じになる。
    fn condensed_one_by_one(changes: Vec<Change>) -> Vec<Change> {
        let mut kept: Vec<Change> = Vec::new();
        for change in changes {
            let joined = kept.iter_mut().rev().find_map(|own| {
                let joined = own.followed_by(&change)?;
                Some((own, joined))
            });
            match joined {
                Some((own, joined)) => *own = joined,
                None => kept.push(change),
            }
        }
        kept
    }

    /// トラック 3 本の、つまみと線の書き換え。
    fn any_turn() -> impl proptest::strategy::Strategy<Value = Command> {
        use proptest::prelude::*;
        let param = || prop_oneof![Just(MixParam::Pan), Just(MixParam::VolumeDb)];
        let value = || (0_u8..4).prop_map(|own| f32::from(own) / 4.0);
        let line = (
            1_usize..=3,
            param(),
            prop::collection::vec(value(), 1..3),
            any::<bool>(),
        );
        prop_oneof![
            4 => (1_usize..=3, param(), value()).prop_map(|(track, param, value)| Command::TrackSetMix {
                track: track.into(),
                param,
                value,
            }),
            1 => value().prop_map(|volume_db| Command::MasterSetVolume { volume_db }),
            3 => line.prop_map(|(track, param, values, in_song)| Command::EnvelopeSet {
                track: track.into(),
                scene: if in_song { crate::LineHome::Song } else { 1.into() },
                target: crate::EnvelopeTarget::TrackMix { param },
                points: (0_u32..).zip(values).map(|(at, own)| format!("{at}:{own}").parse().expect("a point")).collect(),
            }),
        ]
    }

    proptest::proptest! {
        #![proptest_config(aoto_cases::usual(256))]

        #[test]
        fn condensing_by_dial_is_the_same_as_looking_at_every_change(
            turns in proptest::collection::vec(any_turn(), 1..60),
        ) {
            let mut session = Session::default();
            session.dispatch(&Command::SceneAdd { name: "A".to_owned() }).expect("scene");
            for name in ["1", "2", "3"] {
                session.dispatch(&Command::TrackAdd { name: name.to_owned() }).expect("track");
            }
            for track in 1..=3_usize {
                let name = "c".to_owned();
                session.dispatch(&Command::ClipSet { track: track.into(), scene: 1.into(), name }).expect("clip");
            }
            let mut changes = Vec::new();
            for turn in &turns {
                let mut project = session.project().clone();
                let mut ids = IdAllocator::after(project.max_id());
                let crate::command::Route::Edit(edit) = turn.route() else { panic!("an edit") };
                let planned = project.plan(edit, &mut ids).expect("plan");
                apply_all(&planned, &mut project, Direction::Forward).expect("apply");
                changes.extend(planned);
                session.dispatch(turn).expect("turn");
            }
            let own: Vec<_> = changes.into_iter().filter_map(|own| Some((dial_of(&own)?, own))).collect();
            let slow = condensed_one_by_one(own.iter().map(|own| own.1.clone()).collect());
            proptest::prop_assert_eq!(condensed(own), slow);
        }
    }

    /// 上限を小さくして、古い段から捨てられることを見る。
    #[test]
    fn the_oldest_entries_are_evicted_and_the_rest_still_undo_and_redo() {
        let one = Entry {
            position: Position(1),
            changes: tempo(1.0, 2.0),
        }
        .bytes();
        let budget = one * 3;
        let mut history = History::default();
        let mut project = Project::default();
        let mut states = vec![project.clone()];
        for step in 0..10 {
            let changes = tempo(project.tempo, 100.0 + f64::from(step));
            apply_all(&changes, &mut project, Direction::Forward).expect("apply");
            let position = history.fresh_position().expect("position");
            history.record(position, changes, Grouping::Gesture(None), budget);
            states.push(project.clone());
            assert!(
                history.bytes() <= budget,
                "step {step}: {}",
                history.bytes()
            );
        }
        assert_eq!(history.undo_depth(), 3);
        assert_eq!(history.bytes(), one * 3);
        // 残った 3 段は、取り消せて、やり直せる。捨てた段より前には戻れない。
        for expected in states.iter().rev().skip(1).take(3) {
            history.undo(&mut project).expect("undo");
            assert_eq!(&project, expected);
        }
        assert_eq!(history.undo(&mut project), Err(CommandError::NothingToUndo));
        assert_eq!(
            history.position(),
            Position(7),
            "捨てた最後の段のあとの位置"
        );
        for expected in states.iter().skip(8) {
            history.redo(&mut project).expect("redo");
            assert_eq!(&project, expected);
        }
        history
            .validate(&project, 1)
            .expect("捨てたあとの履歴も検査を通る");
    }

    #[test]
    fn the_newest_entry_stays_even_when_it_alone_is_over_the_budget() {
        let mut history = History::default();
        for step in 0..3 {
            let position = history.fresh_position().expect("position");
            history.record(
                position,
                tempo(1.0, f64::from(step) + 2.0),
                Grouping::Gesture(None),
                1,
            );
            assert_eq!(history.undo_depth(), 1);
        }
        assert_eq!(history.position(), Position(3));
    }

    #[test]
    fn the_byte_count_is_the_sum_of_the_entries_through_edits_undo_redo_and_json() {
        let mut session = Session::demo();
        let sum = |session: &Session| {
            let history = &session.history;
            history
                .undo
                .iter()
                .chain(&history.redo)
                .map(Entry::bytes)
                .sum::<usize>()
        };
        let commands = [
            Command::TempoSet { bpm: 100.0 },
            Command::TrackRemove { track: 2.into() },
            Command::Undo,
            Command::NotesClear {
                track: 1.into(),
                scene: 1.into(),
            },
            Command::Undo,
            Command::Redo,
            Command::TrackAdd {
                name: "New".to_owned(),
            },
        ];
        for command in &commands {
            session.dispatch(command).expect("dispatch");
            assert_eq!(session.history_bytes(), sum(&session), "{command:?}");
            let json = serde_json::to_string(&session).expect("json");
            let back: Session = serde_json::from_str(&json).expect("back");
            assert_eq!(back.history_bytes(), session.history_bytes());
        }
        assert!(session.history_bytes() > 0);
    }

    /// 覚えた場所は、どの変更のあとでも、いまの場所と同じか、忘れている。どちらの向きでも。
    #[test]
    fn remembered_places_are_forgotten_when_clips_move() {
        use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
        let start = stage();
        let mut runner = TestRunner::new_with_rng(
            Config {
                failure_persistence: None,
                ..aoto_cases::usual(200)
            },
            TestRng::deterministic_rng(RngAlgorithm::ChaCha),
        );
        let forgot = std::cell::RefCell::new(BTreeMap::<&str, usize>::new());
        let done = runner.run(&commands(), |commands| {
            let mut session = start.clone();
            let mut project = start.project().clone();
            let mut places = Places::default();
            let mut turn = |change: &Change, project: &mut Project, direction| {
                // 2 度尋ねて、表を作らせる。
                let clip = places_of(project).next().map(|(clip, _)| clip);
                for clip in [clip, clip].into_iter().flatten() {
                    places.of(project, clip);
                }
                let applied = change.apply(project, &mut places, direction);
                applied.expect("a change of the history");
                if let Places::Known(known) = &places {
                    assert_eq!(known, &places_of(project).collect(), "{change:?}");
                } else if change.moves_clips() {
                    let name = match change {
                        Change::TrackAdded { .. } => "track added",
                        Change::TrackRemoved { .. } => "track removed",
                        Change::SceneAdded { .. } => "scene added",
                        Change::SceneRemoved { .. } => "scene removed",
                        Change::TrackMoved { .. } => "track moved",
                        Change::SceneMoved { .. } => "scene moved",
                        Change::Slot { .. } => "slot",
                        _ => "song",
                    };
                    *forgot.borrow_mut().entry(name).or_default() += 1;
                }
            };
            for command in &commands {
                let position = session.position();
                if session.dispatch(command).is_err() || session.position() == position {
                    continue;
                }
                let step = &session.history.undo.back().expect("a step").changes;
                for change in step {
                    turn(change, &mut project, Direction::Forward);
                    turn(change, &mut project, Direction::Back);
                    turn(change, &mut project, Direction::Forward);
                }
                assert_eq!(&project, session.project());
            }
            Ok(())
        });
        done.unwrap_or_else(|error| panic!("{error}"));
        let forgot = forgot.into_inner();
        assert_eq!(forgot.len(), 8, "{forgot:?}");
        assert!(forgot.values().all(|count| *count >= 5), "{forgot:?}");
    }

    /// 古い表を渡しても、頼んだクリップを返す。1 度だけの問いでは、表を作らない。
    #[test]
    fn a_stale_place_is_never_trusted() {
        let mut project = stage().project().clone();
        let mut places = Places::default();
        let all: Vec<ClipId> = places_of(&project).map(|(clip, _)| clip).collect();
        places.of(&mut project, all[0]);
        assert!(matches!(places, Places::Asked));
        places.of(&mut project, all[0]);
        // 覚えたまま、トラックを入れ替える。
        project.tracks.swap(0, 1);
        project.tracks[2].clips[0] = None;
        let now: BTreeMap<ClipId, Place> = places_of(&project).collect();
        assert!(matches!(&places, Places::Known(known) if *known != now));
        for clip in all {
            assert_eq!(places.of(&mut project, clip), now.get(&clip).copied());
        }
    }

    /// レビュー (#82): `notes-clear` の「あと」は、ノートの並びを写してから空にしていたので、
    /// 4096 ノートぶんの容量を持ったままだった。履歴の大きさ ([`History::bytes`]) は中身で数えるので、
    /// 数えられないメモリが残る。容量は、メモリの確保のしかたによらず 0 と言える。
    #[test]
    fn a_cleared_clip_in_the_history_holds_no_spare_capacity() {
        let mut session = Session::demo();
        let (track, scene) = (1.into(), 1.into());
        let notes = session.project().tracks[0].clips[0]
            .as_ref()
            .expect("clip")
            .notes()
            .len();
        assert!(notes > 0);
        session
            .dispatch(&Command::NotesClear { track, scene })
            .expect("clear");
        let entry = session.history.undo.back().expect("entry");
        let [Change::Slot {
            before: Some(before),
            after: Some(after),
            ..
        }] = entry.changes.as_slice()
        else {
            panic!("{:?}", entry.changes);
        };
        assert_eq!(before.notes().len(), notes);
        assert!(matches!(&after.content, ClipContent::Notes(notes) if notes.capacity() == 0));
        // 数えた大きさは、中身の大きさ (ノート `notes` 個ぶんが 1 度だけ入る)。
        let counted = size_of::<Entry>()
            + size_of::<Change>()
            + 2 * size_of::<Clip>()
            + before.name.len()
            + after.name.len()
            + size_of_val(before.notes());
        assert_eq!(session.history_bytes(), counted);
    }

    /// 写したクリップも、中身より大きな容量を履歴に持たない。
    #[test]
    fn a_copied_clip_in_the_history_holds_no_spare_capacity() {
        let mut session = Session::demo();
        let (track, scene) = (1.into(), 1.into());
        let commands = [
            Command::SceneAdd {
                name: "S".to_owned(),
            },
            Command::NoteAdd {
                track,
                scene,
                pitch: 60,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            },
            Command::ClipDuplicate { track, scene },
        ];
        for command in &commands {
            session.dispatch(command).expect("edit");
        }
        let entry = session.history.undo.back().expect("entry");
        let [Change::Slot {
            after: Some(copy), ..
        }] = entry.changes.as_slice()
        else {
            panic!("{:?}", entry.changes);
        };
        assert!(matches!(&copy.content, ClipContent::Notes(notes)
            if notes.len() == 5 && notes.capacity() == notes.len()));
    }

    /// まとめた変更は、2 つを続けて適用したのと同じ。まとめられないものは `None`。
    #[test]
    fn two_changes_become_one_only_when_the_one_does_exactly_what_the_two_do() {
        let tempo = |before: f64, after: f64| Change::Tempo { before, after };
        assert_eq!(
            tempo(120.0, 100.0).followed_by(&tempo(100.0, 90.0)),
            Some(tempo(120.0, 90.0))
        );
        assert_eq!(
            tempo(120.0, 100.0).followed_by(&tempo(110.0, 90.0)),
            None,
            "値がつながっていない"
        );
        let length = |scene: usize, before: f64, after: f64| Change::ClipLength {
            track: 1,
            at: ClipAt::Scene(scene),
            before,
            after,
        };
        assert_eq!(
            length(1, 4.0, 8.0).followed_by(&length(1, 8.0, 2.0)),
            Some(length(1, 4.0, 2.0))
        );
        assert_eq!(length(1, 4.0, 8.0).followed_by(&length(2, 8.0, 2.0)), None);
        assert_eq!(length(1, 4.0, 8.0).followed_by(&tempo(8.0, 2.0)), None);
        let param = |param: ParamId, before: f32, after: f32| Change::Param {
            track_id: Host::Track(TrackId::from_raw(1)),
            device_id: DeviceId::from_raw(5),
            param,
            before: before.into(),
            after: after.into(),
        };
        let gain = |before: f32, after: f32| param(ParamId::GainDb, before, after);
        assert_eq!(
            gain(0.0, 4.0).followed_by(&gain(4.0, 5.0)),
            Some(gain(0.0, 5.0))
        );
        assert_eq!(
            gain(0.0, 4.0).followed_by(&param(ParamId::CutoffHz, 4.0, 6.0)),
            None,
            "同じデバイスでも、別のパラメータ"
        );
        assert_eq!(
            gain(0.0, 0.0).followed_by(&gain(-0.0, 1.0)),
            None,
            "0.0 と -0.0 はつながっていない"
        );
        assert_eq!(
            gain(0.0, 4.0).followed_by(&gain(4.0, 4.0)),
            Some(gain(0.0, 4.0)),
            "値を変えなかった変更は、同じパラメータの続きになる"
        );
        assert_eq!(
            gain(0.0, 4.0).followed_by(&param(ParamId::CutoffHz, 4.0, 4.0)),
            None,
            "値を変えなくても、別のパラメータの続きにはならない"
        );
        let other_device = Change::Param {
            track_id: Host::Track(TrackId::from_raw(1)),
            device_id: DeviceId::from_raw(4),
            param: ParamId::GainDb,
            before: 4.0.into(),
            after: 5.0.into(),
        };
        assert_eq!(gain(0.0, 4.0).followed_by(&other_device), None);
    }

    #[test]
    fn a_change_that_does_not_fit_the_project_is_refused_and_changes_nothing() {
        let mut project = Project::demo();
        let before = project.clone();
        let changes = vec![
            Change::Tempo {
                before: 174.0,
                after: 100.0,
            },
            Change::Tempo {
                before: 999.0,
                after: 120.0,
            },
        ];
        let error = apply_all(&changes, &mut project, Direction::Forward).expect_err("mismatch");
        assert!(matches!(error, CommandError::BrokenHistory(_)), "{error}");
        assert_eq!(project, before, "先に適用した変更も戻る");
    }
}
