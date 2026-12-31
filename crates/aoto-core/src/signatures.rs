//! 曲の途中の、拍子の変化の編集 (`signature-change-set`・`-remove`・`-move`) と、曲の時間を入れる・抜くときの行き先。
//!
//! 変化は、小節の番号ではなく拍で持つ。だから、前の拍子を変えても、音も変化も動かず、小節の番号だけが振り直される。
//! 置けるのは、小節の頭だけではない: 途中に置くと、前の小節がそこで短く終わり、答え ([`ShortBar`]) がそう言う。

use serde::{Deserialize, Serialize};

use crate::change::Change;
use crate::command::{Command, CommandError};
use crate::project::Project;
use crate::song::in_beats;
use crate::song_time::{Meter, SignatureChange};
use crate::time::{Beats, TimeSignature};
use crate::time_edit::TimeEdit;
use crate::transport::{SongPosition, MAX_SONG_BEATS};
use crate::value_error::ValueError;

/// 1 つの曲に置ける変化の数。毎小節変えても、4/4・120 BPM で 33 分ぶん。
///
/// 測って決めた。鳴らす 1 ブロックの手間は、16,000 個でも変わらない (小節は二分探索で引く)。効くのは音の外: 曲の時間を 1 度聞くのに
/// 2.5 マイクロ秒 (`SongTime::of` が並びから作る)、編集 1 つに 0.1 ミリ秒と、履歴の 31 KB (並びを丸ごと、前とあとで持つ)。16,000 個だと、
/// 編集 1 つが 10 ミリ秒と 500 KB になる。
pub const MAX_SIGNATURE_CHANGES: usize = 1_000;

/// 変化がその途中に来て、短く終わるようになった小節。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct ShortBar {
    /// 小節の番号 (1 始まり)。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bar: u64,
    /// 残った長さ (拍)。
    #[serde(with = "in_beats")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub beats: Beats,
    /// その小節の拍子。
    pub signature: TimeSignature,
}

/// 曲の拍子のすべて。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Signatures {
    pub(crate) first: TimeSignature,
    pub(crate) changes: Vec<SignatureChange>,
}

/// 時間を入れた・抜いたあとの拍子。
pub(crate) struct Retimed {
    pub(crate) after: Signatures,
    /// 消えた変化の数。曲の頭の拍子になったものは、数えない。
    pub(crate) lost: usize,
}

impl Signatures {
    fn meter(&self) -> Option<Meter> {
        let changes = self.changes.iter().map(|own| (own.at, own.signature));
        Meter::changing(self.first, changes)
    }

    /// `at` の変化が、あってもなくても同じか: そこは小節の頭で、拍子も変わらない。
    fn is_idle(&self, at: Beats) -> bool {
        let mut without = self.clone();
        without.changes.retain(|own| own.at != at);
        let own = self.changes.iter().find(|own| own.at == at);
        let there = without.meter().map(|meter| meter.bar_of(at));
        matches!((own, there), (Some(own), Some((_, start, signature)))
            if start == at && signature == own.signature)
    }

    /// 時間の編集 `edit` のあと。後ろのものは、自分の拍子のまま動く。
    pub(crate) fn retimed(&self, edit: TimeEdit) -> Retimed {
        let (from, to) = edit.hole();
        let left = self.changes.partition_point(|own| own.at < from);
        let right = self.changes.partition_point(|own| own.at < to);
        let (kept, rest) = self.changes.split_at(left);
        let (inside, moved) = rest.split_at(right - left);
        let mut after = Self {
            first: self.first,
            changes: kept.to_vec(),
        };
        // 抜いたところの最後の拍子が、後ろのものの拍子。後ろに、ちょうど始まる変化があれば、それが決める。
        let begins = moved.first().is_some_and(|own| own.at == to);
        let governs = inside.last().filter(|_| !begins);
        after
            .changes
            .extend(governs.map(|own| SignatureChange { at: from, ..*own }));
        after
            .changes
            .extend(moved.iter().map(|own| SignatureChange {
                at: edit.place(own.at),
                ..*own
            }));
        // 曲の頭に来たら、頭の拍子になる。
        let head = after.changes.first().filter(|own| own.at == Beats::ZERO);
        let head = head.map(|own| own.signature);
        if let Some(head) = head {
            after.first = head;
            after.changes.remove(0);
        } else if !inside.is_empty() && after.is_idle(from) {
            after.changes.retain(|own| own.at != from);
        }
        let stayed = after.changes.len() + usize::from(head.is_some());
        Retimed {
            lost: self.changes.len() - stayed,
            after,
        }
    }

    /// 短く終わる小節と、それを切る変化の拍。
    fn short_bars(&self) -> Vec<(Beats, ShortBar)> {
        let Some(meter) = self.meter() else {
            return Vec::new();
        };
        let cut = self.changes.iter().filter_map(|own| {
            let (bar, start, signature) = meter.bar_of(own.at.checked_sub(Beats::from_ticks(1))?);
            let beats = own.at.checked_sub(start)?;
            let short = ShortBar {
                bar: bar + 1,
                beats,
                signature,
            };
            (beats < signature.bar()).then_some((own.at, short))
        });
        cut.collect()
    }
}

