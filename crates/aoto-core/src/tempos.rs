//! 曲の途中の、テンポの変化の編集 (`tempo-change-set`・`-remove`・`-move`) と、置いてよい並びの決まりと、曲の時間を入れる・抜くときの行き先。
//!
//! 変化は、拍子の変化 ([`crate::signatures`]) と同じく、拍で指す。ID はない。曲の頭のテンポは、並びには入らない ([`Project::tempo_at_start`])。
//!
//! # いちばん短い区間
//!
//! となりあう変化 (と曲の頭) は、[`MIN_TEMPO_STRETCH`] より近くには置けない。エンジンは変化を 1 つ越えるたびに、ブロックをそこで切る。近さを
//! 止めなければ、1 つのブロックに何百も入り、仕事の量が決まらない。999 BPM でも、48 kHz の 128 フレームは 0.045 拍なので、多くて 1 つになる。
//! 曲の時間を抜いて 2 つが近づきすぎたら、前のものが消える: そこから次の変化までの、この長さに満たないあいだだけ、その前のテンポで鳴る。

use crate::change::Change;
use crate::command::CommandError;
use crate::project::{check_tempo, Project};
use crate::song::MIN_PLACEMENT;
use crate::time::{Beats, Bpm, TempoChange};
use crate::time_edit::TimeEdit;
use crate::transport::{SongPosition, MAX_SONG_BEATS};
use crate::value_error::ValueError;

/// 1 つの曲に置ける変化の数。拍子の変化 ([`crate::MAX_SIGNATURE_CHANGES`]) と同じ。
pub const MAX_TEMPO_CHANGES: usize = 1_000;

/// となりあう変化のあいだの、いちばん短い長さ。64 分音符: 曲に置けるいちばん短い配置と同じ。
pub const MIN_TEMPO_STRETCH: Beats = MIN_PLACEMENT;

/// 曲のテンポのすべて。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tempos {
    pub(crate) first: f64,
    pub(crate) changes: Vec<TempoChange>,
}

/// 時間を入れた・抜いたあとのテンポ。
pub(crate) struct Retimed {
    pub(crate) after: Tempos,
    /// 消えた変化の数。曲の頭のテンポになったものは、数えない。
    pub(crate) lost: usize,
}

/// `from` と、その次の `to` が、近すぎるか。
fn crowded(from: Beats, to: Beats) -> bool {
    to.checked_sub(from)
        .is_none_or(|own| own < MIN_TEMPO_STRETCH)
}

impl Tempos {
    /// 時間の編集 `edit` のあと。後ろのものは、自分のテンポのまま動く。
    pub(crate) fn retimed(&self, edit: TimeEdit) -> Retimed {
        let (from, to) = edit.hole();
        let left = self.changes.partition_point(|own| own.at < from);
        let right = self.changes.partition_point(|own| own.at < to);
        let (kept, rest) = self.changes.split_at(left);
        let (inside, moved) = rest.split_at(right - left);
        let moved = moved.iter().map(|own| TempoChange {
            at: edit.place(own.at),
            ..*own
        });
        // 抜いたところの最後のテンポが、後ろのもののテンポ。次がすぐなら、要らない。
        let next = moved.clone().next();
        let governs = inside.last().map(|own| TempoChange { at: from, ..*own });
        let governs = governs.filter(|own| next.is_none_or(|next| !crowded(own.at, next.at)));
        let mut first = self.first;
        let mut changes: Vec<TempoChange> = Vec::with_capacity(self.changes.len());
        let mut became_first = 0;
        for own in kept.iter().copied().chain(governs).chain(moved) {
            // 継ぎ目の前と同じテンポなら、そこで変わらない。
            let idle = |changes: &[TempoChange]| {
                let before = changes.last().map_or(first, |last| last.bpm.get());
                !inside.is_empty() && own.at == from && own.bpm.get().to_bits() == before.to_bits()
            };
            if idle(&changes) {
                continue;
            }
            // 近すぎれば、前のものが消える。離れていた並びを 1 か所で詰めただけなので、ここで消えるのは 1 つまで。
            changes.pop_if(|last| crowded(last.at, own.at));
            if idle(&changes) {
                continue;
            }
            if changes.is_empty() && crowded(Beats::ZERO, own.at) {
                // 曲の頭に来たら、頭のテンポになる。
                first = own.bpm.get();
                became_first = 1;
            } else {
                changes.push(own);
            }
        }
        Retimed {
            lost: self
                .changes
                .len()
                .saturating_sub(changes.len() + became_first),
            after: Self { first, changes },
        }
    }
}

impl Project {
    pub(crate) fn every_tempo(&self) -> Tempos {
        Tempos {
            first: self.tempo,
            changes: self.tempos.clone(),
        }
    }

