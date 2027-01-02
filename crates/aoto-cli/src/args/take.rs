//! 録音とテイク。

use aoto_core::{QuantizeGrid, SceneRef, TrackRef};
use aoto_ipc::{Expected, Request, SlotRef};
use clap::Subcommand;

#[cfg(doc)]
use crate::args::Action;

/// 録音とテイク。[`Action`] と別の型なのは、clap が作る関数を分けて、最適化していないビルドで使うスタックを抑えるため。
#[derive(Debug, PartialEq, Subcommand)]
pub(crate) enum TakeAction {
    /// (--live のみ) 入力の録音を始める。**マイクを開く** (初めてのとき、macOS が、使ってよいかを尋ねる。答えるまで待つ)。
    /// 録る先は、録音の対象にした (track-set-arm) オーディオトラックの、空のスロット。使う入力は audio-set --input。
    /// 曲は動かさない: 止まっていれば、動き出したところから録る (`aoto --live transport-start` など)。動いていれば、
    /// 次の起動の境界から。パンチを入れていれば、その窓だけ。入力が届き始めたら終わる (show の "recording" に、いまの状態)。届かずに終わったら、理由を言って失敗する
    ///
    /// 録音の対象にした音源のトラックなら、マイクは開かず、**弾いた音 (鍵盤・パッド・midi-send) をノートに録る**。空のスロットなら新しいクリップ。
    /// ノートのクリップがあるスロットなら、それが鳴っているあいだ (clip-launch) 重ねる。待たずに終わる (show の `"note_recording"` に、弾いた数)。
    /// 入れるのは、終えたとき。重ねて弾いた音は、終える前から、次の周にクリップから聞こえる
    RecordStart {
        /// 録音するトラック (番号か id:<n>)
        track: TrackRef,
        /// クリップを置くシーン (番号か id:<n>)
        scene: SceneRef,
        /// 弾いた音の始まりを、いちばん近い線に寄せる (音源のトラックだけ)。書かなければ、弾いたまま
        #[arg(long, value_enum)]
        quantize: Option<QuantizeGrid>,
    },
    /// (--live のみ) 録音を終える。動いている曲では、次の起動の境界まで録る。クリップになる (か、ならずにテイクとして残る)
    /// まで待って、結果を書き出す: "take" の "fate" が placed (クリップになった)・kept (テイクだけが残った。"why" に理由)・
    /// nothing (何も録らなかった)。弾いた音の録音なら `"note_recorded"`:
    /// クリップの行 (scene)、入ったノートの数 (notes)、入れなかった数 (`left_out`)、多すぎて音にならなかった鍵の動き (lost)、終わった理由 (end)。
    /// 何も弾かなければ、何も置かない (scene が null)。どちらも録っていれば、両方を終える。テイクの名前を書けば、終えるのはその録音だけ (もう終わって、別の録音が進んでいたら断る)
    RecordStop {
        /// 終える録音のテイクの名前 (record-start が返す "recording" の "take")。書かなければ、いま進んでいる録音
        take: Option<String>,
    },
    /// (--live のみ) 演奏を曲に録り始める: 起動・停止・フォローアクションで替わっていくものを、鳴ったとおりに曲 (SONG) の配置にする。
    /// 曲は動かさない: 止まっていれば、動き出したところから録る (`aoto --live transport-start` や clip-launch)。動いていれば、いまから。
    /// 起動してあるものは途中から入り、曲を鳴らし続けたトラックの配置には触らない。
    ///
    /// 手で動かした値 (画面・割り当てた MIDI のつまみ・マクロ・`--live device-set-param` など) も、鳴ったとおりに、曲の時間の線 (envelope-set の SONG) になる。
    /// 書くことにしてあって (envelope-arm true)、起動したクリップが鳴っていれば、曲ではなく、そのクリップの線に書く。両方には書かない。
    ///
    /// パンチを入れていれば (punch-set-enabled true)、曲に並ぶのは、その範囲の中だけ。外は、配置も線も、前のまま。範囲は、頼んだときのもの。
    /// 曲がもう範囲に戻らなくなったら、ひとりでに終えて並べる (end は `punched_out`)。頼んだときに、もう過ぎていたら断る。
    /// 線がなかった値は、範囲の外では、触る前の値のまま (`knobs_left_out` の `outside_punch`)。
    ///
    /// 入力の録音 (record-start) とは、同時にできない。
    /// いまの様子は show の `"song_recording"`
    SongRecordStart,
    /// (--live のみ) 演奏を録るのを、いま終えて、曲に並べる (Undo 1 回で戻る)。結果は `"song_recorded"`: 置いた数 (placed)、置けなかった数
    /// (`left_out`)、曲の線になった値の数 (knobs)、範囲 (from と to の拍)、終わった理由 (end)。線にならなかった値は `knobs_left_out` に、1 つずつ、
    /// 名前と、わけと、どうすればよいか (message)。鳴ったクリップが同じ値の線を自分で持っていたら、そちらが勝つので書かない: クリップに書くには、
    /// envelope-arm true にして、もう 1 度演奏する。もうある線は、つまみの値で鳴っていたあいだだけ替わる: 起動したクリップを鳴らしているトラックなら、次の起動をまたいで、曲に戻るまで。
    /// 録り始めてから曲が動き出すまでに触った値は、もう線があれば、はじめの拍から書く。演奏した範囲にあった配置は切られ、止めていたところは空く。ループしていたら、最後の周が残る。
    /// トラックは起動したもののまま、つまみは手が置いたままなので、曲を聞くには arrange-return。
    /// 曲を止める・位置を動かす・出力のデバイスがいなくなると、頼まなくても、そこまでが並ぶ。並べられなければ (曲の上限)、理由を言って失敗し、曲は変わらない。並ぶまでは、保存していない変更があるのと同じ
    /// (new と open は一緒に捨て、quit は --discard なしでは断る)
    SongRecordStop {
        /// 終える演奏の番号 (show の "`song_recording`" の "turn")。もう終わって、別の演奏を録っていたら断る。書かなければ、いま録っているもの
        turn: Option<u32>,
    },
    /// (--live のみ) 録っている演奏を捨てる。曲は変わらない。動かしたつまみは、手が置いたところに残る (ふつうの編集なので、undo で 1 つずつ戻せる)
    SongRecordCancel {
        /// 捨てる演奏の番号 (show の "`song_recording`" の "turn")。もう終わって、別の演奏を録っていたら断る。書かなければ、いま録っているもの
        turn: Option<u32>,
    },
    /// (--live のみ) 録音 1 つの、いまを表示する (状態は変えない): 進んでいれば "recording"、終わっていれば "take" に結果。
    /// 覚えているのは、最近の 16 個だけ
    TakeStatus {
        /// テイクの名前 (record-start が返す "recording" の "take")
        take: String,
    },
    /// (--live のみ) 録音したテイクを `takes` に並べる: 名前、状態 (recording / interrupted / finished / published / abandoned)、
    /// 長さ、欠けたところ。テイクは、take-discard するまで消えない
    TakeList,
    /// (--live のみ) テイクを、空いているオーディオトラックのスロットにクリップとして入れる。途中で落ちた録音も、
    /// スロットが埋まっていて入らなかった録音も、取り消したものも入れられる。Undo 1 回で戻る
    TakeRecover {
        /// テイクの名前 (take-list の "take")
        take: String,
        /// オーディオトラック (番号か id:<n>)
        track: TrackRef,
        /// シーン (番号か id:<n>)
        scene: SceneRef,
        /// クリップが鳴らす周の番号 (take-list の "laps" の "number")。書かなければ、終わりまで録れた最後の周。
        /// どの周でも、入るのはテイクの全部の音で、変わるのはクリップの区間と長さだけ (clip-set-region であとからも変えられる)
        #[arg(long, value_name = "NUMBER")]
        lap: Option<u32>,
    },
    /// (--live のみ) テイクを捨てる。**音がディスクから消え、戻せない** (もうクリップになった音は、別に写してあるので残る)
    TakeDiscard {
        /// テイクの名前 (take-list の "take")
        take: String,
    },
}

