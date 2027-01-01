//! 曲の途中の、テンポの変化の並び: 置いてよい並びの決まりと、曲の時間を入れる・抜くときの行き先。
//!
//! 変化は、拍子の変化 ([`crate::signatures`]) と同じく、拍で指す。ID はない。曲の頭のテンポは、並びには入らない ([`Project::tempo_at_start`])。
//!
//! # いちばん短い区間
//!
//! となりあう変化 (と曲の頭) は、[`MIN_TEMPO_STRETCH`] より近くには置けない。エンジンは変化を 1 つ越えるたびに、ブロックをそこで切る。近さを
//! 止めなければ、1 つのブロックに何百も入り、仕事の量が決まらない。999 BPM でも、48 kHz の 128 フレームは 0.045 拍なので、多くて 1 つになる。
//! 曲の時間を抜いて 2 つが近づきすぎたら、前のものが消える: そこから次の変化までの、この長さに満たないあいだだけ、その前のテンポで鳴る。

use crate::change::Change;
use crate::project::Project;
use crate::song::MIN_PLACEMENT;
use crate::time::{Beats, TempoChange};
use crate::time_edit::TimeEdit;
use crate::transport::MAX_SONG_BEATS;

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

/// コマンドを通らずに来た並び (ファイル、履歴、復旧用の記録) が、コマンドで作れるものか。悪いところは、番号 (1 始まり) で言う。
pub(crate) fn check_list(changes: &[TempoChange]) -> Result<(), String> {
    if changes.len() > MAX_TEMPO_CHANGES {
        return Err(format!(
            "a song can have at most {MAX_TEMPO_CHANGES} changes of tempo, found {}",
            changes.len()
        ));
    }
    let mut last = Beats::ZERO;
    for (number, own) in (1..).zip(changes) {
        if crowded(last, own.at) {
            return Err(format!(
                "tempo change {number} is less than {} beats after the one before it or the start of the song",
                MIN_TEMPO_STRETCH.to_f64()
            ));
        }
        if own.at.to_f64() > MAX_SONG_BEATS {
            return Err(format!(
                "tempo change {number} is past the longest song ({MAX_SONG_BEATS} beats)"
            ));
        }
        last = own.at;
    }
    Ok(())
}