    /// `at` から先のテンポを決める。そこに変化があれば、置き換える。
    pub(crate) fn tempo_change_set(
        &self,
        at: SongPosition,
        bpm: f64,
    ) -> Result<Vec<Change>, CommandError> {
        check_tempo(bpm)?;
        let (at, bpm) = (self.beats_of(at)?, Bpm::clamped(bpm));
        self.retempoed(|changes| {
            match changes.binary_search_by_key(&at, |own| own.at) {
                Ok(index) => changes
                    .get_mut(index)
                    .into_iter()
                    .for_each(|own| own.bpm = bpm),
                Err(index) => changes.insert(index, TempoChange { at, bpm }),
            }
            Ok(())
        })
    }

    pub(crate) fn tempo_change_remove(
        &self,
        at: SongPosition,
    ) -> Result<Vec<Change>, CommandError> {
        let at = self.beats_of(at)?;
        self.retempoed(|changes| taken(changes, at).map(|_| ()))
    }

    /// `from` の変化を `to` へ。ほかの変化を越えてもよいが、その上や、近すぎるところには動かさない。
    pub(crate) fn tempo_change_move(
        &self,
        from: SongPosition,
        to: SongPosition,
    ) -> Result<Vec<Change>, CommandError> {
        let (from, to) = (self.beats_of(from)?, self.beats_of(to)?);
        self.retempoed(|changes| {
            let own = taken(changes, from)?;
            let index = changes.partition_point(|own| own.at < to);
            changes.insert(index, TempoChange { at: to, ..own });
            Ok(())
        })
    }

    /// 変化の並びを `edit` で書き換える変更。
    fn retempoed(
        &self,
        edit: impl FnOnce(&mut Vec<TempoChange>) -> Result<(), CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let mut after = self.tempos.clone();
        edit(&mut after)?;
        check_changes(&after)?;
        Ok(vec![Change::Tempos {
            before: self.tempos.clone(),
            after,
        }])
    }

    /// 途中のテンポの変化を、なくす: 曲に置かれていないもの (スロットのクリップ) を、曲の頭のテンポのまま鳴らすための写しに使う。
    pub fn hold_the_first_tempo(&mut self) {
        self.tempos.clear();
    }

    /// 曲の時間の編集 `edit` で、テンポに要る変更。曲の終わりより先に出るものがあれば、その拍。
    pub(crate) fn tempos_retimed(&self, edit: TimeEdit) -> Result<Vec<Change>, f64> {
        let Tempos { first, changes } = self.every_tempo().retimed(edit).after;
        let end = changes.last().map_or(0.0, |own| own.at.to_f64());
        if end > MAX_SONG_BEATS {
            return Err(end);
        }
        let start = (first.to_bits() != self.tempo.to_bits()).then_some(Change::Tempo {
            before: self.tempo,
            after: first,
        });
        let list = (changes != self.tempos).then(|| Change::Tempos {
            before: self.tempos.clone(),
            after: changes,
        });
        Ok(start.into_iter().chain(list).collect())
    }
}

fn taken(changes: &mut Vec<TempoChange>, at: Beats) -> Result<TempoChange, CommandError> {
    let index = changes.iter().position(|own| own.at == at);
    let index = index.ok_or(ValueError::NoTempoChange { at: at.to_f64() })?;
    Ok(changes.remove(index))
}

/// コマンドを通らずに来た並び (ファイル、履歴、復旧用の記録) が、コマンドで作れるものか。悪いところは、番号 (1 始まり) で言う。
pub(crate) fn check_list(changes: &[TempoChange]) -> Result<(), String> {
    for (number, pair) in (2..).zip(changes.windows(2)) {
        if !pair.is_sorted_by(|a, b| a.at < b.at) {
            return Err(format!(
                "tempo change {number} does not start after the one before it"
            ));
        }
    }
    check_changes(changes).map_err(|error| error.to_string())
}

/// 始まる順の並びが、置けるものか: 曲の頭にも、曲の終わりより先にもなく、近すぎず、多すぎない。
fn check_changes(changes: &[TempoChange]) -> Result<(), ValueError> {
    let mut last = Beats::ZERO;
    for own in changes {
        if own.at == Beats::ZERO {
            return Err(ValueError::TempoChangeAtStart);
        }
        if own.at.to_f64() > MAX_SONG_BEATS {
            return Err(ValueError::Position);
        }
        if crowded(last, own.at) {
            return Err(ValueError::TempoChangesTooClose {
                before: last.to_f64(),
                at: own.at.to_f64(),
            });
        }
        last = own.at;
    }
    if changes.len() > MAX_TEMPO_CHANGES {
        return Err(ValueError::TooManyTempoChanges);
    }
    Ok(())
}
