//! プリセット。

use crate::error::CliError;
use crate::run::absolute;
use aoto_core::{ChainPlace, DeviceRef, HostRef, RackRef};
use aoto_ipc::{Expected, PresetSeen, Request};
use clap::Subcommand;
use std::path::PathBuf;

#[cfg(doc)]
use crate::args::take::TakeAction;

/// プリセット (利用者のライブラリ)。別の型なのは、[`TakeAction`] と同じ理由。
#[derive(Debug, PartialEq, Subcommand)]
pub(crate) enum PresetAction {
    /// トラック・リターン・グループ・マスターのチェーン (--device があれば、そのデバイス 1 つ、--rack があれば、そのラック 1 つ) を、プリセットとしてライブラリに保存する。
    /// プロジェクトは変わらない。サンプラーの音も、ライブラリに写す。
    /// ドラムなら、パッドの表と、パッドの音すべても入る (パッドのあるものは、それを知らない前の aoto では読めない)。パッドの名前は、そのまま入る:
    /// 取り込んだファイルの名前のことがあるので、人に渡すなら、先に pad-rename で変える。コンプレッサーの鍵 (ほかのトラック) は入らず、入れなかったことを
    /// "presets" の "done" の `key_left_out` で言う。チェーンには、ラック (マクロも) と、そのデバイスを動かす LFO も入る (ラックか
    /// マクロのあるものは、それを知らない前の aoto では読めない)。マクロへの MIDI の割り当ては入らない。入れなかった先 (音量・パン・センド。
    /// --device なら、そのデバイスを動かすもの全部) の数は `lfo_targets_left_out`。パッドの名指しするチェーンも入る (名指しのあるものは、それを
    /// 知らない前の aoto では読めない)。--device で音源だけなら入らず、その数は `pad_chains_left_out`。同じ名前があれば断る
    PresetSave {
        /// 名前。ファイルの名前になる (/ \ : と、先頭の . は使えない)
        name: String,
        /// トラック (番号か id:<n>) か master
        track: HostRef,
        /// チェーンの中のデバイス (番号か id:<n>)
        #[arg(long, value_name = "DEVICE")]
        device: Option<DeviceRef>,
        /// チェーンの中のラック (番号か id:<n>)。そのラックだけを、チェーン・デバイス・マクロと、中を動かす LFO ごと保存する
        /// (--device と一緒には書けない)
        #[arg(long, value_name = "RACK")]
        rack: Option<RackRef>,
        /// 同じ名前の、このしるし (preset-list の "seen") のプリセットを置き換える。もう別のものに替わっていれば、断る
        #[arg(long, value_name = "SEEN")]
        overwrite: Option<PresetSeen>,
    },
    /// ライブラリのプリセットと、aoto に入っているプリセット (factory: で始まる) を "presets" に並べる: 名前、使えるか ("state")、
    /// 何のプリセットか ("kind": device・chain・rack)、入っているデバイスと、ラックの数 ("racks")。壊れたもの・新しい aoto のものも、そういうものとして並ぶ。音は、あるかと長さだけを見る ("`sound_checked`" が
    /// "length"): "ready" でも、中身が壊れていれば、当てるときに断る。--live なら、当てたときに読んで分かったこと
    /// ("content" は終わりまで、"header" はヘッダーが使えず、そこまで) を、音のファイルが変わるまで覚えている
    PresetList,
    /// プリセットを当てる (Undo 1 回で戻る)。チェーンのプリセットは、チェーンをラックごと置き換える (音源のあるものは、
    /// 音源のあるトラックにだけ)。
    /// ラックのプリセットは、いつも 1 つのラックとして、チェーンの末尾 (か --position) に入る。
    /// デバイスのプリセットは、置ける部分の末尾に挿す。音源のプリセットは、いまの音源の設定を変える。抜けたデバイスへの MIDI の割り当てと、
    /// そのデバイスを動かすエンベロープ (クリップのものも、曲の時間のものも) は、一緒に消える (エンベロープの数は、"presets" の "done" の `envelopes_removed`)。
    /// LFO がそのデバイスを動かすのもやめ (数は `lfo_targets_removed`)、チェーンのプリセットなら、それで先のなくなった LFO を消して、
    /// プリセットの LFO を足す
    PresetLoad {
        /// 名前 (preset-list の "name")
        name: String,
        /// トラック (番号か id:<n>) か master
        track: HostRef,
        /// デバイスかラックのプリセットを挿す位置 (1 始まり)
        #[arg(long, value_name = "N")]
        position: Option<usize>,
        /// デバイスのプリセットと入れ替えるデバイス (番号か id:<n>)
        #[arg(long, value_name = "DEVICE")]
        replaces: Option<DeviceRef>,
        /// ラックのプリセットと入れ替えるラック (番号か id:<n>)。省けば、ラックは 1 つ増える
        #[arg(long, value_name = "RACK")]
        replaces_rack: Option<RackRef>,
        /// デバイスのプリセットを挿す、ラックのチェーン (`1.2`、`id:30.id:31`)。--position を省くと、そのチェーンの末尾。`none` は、ラックの外
        #[arg(long, value_name = "RACK.CHAIN")]
        chain: Option<ChainPlace>,
    },
    /// プリセットの名前を変える。先に preset-list で見て、その "seen" を --seen に書く: 名前の指すものが、そのあとで替わっていれば
    /// (ほかのプログラムが書き換えた、ライブラリのフォルダが替わった)、断る
    PresetRename {
        /// 変えるもののしるし (preset-list の "seen")
        #[arg(long, value_name = "SEEN")]
        seen: PresetSeen,
        /// いまの名前
        from: String,
        /// 新しい名前
        to: String,
    },
    /// プリセットを消す。**戻せない**。サンプラーの音は、ライブラリの sounds に残す。先に preset-list で見て、その
    /// "seen" を --seen に書く: 名前の指すものが、そのあとで替わっていれば、断る
    PresetDelete {
        /// 消すもののしるし (preset-list の "seen")
        #[arg(long, value_name = "SEEN")]
        seen: PresetSeen,
        /// 名前 (大文字と小文字まで、そのまま)
        name: String,
    },
    /// ライブラリのフォルダを選ぶ (アプリと CLI で同じ設定)。省くと、既定のフォルダ (~/Music/aoto) に戻す。前のフォルダの中身は動かさない。
    /// 環境変数 `AOTO_LIBRARY` があれば、いつもそのフォルダで、これは断る
    LibrarySet {
        /// フォルダ。まだなくてもよい (初めて保存するときに作る)
        folder: Option<PathBuf>,
    },
}

