//! 音から切る、ウェーブテーブルの表。

use std::path::PathBuf;

use aoto_core::{AssetRef, TrackRef};
use aoto_ipc::{Expected, Request, SoundSeen, TableCutOrder, TableCycle, TableSource};
use clap::Subcommand;

#[cfg(doc)]
use crate::args::take::TakeAction;

/// 表を切る。別の型なのは、[`TakeAction`] と同じ理由。
#[derive(Debug, PartialEq, Subcommand)]
pub(crate) enum TableAction {
    /// どんな音からでも波形を切り、ウェーブテーブルの表にして、トラックで鳴らす
    ///
    /// 範囲に等間隔に置いたところから 1 周期ずつ切り、2048 フレームに伸ばして並べた、新しい音声ファイルを作る。音源はウェーブテーブルに替わる。
    /// Undo 1 回で戻る (書いたファイルは残る)。もとの音は変わらず、--file の音は、取り込まれない。
    ///
    /// 1 周期の長さは、何も付けなければ、切るところごとに高さを見つける (30 Hz〜2 kHz)。高さのはっきりしないところ (雑音など) は 2048 フレーム (範囲がそれより短ければ、その全部) で切り、
    /// 結果の `unpitched` が真になる。切るのは整数のフレームなので、高い音ほど、もとの波形とのずれが大きい (1.5 kHz で -30 dB ほど)。
    /// 2 チャンネルの音は、平均して切る。大きさはそろえない。
    ///
    /// 表は繰り返すので、つながらない波形は、鳴らすあいだうなる。--fade は、終わりを頭の直前の音へ混ぜて閉じる長さ (1 周期に対する割合)。
    /// 混ぜるところの外は変えない。0 なら開いたままで、うなりも残る。
    ///
    /// プロジェクトは、どこを切ったかを覚えない。結果は JSON の "`table_cut`": 切ったところ (`start`・`frames`) と、使った値がすべて入っているので、
    /// 同じ引数を書けば、同じ表がもう 1 度できる
    #[command(name = "table-cut", group(clap::ArgGroup::new("from").args(["asset", "file"]).required(true)))]
    Cut {
        /// 鳴らすトラック (番号か id:<n>)
        track: TrackRef,
        /// 切る、プロジェクトの音声ファイル (番号か id:<n>)
        #[arg(long, value_name = "ASSET")]
        asset: Option<AssetRef>,
        /// 切る WAV。読むだけ
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
        /// sound-search の "seen"。--file が、いまもそのファイルのときだけ切る
        #[arg(long, value_name = "SEEN", requires = "file")]
        seen: Option<SoundSeen>,
        /// 1 周期を、このフレーム数にする (2〜8192)
        #[arg(long, value_name = "FRAMES", conflicts_with = "note")]
        cycle: Option<u32>,
        /// 1 周期を、このノート番号の高さの長さにする (60 が中央のド)
        #[arg(long, value_name = "NOTE", value_parser = clap::value_parser!(u8).range(0..=127))]
        note: Option<u8>,
        /// 波形の数 (1〜256)
        #[arg(long, value_name = "N", default_value_t = 64)]
        waves: u16,
        /// 切る範囲の頭 (音のフレーム)
        #[arg(long, value_name = "FRAME")]
        start: Option<u64>,
        /// 切る範囲の終わり (このフレームの手前まで)
        #[arg(long, value_name = "FRAME")]
        end: Option<u64>,
        /// つなぎ目を混ぜる長さ (0〜1)
        #[arg(long, value_name = "SHARE", default_value_t = 0.125)]
        fade: f64,
        /// 切るところを答えるだけで、何も変えない
        #[arg(long)]
        dry_run: bool,
        /// 答えに、音の全体の波形の絵 (`outline`) も載せる
        #[arg(long, requires = "dry_run")]
        outline: bool,
    },
}

impl TableAction {
    pub(crate) fn request(&self, expected: Expected) -> Request {
        let Self::Cut {
            track,
            asset,
            file,
            seen,
            cycle,
            note,
            waves,
            start,
            end,
            fade,
            dry_run,
            outline,
        } = self;
        let source = match (asset, file) {
            (Some(asset), _) => TableSource::Asset { asset: *asset },
            (None, file) => TableSource::File {
                path: file.clone().unwrap_or_default(),
                seen: seen.clone(),
            },
        };
        let cycle = match (*cycle, *note) {
            (Some(frames), _) => TableCycle::Frames { frames },
            (None, Some(note)) => TableCycle::Note { note },
            (None, None) => TableCycle::Pitch,
        };
        let order = TableCutOrder {
            source,
            track: *track,
            start: *start,
            end: *end,
            cycle,
            waves: *waves,
            fade: *fade,
            dry_run: *dry_run,
            outline: *outline,
        };
        Request::TableCut { order, expected }
    }
}