impl TakeAction {
    pub(crate) fn request(&self, expected: Expected) -> Request {
        match self {
            TakeAction::RecordStart {
                track,
                scene,
                quantize,
            } => Request::RecordStart {
                slot: SlotRef {
                    track: *track,
                    scene: *scene,
                },
                quantize: *quantize,
                expected,
            },
            TakeAction::RecordStop { take } => Request::RecordStop {
                take: take.clone(),
                expected,
            },
            TakeAction::SongRecordStart => Request::SongRecordStart { expected },
            TakeAction::SongRecordStop { turn } => Request::SongRecordStop {
                turn: *turn,
                expected,
            },
            TakeAction::SongRecordCancel { turn } => Request::SongRecordCancel {
                turn: *turn,
                expected,
            },
            TakeAction::TakeStatus { take } => Request::TakeStatus { take: take.clone() },
            TakeAction::TakeList => Request::TakeList,
            TakeAction::TakeRecover {
                take,
                track,
                scene,
                lap,
            } => Request::TakeRecover {
                take: take.clone(),
                slot: SlotRef {
                    track: *track,
                    scene: *scene,
                },
                lap: *lap,
                expected,
            },
            TakeAction::TakeDiscard { take } => Request::TakeDiscard {
                take: take.clone(),
                expected,
            },
        }
    }
}