impl PresetAction {
    pub(crate) fn request(&self, expected: Expected) -> Result<Request, CliError> {
        Ok(match self {
            Self::PresetSave {
                name,
                track,
                device,
                rack,
                overwrite,
            } => Request::PresetSave {
                name: name.clone(),
                track: *track,
                device: *device,
                rack: *rack,
                overwrite: overwrite.clone(),
                expected,
            },
            Self::PresetList => Request::PresetList,
            Self::PresetLoad {
                name,
                track,
                position,
                replaces,
                replaces_rack,
                chain,
            } => Request::PresetLoad {
                name: name.clone(),
                track: *track,
                position: *position,
                replaces: *replaces,
                replaces_rack: *replaces_rack,
                chain: *chain,
                expected,
            },
            Self::PresetRename { from, seen, to } => Request::PresetRename {
                seen: seen.clone(),
                from: from.clone(),
                to: to.clone(),
                expected,
            },
            Self::PresetDelete { name, seen } => Request::PresetDelete {
                seen: seen.clone(),
                name: name.clone(),
                expected,
            },
            // 設定ファイルに残るので、アプリに送らないときも、どこから見ても同じ場所にする。
            Self::LibrarySet { folder } => Request::LibrarySet {
                folder: folder.as_deref().map(absolute).transpose()?,
                expected,
            },
        })
    }
}