impl Project {
    pub(crate) fn every_signature(&self) -> Signatures {
        Signatures {
            first: self.transport.time_signature,
            changes: self.signatures.clone(),
        }
    }

    /// `at` に、拍子の変化を置く。そこにあれば、置き換える。
    pub(crate) fn signature_set(
        &self,
        at: SongPosition,
        signature: TimeSignature,
    ) -> Result<Vec<Change>, CommandError> {
        let at = self.beats_of(at)?;
        self.resigned(|changes| {
            match changes.binary_search_by_key(&at, |own| own.at) {
                Ok(index) => changes
                    .get_mut(index)
                    .into_iter()
                    .for_each(|own| own.signature = signature),
                Err(index) => changes.insert(index, SignatureChange { at, signature }),
            }
            Ok(())
        })
    }

    pub(crate) fn signature_remove(&self, at: SongPosition) -> Result<Vec<Change>, CommandError> {
        let at = self.beats_of(at)?;
        self.resigned(|changes| taken(changes, at).map(|_| ()))
    }

    /// `from` の変化を `to` へ。ほかの変化の上には動かさない: 黙って消すことになる。
    pub(crate) fn signature_move(
        &self,
        from: SongPosition,
        to: SongPosition,
    ) -> Result<Vec<Change>, CommandError> {
        let (from, to) = (self.beats_of(from)?, self.beats_of(to)?);
        self.resigned(|changes| {
            let own = taken(changes, from)?;
            match changes.binary_search_by_key(&to, |own| own.at) {
                Ok(_) => Err(ValueError::SignatureChangeThere { at: to.to_f64() }.into()),
                Err(index) => {
                    changes.insert(index, SignatureChange { at: to, ..own });
                    Ok(())
                }
            }
        })
    }

    /// 変化の並びを `edit` で書き換える変更。
    fn resigned(
        &self,
        edit: impl FnOnce(&mut Vec<SignatureChange>) -> Result<(), CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let mut after = self.signatures.clone();
        edit(&mut after)?;
        check_changes(&after)?;
        Ok(vec![Change::Signatures {
            before: self.signatures.clone(),
            after,
        }])
    }

    /// `command` の変更 `planned` で、短く終わるようになる小節。前から短かったものは、時間の編集で動いても、言わない。
    pub(crate) fn bars_cut_by(&self, command: &Command, planned: &[Change]) -> Vec<ShortBar> {
        let before = self.every_signature();
        let mut after = before.clone();
        for change in planned {
            match change {
                Change::Signatures { after: own, .. } => after.changes.clone_from(own),
                Change::Transport { after: own, .. } => after.first = own.time_signature,
                _ => {}
            }
        }
        if after == before {
            return Vec::new();
        }
        let edit = self.time_edit_of(command);
        let known: Vec<_> = before
            .short_bars()
            .into_iter()
            .map(|(at, own)| {
                (
                    edit.map_or(at, |edit| edit.place(at)),
                    own.beats,
                    own.signature,
                )
            })
            .collect();
        let short = after.short_bars().into_iter();
        let new = short.filter(|(at, own)| !known.contains(&(*at, own.beats, own.signature)));
        new.map(|(_, own)| own).collect()
    }
}

fn taken(changes: &mut Vec<SignatureChange>, at: Beats) -> Result<SignatureChange, CommandError> {
    let index = changes.iter().position(|own| own.at == at);
    let index = index.ok_or(ValueError::NoSignatureChange { at: at.to_f64() })?;
    Ok(changes.remove(index))
}

/// コマンドを通らずに来た並び (ファイル、履歴、復旧用の記録) が、コマンドで作れるものか。悪いところは、番号 (1 始まり) で言う。
pub(crate) fn check_list(changes: &[SignatureChange]) -> Result<(), String> {
    let pairs = (2..).zip(changes.windows(2));
    for (number, pair) in pairs {
        if !pair.is_sorted_by(|a, b| a.at < b.at) {
            return Err(format!(
                "signature change {number} does not start after the one before it"
            ));
        }
    }
    check_changes(changes).map_err(|error| error.to_string())
}

/// 並びとして置けるか: 曲の頭にも、曲の終わりより先にもなく、多すぎない。並びの順は、見ない。
pub(crate) fn check_changes(changes: &[SignatureChange]) -> Result<(), ValueError> {
    if changes.iter().any(|own| own.at == Beats::ZERO) {
        return Err(ValueError::SignatureChangeAtStart);
    }
    if changes.iter().any(|own| own.at.to_f64() > MAX_SONG_BEATS) {
        return Err(ValueError::Position);
    }
    if changes.len() > MAX_SIGNATURE_CHANGES {
        return Err(ValueError::TooManySignatureChanges);
    }
    Ok(())
}
